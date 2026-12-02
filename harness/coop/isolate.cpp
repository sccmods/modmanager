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
HANDLE g_trace = INVALID_HANDLE_VALUE;
volatile LONG g_traceCount;

LONG CALLBACK TraceFault(EXCEPTION_POINTERS* fault) {
    DWORD code = fault->ExceptionRecord->ExceptionCode;
    if (code != EXCEPTION_ACCESS_VIOLATION && code != EXCEPTION_IN_PAGE_ERROR &&
        code != EXCEPTION_ILLEGAL_INSTRUCTION && code != EXCEPTION_INT_DIVIDE_BY_ZERO) return EXCEPTION_CONTINUE_SEARCH;
    if (InterlockedIncrement(&g_traceCount) > 8) return EXCEPTION_CONTINUE_SEARCH;
    const CONTEXT& c = *fault->ContextRecord;
    char line[2048], module[MAX_PATH] = "(unknown)";
    HMODULE image = nullptr;
    GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                      reinterpret_cast<const char*>(fault->ExceptionRecord->ExceptionAddress), &image);
    if (image) GetModuleFileNameA(image, module, MAX_PATH);
    int used = sprintf_s(line, "Code=%08lX Address=%p Module=%s Base=%p Thread=%lu\r\n"
                              "EAX=%08lX EBX=%08lX ECX=%08lX EDX=%08lX ESI=%08lX EDI=%08lX EBP=%08lX ESP=%08lX\r\n",
                         code, fault->ExceptionRecord->ExceptionAddress, module, image, GetCurrentThreadId(),
                         c.Eax, c.Ebx, c.Ecx, c.Edx, c.Esi, c.Edi, c.Ebp, c.Esp);
    if (fault->ExceptionRecord->NumberParameters >= 2)
        used += sprintf_s(line + used, sizeof(line) - used, "Access=%lu Target=%p\r\n",
                          static_cast<DWORD>(fault->ExceptionRecord->ExceptionInformation[0]),
                          reinterpret_cast<void*>(fault->ExceptionRecord->ExceptionInformation[1]));
    __try {
        const DWORD* stack = reinterpret_cast<const DWORD*>(c.Esp);
        used += sprintf_s(line + used, sizeof(line) - used, "Stack:");
        for (int i = 0; i < 32; ++i)
            used += sprintf_s(line + used, sizeof(line) - used, " %08lX", stack[i]);
        used += sprintf_s(line + used, sizeof(line) - used, "\r\n");
    } __except (EXCEPTION_EXECUTE_HANDLER) {}
    DWORD written;
    WriteFile(g_trace, line, static_cast<DWORD>(used), &written, nullptr);
    FlushFileBuffers(g_trace);
    return EXCEPTION_CONTINUE_SEARCH;
}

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
    char trace[2];
    if (GetEnvironmentVariableA("SCC_COOP_TEST_TRACE", trace, sizeof(trace)) == 1 && trace[0] == '1' &&
        sprintf_s(log, "%s\\first-chance.log", root) >= 0) {
        g_trace = CreateFileA(log, FILE_APPEND_DATA, FILE_SHARE_READ, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
        if (g_trace != INVALID_HANDLE_VALUE) AddVectoredExceptionHandler(1, TraceFault);
    }
    return TRUE;
}
