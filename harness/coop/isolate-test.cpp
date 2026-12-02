#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <shlobj.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char** argv) {
    if (argc != 2 || !LoadLibraryA(argv[1])) return 2;
    char root[MAX_PATH], expected[MAX_PATH], actual[MAX_PATH];
    if (!GetEnvironmentVariableA("SCC_COOP_TEST_ROOT", root, MAX_PATH)) return 3;
    sprintf_s(expected, "%s\\ProgramData", root);
    if (SHGetFolderPathA(nullptr, CSIDL_COMMON_APPDATA, nullptr, 0, actual) != S_OK || _stricmp(actual, expected)) return 4;
    if (SHGetFolderPathA(nullptr, CSIDL_WINDOWS, nullptr, 0, actual) != S_OK) return 5;
    GetWindowsDirectoryA(expected, MAX_PATH);
    if (_stricmp(actual, expected)) return 6;
    puts("PASS: test ProgramData is redirected; Windows system folder is preserved.");
    return 0;
}
