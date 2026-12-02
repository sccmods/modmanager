#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <shlobj.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char** argv) {
    SetEnvironmentVariableA("SCC_COOP_TEST_TRACE", "1");
    if (argc != 2 || !LoadLibraryA(argv[1])) return 2;
    char root[MAX_PATH], expected[MAX_PATH], actual[MAX_PATH];
    if (!GetEnvironmentVariableA("SCC_COOP_TEST_ROOT", root, MAX_PATH)) return 3;
    sprintf_s(expected, "%s\\ProgramData", root);
    if (SHGetFolderPathA(nullptr, CSIDL_COMMON_APPDATA, nullptr, 0, actual) != S_OK || _stricmp(actual, expected)) return 4;
    if (SHGetFolderPathA(nullptr, CSIDL_WINDOWS, nullptr, 0, actual) != S_OK) return 5;
    GetWindowsDirectoryA(expected, MAX_PATH);
    if (_stricmp(actual, expected)) return 6;
    bool caught = false;
    __try { RaiseException(EXCEPTION_ACCESS_VIOLATION, 0, 0, nullptr); }
    __except (EXCEPTION_EXECUTE_HANDLER) { caught = true; }
    if (!caught) return 7;
    sprintf_s(expected, "%s\\first-chance.log", root);
    HANDLE trace = CreateFileA(expected, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING, 0, nullptr);
    if (trace == INVALID_HANDLE_VALUE) return 8;
    char line[2048] = {};
    DWORD got;
    bool recorded = ReadFile(trace, line, sizeof(line) - 1, &got, nullptr) && strstr(line, "Code=C0000005");
    CloseHandle(trace);
    if (!recorded) return 9;
    puts("PASS: settings isolated; Windows folder preserved; opt-in tracing records faults without consuming them.");
    return 0;
}
