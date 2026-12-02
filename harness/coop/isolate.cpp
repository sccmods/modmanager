// Test-only ASI: redirects the game's shared video settings to a disposable copy.
// It only activates for an explicitly marked test installation and SCC_COOP_TEST_ROOT.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <shlobj.h>
#include <stdio.h>
#include <string.h>

namespace {
char g_programData[MAX_PATH];
using FolderPath = HRESULT(WINAPI*)(HWND, int, HANDLE, DWORD, LPSTR);
FolderPath g_original;

HRESULT WINAPI TestFolderPath(HWND window, int folder, HANDLE token, DWORD flags, LPSTR out) {
    if ((folder & 0xFFF) == CSIDL_COMMON_APPDATA) {
        strcpy_s(out, MAX_PATH, g_programData);
        return S_OK;
    }
    return g_original(window, folder, token, flags, out);
}

bool Install() {
    auto image = reinterpret_cast<BYTE*>(GetModuleHandleW(nullptr));
    auto dos = reinterpret_cast<IMAGE_DOS_HEADER*>(image);
    auto nt = reinterpret_cast<IMAGE_NT_HEADERS*>(image + dos->e_lfanew);
    const DWORD imports = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT].VirtualAddress;
    if (!imports) return false;
    for (auto d = reinterpret_cast<IMAGE_IMPORT_DESCRIPTOR*>(image + imports); d->Name; ++d) {
        if (!d->OriginalFirstThunk) continue;
        auto names = reinterpret_cast<IMAGE_THUNK_DATA*>(image + d->OriginalFirstThunk);
        auto slots = reinterpret_cast<IMAGE_THUNK_DATA*>(image + d->FirstThunk);
        for (; names->u1.AddressOfData; ++names, ++slots) {
            if (IMAGE_SNAP_BY_ORDINAL(names->u1.Ordinal)) continue;
            auto name = reinterpret_cast<IMAGE_IMPORT_BY_NAME*>(image + names->u1.AddressOfData);
            if (strcmp(reinterpret_cast<const char*>(name->Name), "SHGetFolderPathA")) continue;
            DWORD old;
            if (!VirtualProtect(&slots->u1.Function, sizeof(void*), PAGE_READWRITE, &old)) return false;
            g_original = reinterpret_cast<FolderPath>(slots->u1.Function);
            InterlockedExchangePointer(reinterpret_cast<void* volatile*>(&slots->u1.Function), reinterpret_cast<void*>(&TestFolderPath));
            DWORD unused;
            VirtualProtect(&slots->u1.Function, sizeof(void*), old, &unused);
            return true;
        }
    }
    return false;
}
}

BOOL WINAPI DllMain(HINSTANCE self, DWORD reason, LPVOID) {
    if (reason != DLL_PROCESS_ATTACH) return TRUE;
    DisableThreadLibraryCalls(self);
    char root[MAX_PATH], expected[MAX_PATH], actual[MAX_PATH], marker[MAX_PATH], log[MAX_PATH];
    DWORD n = GetEnvironmentVariableA("SCC_COOP_TEST_ROOT", root, MAX_PATH);
    if (!n || n >= MAX_PATH) return TRUE;
    if (sprintf_s(expected, "%s\\src\\system\\Conviction_game.exe", root) < 0 ||
        sprintf_s(marker, "%s\\scc-coop-test.marker", root) < 0) return TRUE;
    GetModuleFileNameA(nullptr, actual, MAX_PATH);
    if (_stricmp(expected, actual) || GetFileAttributesA(marker) == INVALID_FILE_ATTRIBUTES) return TRUE;
    if (sprintf_s(g_programData, "%s\\ProgramData", root) < 0) return FALSE;
    const bool installed = Install();
    if (sprintf_s(log, "%s\\isolation.log", root) >= 0) {
        FILE* f = nullptr;
        if (!fopen_s(&f, log, "w")) {
            fprintf(f, "%s: SHGetFolderPathA(CSIDL_COMMON_APPDATA) -> %s\n", installed ? "OK" : "FAILED", g_programData);
            fclose(f);
        }
    }
    // A test that failed to isolate settings must not proceed against the real user's config.
    if (!installed) TerminateProcess(GetCurrentProcess(), 201);
    return TRUE;
}
