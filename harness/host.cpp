// Offline harness: loads mod ASIs into a process that has Conviction_game.exe (and the Lead DLLs)
// mapped at their real bases, without running any game code, and reports what the mods logged.
//
//   harness.exe [--exe <exe or folder>] [--wait <s>] [--keep-log-off] [--no-render | --render-late <ms>]
//               <Mod|all|x.asi>...          (normally through harness\run.bat; see harness\README.md)
//
// Parent (harness.exe, out\obj\harness): makes a run folder out\obj\harness\runs\<time>-<pid>\ with a
// copy of itself named Conviction_game.exe and scripts\ (the mods' packages), starts that copy as
// the child with the exe's address range reserved, waits, then prints every log and a summary.
// Child (--child): releases the reservation, maps the game exe at 0x400000 and Lead3DEngine.dll /
// LeadD3DRender.dll with DONT_RESOLVE_DLL_REFERENCES (no DllMain, no TLS callbacks, no imports
// loaded by the loader), fills their import tables itself (system DLLs from System32; DLLs from the
// game folder are mapped the same inert way), makes the mapped exe the process image
// (GetModuleHandle(NULL) == 0x400000, its module name = the run folder's Conviction_game.exe), then
// LoadLibrary's each ASI like the ASI loader does, sleeps and terminates itself.
// The game folder is only ever opened for reading.
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

#include <string>
#include <vector>

extern "C" IMAGE_DOS_HEADER __ImageBase;

struct UNICODE_STRING {  // ntdef.h, x86
    USHORT Length, MaximumLength;
    wchar_t* Buffer;
};

static const wchar_t kDefaultExe[] =
    L"C:\\Program Files (x86)\\Ubisoft\\Ubisoft Game Launcher\\games\\Splinter Cell Conviction\\src\\system\\Conviction_game.exe";

// ---------------------------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------------------------

static std::wstring Dir(const std::wstring& p) {
    size_t s = p.find_last_of(L"\\/");
    return s == std::wstring::npos ? L"." : p.substr(0, s);
}
static std::wstring Base(const std::wstring& p) {
    size_t s = p.find_last_of(L"\\/");
    return s == std::wstring::npos ? p : p.substr(s + 1);
}
static std::wstring Full(const std::wstring& p) {
    wchar_t b[MAX_PATH * 2];
    DWORD n = GetFullPathNameW(p.c_str(), MAX_PATH * 2, b, nullptr);
    return n ? std::wstring(b, n) : p;
}
static std::wstring Lower(std::wstring s) {
    for (auto& c : s) c = towlower(c);
    return s;
}
static bool IsDir(const std::wstring& p) {
    DWORD a = GetFileAttributesW(p.c_str());
    return a != INVALID_FILE_ATTRIBUTES && (a & FILE_ATTRIBUTE_DIRECTORY);
}
static bool IsFileW(const std::wstring& p) {
    DWORD a = GetFileAttributesW(p.c_str());
    return a != INVALID_FILE_ATTRIBUTES && !(a & FILE_ATTRIBUTE_DIRECTORY);
}
static bool EndsWithI(const std::wstring& s, const wchar_t* suf) {
    size_t n = wcslen(suf);
    return s.size() >= n && _wcsicmp(s.c_str() + s.size() - n, suf) == 0;
}
// True when path is dir itself or inside it (both full paths).
static bool Under(const std::wstring& path, const std::wstring& dir) {
    std::wstring p = Lower(Full(path)), d = Lower(Full(dir));
    while (!d.empty() && (d.back() == L'\\' || d.back() == L'/')) d.pop_back();
    return p == d || (p.size() > d.size() && p.compare(0, d.size(), d) == 0 && (p[d.size()] == L'\\' || p[d.size()] == L'/'));
}
static std::string Narrow(const std::wstring& w) {
    int n = WideCharToMultiByte(CP_ACP, 0, w.c_str(), -1, nullptr, 0, nullptr, nullptr);
    std::string s(n > 0 ? n - 1 : 0, '\0');
    if (n > 1) WideCharToMultiByte(CP_ACP, 0, w.c_str(), -1, &s[0], n, nullptr, nullptr);
    return s;
}
static bool ReadAll(const std::wstring& p, std::string& out) {
    HANDLE f = CreateFileW(p.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr,
                           OPEN_EXISTING, 0, nullptr);
    if (f == INVALID_HANDLE_VALUE) return false;
    DWORD sz = GetFileSize(f, nullptr), got = 0;
    out.assign(sz, '\0');
    BOOL ok = sz == 0 || ReadFile(f, &out[0], sz, &got, nullptr);
    CloseHandle(f);
    out.resize(got);
    return ok != 0;
}
static bool WriteAll(const std::wstring& p, const std::string& s) {
    HANDLE f = CreateFileW(p.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, 0, nullptr);
    if (f == INVALID_HANDLE_VALUE) return false;
    DWORD w = 0;
    BOOL ok = WriteFile(f, s.data(), (DWORD)s.size(), &w, nullptr);
    CloseHandle(f);
    return ok && w == s.size();
}
// Recursive copy of src's contents into dst (created).
static bool CopyTree(const std::wstring& src, const std::wstring& dst) {
    CreateDirectoryW(dst.c_str(), nullptr);
    WIN32_FIND_DATAW fd;
    HANDLE h = FindFirstFileW((src + L"\\*").c_str(), &fd);
    if (h == INVALID_HANDLE_VALUE) return false;
    bool ok = true;
    do {
        std::wstring n = fd.cFileName;
        if (n == L"." || n == L"..") continue;
        if (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)
            ok = CopyTree(src + L"\\" + n, dst + L"\\" + n) && ok;
        else
            ok = CopyFileW((src + L"\\" + n).c_str(), (dst + L"\\" + n).c_str(), FALSE) && ok;
    } while (FindNextFileW(h, &fd));
    FindClose(h);
    return ok;
}

struct PeInfo {
    DWORD imageBase = 0, sizeOfImage = 0, stamp = 0;
};
static bool ReadPe(const std::wstring& path, PeInfo& pi) {
    HANDLE f = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ, nullptr, OPEN_EXISTING, 0, nullptr);
    if (f == INVALID_HANDLE_VALUE) return false;
    BYTE buf[4096];
    DWORD got = 0;
    BOOL ok = ReadFile(f, buf, sizeof(buf), &got, nullptr);
    CloseHandle(f);
    if (!ok || got < sizeof(IMAGE_DOS_HEADER)) return false;
    auto dos = reinterpret_cast<IMAGE_DOS_HEADER*>(buf);
    if (dos->e_magic != IMAGE_DOS_SIGNATURE || dos->e_lfanew < 0 || dos->e_lfanew + sizeof(IMAGE_NT_HEADERS32) > got) return false;
    auto nt = reinterpret_cast<IMAGE_NT_HEADERS32*>(buf + dos->e_lfanew);
    if (nt->Signature != IMAGE_NT_SIGNATURE || nt->OptionalHeader.Magic != IMAGE_NT_OPTIONAL_HDR32_MAGIC) return false;
    pi.imageBase = nt->OptionalHeader.ImageBase;
    pi.sizeOfImage = nt->OptionalHeader.SizeOfImage;
    pi.stamp = nt->FileHeader.TimeDateStamp;
    return true;
}

// ---------------------------------------------------------------------------------------------
// Child: crash reporting
// ---------------------------------------------------------------------------------------------

static FILE* g_report = nullptr;  // run folder\harness.txt: machine-readable lines for the parent

static void Out(const char* fmt, ...) {
    char b[2048];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(b, sizeof(b), fmt, ap);
    va_end(ap);
    fputs(b, stdout);
    fflush(stdout);
    if (g_report) {
        fputs(b, g_report);
        fflush(g_report);
    }
}

// "Module.dll+0x1234" (or the bare address) for an address, without taking the loader lock.
static void Where(DWORD a, char* out, size_t n) {
    MEMORY_BASIC_INFORMATION mi;
    if (VirtualQuery(reinterpret_cast<void*>(a), &mi, sizeof(mi)) && mi.Type == MEM_IMAGE && mi.AllocationBase) {
        auto base = reinterpret_cast<DWORD>(mi.AllocationBase);
        if (base == reinterpret_cast<DWORD>(&__ImageBase)) {  // the host has the game's name too
            snprintf(out, n, "harness-host+0x%lX", a - base);
            return;
        }
        // walk the PEB module list by hand: GetModuleFileName would take the loader lock
        __try {
            BYTE* peb = reinterpret_cast<BYTE*>(__readfsdword(0x30));
            BYTE* ldr = *reinterpret_cast<BYTE**>(peb + 0x0C);
            LIST_ENTRY* head = reinterpret_cast<LIST_ENTRY*>(ldr + 0x0C);
            for (LIST_ENTRY* e = head->Flink; e != head; e = e->Flink) {
                BYTE* ent = reinterpret_cast<BYTE*>(e);
                if (*reinterpret_cast<DWORD*>(ent + 0x18) != base) continue;
                auto name = reinterpret_cast<UNICODE_STRING*>(ent + 0x2C);
                snprintf(out, n, "%.*ls+0x%lX", name->Length / 2, name->Buffer, a - base);
                return;
            }
        } __except (EXCEPTION_EXECUTE_HANDLER) {
        }
        snprintf(out, n, "image@%08lX+0x%lX", base, a - base);
        return;
    }
    snprintf(out, n, "%08lX (not in a module)", a);
}

static const char* CodeName(DWORD c) {
    switch (c) {
    case EXCEPTION_ACCESS_VIOLATION: return "access violation";
    case EXCEPTION_ILLEGAL_INSTRUCTION: return "illegal instruction";
    case EXCEPTION_PRIV_INSTRUCTION: return "privileged instruction";
    case EXCEPTION_INT_DIVIDE_BY_ZERO: return "integer divide by zero";
    case EXCEPTION_STACK_OVERFLOW: return "stack overflow";
    case EXCEPTION_IN_PAGE_ERROR: return "in-page error";
    case EXCEPTION_GUARD_PAGE: return "guard page";
    case 0xC0000409: return "stack buffer overrun / fail fast";
    case 0xC0000374: return "heap corruption";
    default: return "exception";
    }
}

static volatile LONG g_faults = 0;
static DWORD g_faultAt[64];

// First-chance faults: many are expected (CheckBytes / BuildOf read inside __try), so they are only
// noted here (once per address); a fault nobody handles reaches Unhandled() below.
static LONG CALLBACK FirstChance(EXCEPTION_POINTERS* ep) {
    DWORD c = ep->ExceptionRecord->ExceptionCode;
    if (c < 0xC0000000u || c == 0xE06D7363u /* C++ throw */ || c == 0xC0000194u /* possible deadlock */) return EXCEPTION_CONTINUE_SEARCH;
    DWORD at = reinterpret_cast<DWORD>(ep->ExceptionRecord->ExceptionAddress);
    LONG n = g_faults;
    for (LONG i = 0; i < n && i < 64; ++i)
        if (g_faultAt[i] == at) return EXCEPTION_CONTINUE_SEARCH;
    LONG i = InterlockedIncrement(&g_faults) - 1;
    if (i < 64) g_faultAt[i] = at;
    if (i >= 40) return EXCEPTION_CONTINUE_SEARCH;
    char w[300];
    Where(at, w, sizeof(w));
    if (c == EXCEPTION_ACCESS_VIOLATION && ep->ExceptionRecord->NumberParameters >= 2)
        Out("FAULT first-chance %08lX %s at %s, %s %08lX, thread %lu\n", c, CodeName(c), w,
            ep->ExceptionRecord->ExceptionInformation[0] == 8 ? "executing" :
            ep->ExceptionRecord->ExceptionInformation[0] ? "writing" : "reading",
            (DWORD)ep->ExceptionRecord->ExceptionInformation[1], GetCurrentThreadId());
    else
        Out("FAULT first-chance %08lX %s at %s, thread %lu\n", c, CodeName(c), w, GetCurrentThreadId());
    return EXCEPTION_CONTINUE_SEARCH;
}

static LONG WINAPI Unhandled(EXCEPTION_POINTERS* ep) {
    DWORD c = ep->ExceptionRecord->ExceptionCode;
    char w[300];
    Where(reinterpret_cast<DWORD>(ep->ExceptionRecord->ExceptionAddress), w, sizeof(w));
    if (c == EXCEPTION_ACCESS_VIOLATION && ep->ExceptionRecord->NumberParameters >= 2)
        Out("CRASH %08lX %s at %s, %s %08lX, thread %lu\n", c, CodeName(c), w,
            ep->ExceptionRecord->ExceptionInformation[0] == 8 ? "executing" :
            ep->ExceptionRecord->ExceptionInformation[0] ? "writing" : "reading",
            (DWORD)ep->ExceptionRecord->ExceptionInformation[1], GetCurrentThreadId());
    else
        Out("CRASH %08lX %s at %s, thread %lu\n", c, CodeName(c), w, GetCurrentThreadId());
    // a few return addresses from the stack, for context
    __try {
        DWORD* sp = reinterpret_cast<DWORD*>(ep->ContextRecord->Esp);
        int shown = 0;
        for (int i = 0; i < 256 && shown < 8; ++i) {
            MEMORY_BASIC_INFORMATION mi;
            DWORD v = sp[i];
            if (VirtualQuery(reinterpret_cast<void*>(v), &mi, sizeof(mi)) && mi.Type == MEM_IMAGE &&
                (mi.Protect & (PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY))) {
                Where(v, w, sizeof(w));
                Out("CRASH   stack [esp+%03X] %s\n", i * 4, w);
                ++shown;
            }
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
    }
    TerminateProcess(GetCurrentProcess(), 3);
    return EXCEPTION_EXECUTE_HANDLER;
}

// ---------------------------------------------------------------------------------------------
// Child: mapping the game
// ---------------------------------------------------------------------------------------------

static std::wstring g_gameDir;
static int g_unresolved = 0;

static HMODULE MapInert(const std::wstring& path) {
    return LoadLibraryExW(path.c_str(), nullptr, DONT_RESOLVE_DLL_REFERENCES);
}

// Module for an import: one already mapped / loaded, a game-folder DLL mapped inert, or a system DLL.
static HMODULE ImportModule(const char* name) {
    wchar_t w[MAX_PATH];
    MultiByteToWideChar(CP_ACP, 0, name, -1, w, MAX_PATH);
    if (HMODULE m = GetModuleHandleW(w)) return m;
    std::wstring local = g_gameDir + L"\\" + w;
    if (IsFileW(local)) return MapInert(local);  // never run code from the game folder
    return LoadLibraryExW(w, nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32);
}

// Export lookup by hand (works on inert modules; follows forwarders through ImportModule).
static void* Export(HMODULE m, const char* name, WORD ordinal, int depth = 0) {
    auto base = reinterpret_cast<BYTE*>(m);
    auto nt = reinterpret_cast<IMAGE_NT_HEADERS32*>(base + reinterpret_cast<IMAGE_DOS_HEADER*>(base)->e_lfanew);
    auto& dd = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    if (!dd.VirtualAddress) return nullptr;
    auto ed = reinterpret_cast<IMAGE_EXPORT_DIRECTORY*>(base + dd.VirtualAddress);
    auto funcs = reinterpret_cast<DWORD*>(base + ed->AddressOfFunctions);
    auto names = reinterpret_cast<DWORD*>(base + ed->AddressOfNames);
    auto ords = reinterpret_cast<WORD*>(base + ed->AddressOfNameOrdinals);
    DWORD idx = 0xFFFFFFFF;
    if (name) {
        for (DWORD i = 0; i < ed->NumberOfNames; ++i)
            if (strcmp(reinterpret_cast<char*>(base + names[i]), name) == 0) {
                idx = ords[i];
                break;
            }
    } else {
        idx = ordinal - ed->Base;
    }
    if (idx >= ed->NumberOfFunctions || !funcs[idx]) return nullptr;
    DWORD rva = funcs[idx];
    if (rva >= dd.VirtualAddress && rva < dd.VirtualAddress + dd.Size) {  // forwarder "DLL.Func"
        if (depth > 4) return nullptr;
        std::string fw = reinterpret_cast<char*>(base + rva);
        size_t dot = fw.find('.');
        if (dot == std::string::npos) return nullptr;
        HMODULE t = ImportModule((fw.substr(0, dot) + ".dll").c_str());
        if (!t) return nullptr;
        std::string fn = fw.substr(dot + 1);
        if (fn[0] == '#') return Export(t, nullptr, (WORD)atoi(fn.c_str() + 1), depth + 1);
        return Export(t, fn.c_str(), 0, depth + 1);
    }
    return base + rva;
}

// Fills the import address table of an inert module (the loader left it holding name RVAs).
static void ResolveImports(HMODULE m, const char* label) {
    auto base = reinterpret_cast<BYTE*>(m);
    auto nt = reinterpret_cast<IMAGE_NT_HEADERS32*>(base + reinterpret_cast<IMAGE_DOS_HEADER*>(base)->e_lfanew);
    auto& dd = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_IMPORT];
    if (!dd.VirtualAddress) return;
    int done = 0, missing = 0;
    std::string missingDlls;
    for (auto d = reinterpret_cast<IMAGE_IMPORT_DESCRIPTOR*>(base + dd.VirtualAddress); d->Name; ++d) {
        const char* dll = reinterpret_cast<char*>(base + d->Name);
        HMODULE t = ImportModule(dll);
        auto iat = reinterpret_cast<DWORD*>(base + d->FirstThunk);
        auto ilt = reinterpret_cast<DWORD*>(base + (d->OriginalFirstThunk ? d->OriginalFirstThunk : d->FirstThunk));
        if (!t) {
            missingDlls += missingDlls.empty() ? "" : ", ";
            missingDlls += dll;
        }
        for (int i = 0; ilt[i]; ++i) {
            void* f = nullptr;
            if (t) {
                if (ilt[i] & IMAGE_ORDINAL_FLAG32)
                    f = Export(t, nullptr, (WORD)(ilt[i] & 0xFFFF));
                else
                    f = Export(t, reinterpret_cast<IMAGE_IMPORT_BY_NAME*>(base + ilt[i])->Name, 0);
            }
            if (!f) {
                ++missing;
                continue;  // stays the name RVA, like an unbound import
            }
            DWORD old;
            VirtualProtect(&iat[i], 4, PAGE_READWRITE, &old);
            iat[i] = reinterpret_cast<DWORD>(f);
            VirtualProtect(&iat[i], 4, old, &old);
            ++done;
        }
    }
    g_unresolved += missing;
    Out("MAP   %s imports: %d resolved, %d unresolved%s%s\n", label, done, missing,
        missingDlls.empty() ? "" : "; DLLs not found: ", missingDlls.c_str());
}

// Points a loader entry's FullDllName / BaseDllName at path (kept alive by the caller).
static void SetNames(BYTE* ent, wchar_t* path) {
    auto fullName = reinterpret_cast<UNICODE_STRING*>(ent + 0x24);
    auto baseName = reinterpret_cast<UNICODE_STRING*>(ent + 0x2C);
    USHORT len = (USHORT)(wcslen(path) * 2);
    fullName->Buffer = path;
    fullName->Length = len;
    fullName->MaximumLength = len + 2;
    wchar_t* b = wcsrchr(path, L'\\');
    b = b ? b + 1 : path;
    baseName->Buffer = b;
    baseName->Length = (USHORT)(wcslen(b) * 2);
    baseName->MaximumLength = baseName->Length + 2;
}

// Makes the mapped exe the process image: PEB.ImageBaseAddress and its loader entry's name. The
// host's own entry becomes harness-host.exe, so GetModuleHandle("Conviction_game.exe") finds the game.
static bool BecomeGame(HMODULE game, const std::wstring& asPath) {
    typedef LONG(NTAPI * LockFn)(ULONG, ULONG*, ULONG_PTR*);
    typedef LONG(NTAPI * UnlockFn)(ULONG, ULONG_PTR);
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    auto lock = reinterpret_cast<LockFn>(GetProcAddress(nt, "LdrLockLoaderLock"));
    auto unlock = reinterpret_cast<UnlockFn>(GetProcAddress(nt, "LdrUnlockLoaderLock"));
    ULONG_PTR cookie = 0;
    if (lock) lock(0, nullptr, &cookie);
    static wchar_t full[MAX_PATH], host[MAX_PATH];
    wcsncpy_s(full, asPath.c_str(), _TRUNCATE);
    wcsncpy_s(host, (Dir(asPath) + L"\\harness-host.exe").c_str(), _TRUNCATE);
    bool renamed = false;
    BYTE* peb = reinterpret_cast<BYTE*>(__readfsdword(0x30));
    BYTE* ldr = *reinterpret_cast<BYTE**>(peb + 0x0C);
    LIST_ENTRY* head = reinterpret_cast<LIST_ENTRY*>(ldr + 0x0C);  // InLoadOrderModuleList
    for (LIST_ENTRY* e = head->Flink; e != head; e = e->Flink) {
        BYTE* ent = reinterpret_cast<BYTE*>(e);
        HMODULE base = *reinterpret_cast<HMODULE*>(ent + 0x18);
        if (base == game) {
            SetNames(ent, full);
            renamed = true;
        } else if (base == reinterpret_cast<HMODULE>(&__ImageBase)) {
            // only the base name: GetModuleFileName(NULL) reads this entry's full name (the
            // loader's image entry), which must stay the run dir's Conviction_game.exe
            auto baseName = reinterpret_cast<UNICODE_STRING*>(ent + 0x2C);
            baseName->Buffer = wcsrchr(host, L'\\') + 1;
            baseName->Length = (USHORT)(wcslen(baseName->Buffer) * 2);
            baseName->MaximumLength = baseName->Length + 2;
        }
    }
    *reinterpret_cast<HMODULE*>(peb + 0x08) = game;  // ImageBaseAddress: GetModuleHandle(NULL)
    if (unlock) unlock(0, cookie);
    return renamed;
}

// renderMs: 0 = map LeadD3DRender before the ASIs, N > 0 = N ms after them, -1 = never.
static int Child(const std::wstring& exe, DWORD waitMs, int renderMs, const std::vector<std::wstring>& asis) {
    wchar_t self[MAX_PATH];
    GetModuleFileNameW(nullptr, self, MAX_PATH);
    std::wstring runDir = Dir(self);
    g_report = _wfsopen((runDir + L"\\harness.txt").c_str(), L"w", _SH_DENYWR);
    AddVectoredExceptionHandler(1, FirstChance);
    SetUnhandledExceptionFilter(Unhandled);
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);

    g_gameDir = Dir(exe);
    if (Under(runDir, g_gameDir)) {
        Out("ERROR run folder is inside the game folder; refusing\n");
        return 2;
    }
    PeInfo pe;
    if (!ReadPe(exe, pe)) {
        Out("ERROR cannot read %s\n", Narrow(exe).c_str());
        return 2;
    }
    // the parent reserved the exe's range (and the Lead DLLs' preferred base) so nothing else takes it
    VirtualFree(reinterpret_cast<void*>(pe.imageBase), 0, MEM_RELEASE);
    VirtualFree(reinterpret_cast<void*>(0x10000000), 0, MEM_RELEASE);

    HMODULE game = MapInert(exe);
    if (reinterpret_cast<DWORD>(game) != pe.imageBase) {
        Out("ERROR %s mapped at %p, not %08lX (error %lu)\n", Narrow(exe).c_str(), (void*)game, pe.imageBase, GetLastError());
        return 2;
    }
    Out("MAP   %s at %08lX (TimeDateStamp %08lX, SizeOfImage %lX)\n", Narrow(Base(exe)).c_str(), pe.imageBase, pe.stamp,
        pe.sizeOfImage);
    HMODULE eng = MapInert(g_gameDir + L"\\Lead3DEngine.dll");
    Out("MAP   Lead3DEngine.dll at %p\n", (void*)eng);
    HMODULE rnd = nullptr;
    if (renderMs == 0) {
        rnd = MapInert(g_gameDir + L"\\LeadD3DRender.dll");
        Out("MAP   LeadD3DRender.dll at %p\n", (void*)rnd);
    }
    ResolveImports(game, "Conviction_game.exe");
    if (eng) ResolveImports(eng, "Lead3DEngine.dll");
    if (rnd) ResolveImports(rnd, "LeadD3DRender.dll");

    {
        // something loaded for the imports may have set its own top-level filter: report it, put ours back
        LPTOP_LEVEL_EXCEPTION_FILTER prev = SetUnhandledExceptionFilter(Unhandled);
        if (prev != Unhandled) {
            char w[300];
            Where(reinterpret_cast<DWORD>(prev), w, sizeof(w));
            Out("NOTE  top-level exception filter was replaced during mapping by %s; restored the harness's\n", w);
        }
    }
    std::wstring asGame = runDir + L"\\Conviction_game.exe";
    if (!BecomeGame(game, asGame)) Out("WARN  could not rename the exe's loader entry\n");

    // identity checks: what the mods will see
    char name[MAX_PATH] = "", name2[MAX_PATH] = "";
    GetModuleFileNameA(nullptr, name, MAX_PATH);
    GetModuleFileNameA(game, name2, MAX_PATH);
    HMODULE owner = nullptr;
    GetModuleHandleExA(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                       reinterpret_cast<LPCSTR>(pe.imageBase + 0x1000), &owner);
    HMODULE byName = GetModuleHandleA("Conviction_game.exe");
    Out("CHECK GetModuleHandle(NULL)=%p  GetModuleHandle(\"Conviction_game.exe\")=%p  GetModuleFileName(NULL)=%s\n",
        (void*)GetModuleHandleA(nullptr), (void*)byName, name);
    Out("CHECK module at 0x%08lX=%s  owner of 0x%08lX=%p  LeadD3DRender=%p\n", pe.imageBase, name2, pe.imageBase + 0x1000,
        (void*)owner, (void*)GetModuleHandleA("LeadD3DRender.dll"));
    char wf[300];
    Where(reinterpret_cast<DWORD>(&Unhandled), wf, sizeof(wf));
    Out("CHECK host image %p, crash filter at %s\n", (void*)&__ImageBase, wf);
    wchar_t wname[MAX_PATH];
    GetModuleFileNameW(nullptr, wname, MAX_PATH);
    if (GetModuleHandleA(nullptr) != game || byName != game || owner != game || Under(wname, g_gameDir) || !Under(wname, runDir) ||
        _wcsicmp(Base(wname).c_str(), L"Conviction_game.exe") != 0) {
        Out("ERROR the process image does not look like the run folder's Conviction_game.exe; refusing to load mods\n");
        return 2;
    }

    for (const std::wstring& a : asis) {
        std::wstring path = runDir + L"\\scripts\\" + a;
        DWORD t0 = GetTickCount();
        HMODULE m = LoadLibraryW(path.c_str());
        DWORD err = GetLastError();
        if (m)
            Out("LOAD  %s OK at %p (%lu ms)\n", Narrow(a).c_str(), (void*)m, GetTickCount() - t0);
        else
            Out("LOAD  %s FAILED error %lu\n", Narrow(a).c_str(), err);
    }
    if (GetModuleHandleA(nullptr) != game) Out("WARN  something changed GetModuleHandle(NULL)\n");
    if (renderMs > 0) {  // like the game: Lead3DEngine loads the renderer after the ASIs
        DWORD lateMs = (DWORD)renderMs < waitMs ? (DWORD)renderMs : waitMs;
        Sleep(lateMs);
        waitMs -= lateMs;
        rnd = MapInert(g_gameDir + L"\\LeadD3DRender.dll");
        Out("MAP   LeadD3DRender.dll at %p (%d ms after the ASIs)\n", (void*)rnd, renderMs);
        if (rnd) ResolveImports(rnd, "LeadD3DRender.dll");
    }
    Out("WAIT  %lu ms\n", waitMs);
    Sleep(waitMs);
    Out("DONE  %ld first-chance fault(s) at distinct addresses, %d unresolved import(s)\n", g_faults, g_unresolved);
    if (g_report) fclose(g_report);
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}

// ---------------------------------------------------------------------------------------------
// Parent
// ---------------------------------------------------------------------------------------------

static void Usage() {
    fprintf(stderr,
            "usage: harness [--exe <Conviction_game.exe or its folder>] [--wait <seconds>] [--keep-log-off]\n"
            "               [--no-render | --render-late <ms>] <Mod | all | path\\to\\x.asi> ...\n"
            "  Mod = folder name under mods\\ (its built package out\\obj\\<Mod>\\package is used)\n"
            "  --exe defaults to %%SCC_GAME_EXE%%, else the Ubisoft Connect install\n"
            "  --wait: seconds the mods get after loading (default 5)\n"
            "  --render-late: map LeadD3DRender.dll <ms> after the ASIs (default: before them)\n");
}

struct ModRun {
    std::wstring label;            // Mod name or asi path given
    std::vector<std::wstring> asi;  // asi file names copied into scripts\ (usually one)
};

// Turns "Log=0" lines into "Log=1" in an INI copy (bytes otherwise untouched). Returns count.
static int ForceLog(const std::wstring& ini) {
    std::string s;
    if (!ReadAll(ini, s)) return 0;
    int n = 0;
    size_t pos = 0;
    while (pos < s.size()) {
        size_t eol = s.find('\n', pos);
        if (eol == std::string::npos) eol = s.size();
        size_t p = pos;
        while (p < eol && (s[p] == ' ' || s[p] == '\t')) ++p;
        if (eol - p >= 3 && _strnicmp(&s[p], "log", 3) == 0) {
            size_t q = p + 3;
            while (q < eol && (s[q] == ' ' || s[q] == '\t')) ++q;
            if (q < eol && s[q] == '=') {
                ++q;
                while (q < eol && (s[q] == ' ' || s[q] == '\t')) ++q;
                if (q < eol && s[q] == '0' && (q + 1 == eol || !isdigit((unsigned char)s[q + 1]))) {
                    s[q] = '1';
                    ++n;
                }
            }
        }
        pos = eol + 1;
    }
    if (n) WriteAll(ini, s);
    return n;
}

static std::vector<std::wstring> ListFiles(const std::wstring& dir, const wchar_t* pattern) {
    std::vector<std::wstring> v;
    WIN32_FIND_DATAW fd;
    HANDLE h = FindFirstFileW((dir + L"\\" + pattern).c_str(), &fd);
    if (h == INVALID_HANDLE_VALUE) return v;
    do
        if (!(fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY)) v.push_back(fd.cFileName);
    while (FindNextFileW(h, &fd));
    FindClose(h);
    return v;
}

static std::vector<std::string> Lines(const std::string& s) {
    std::vector<std::string> v;
    size_t pos = 0;
    while (pos < s.size()) {
        size_t e = s.find('\n', pos);
        if (e == std::string::npos) e = s.size();
        std::string l = s.substr(pos, e - pos);
        while (!l.empty() && (l.back() == '\r')) l.pop_back();
        v.push_back(l);
        pos = e + 1;
    }
    return v;
}

static bool ContainsI(const std::string& hay, const char* needle) {
    size_t n = strlen(needle);
    for (size_t i = 0; i + n <= hay.size(); ++i)
        if (_strnicmp(hay.c_str() + i, needle, n) == 0) return true;
    return false;
}

// Rough reading of a log, for the summary only (read the log itself to be sure).
static const char* Verdict(const std::string& log) {
    static const char* off[] = {"mismatch", "unexpected", "differ", "not the retail", "not retail", "unknown build",
                                "unsupported", "not available", "nothing patched", "not installed", "stepping aside",
                                "steps aside", "step aside", "skipp", "not found", "wrong exe", "not conviction",
                                "disabled", "not hooked", "not patched", "failed", "refus"};
    static const char* on[] = {"installed", "hooked", "patched", "ready", "active", " on;", " on "};
    bool anyOff = false, anyOn = false;
    for (const std::string& l : Lines(log)) {
        bool o = false;
        for (const char* k : off)
            if (ContainsI(l, k)) o = anyOff = true;
        if (!o)
            for (const char* k : on)
                if (ContainsI(l, k)) anyOn = true;
    }
    if (anyOff && anyOn) return "partial";
    if (anyOff) return "stepped-aside";
    if (anyOn) return "installed";
    return log.empty() ? "empty log" : "see log";
}

static int Parent(int argc, wchar_t** argv) {
    setvbuf(stdout, nullptr, _IONBF, 0);
    wchar_t self[MAX_PATH];
    GetModuleFileNameW(nullptr, self, MAX_PATH);
    std::wstring hdir = Dir(self);                       // ROOT\out\obj\harness
    std::wstring root = Full(hdir + L"\\..\\..\\..");    // ROOT
    std::wstring exe;
    if (const wchar_t* e = _wgetenv(L"SCC_GAME_EXE")) exe = e;
    DWORD waitS = 5;
    bool keepLogOff = false;
    int renderMs = 0;
    std::vector<std::wstring> args;
    for (int i = 1; i < argc; ++i) {
        std::wstring a = argv[i];
        if (a == L"--exe" && i + 1 < argc) exe = argv[++i];
        else if (a == L"--wait" && i + 1 < argc) waitS = (DWORD)_wtoi(argv[++i]);
        else if (a == L"--root" && i + 1 < argc) root = Full(argv[++i]);
        else if (a == L"--keep-log-off") keepLogOff = true;
        else if (a == L"--no-render") renderMs = -1;
        else if (a == L"--render-late" && i + 1 < argc) renderMs = _wtoi(argv[++i]);
        else if (a.size() > 1 && a[0] == L'-') { Usage(); return 2; }
        else args.push_back(a);
    }
    if (args.empty()) { Usage(); return 2; }
    if (exe.empty()) exe = kDefaultExe;
    exe = Full(exe);
    if (IsDir(exe)) exe += L"\\Conviction_game.exe";
    PeInfo pe;
    if (!ReadPe(exe, pe)) {
        fprintf(stderr, "error: cannot read %s\n", Narrow(exe).c_str());
        return 2;
    }
    std::wstring gameDir = Dir(exe);

    // "all" = every built package
    std::vector<std::wstring> expanded;
    for (auto& a : args) {
        if (_wcsicmp(a.c_str(), L"all") != 0) { expanded.push_back(a); continue; }
        WIN32_FIND_DATAW fd;
        HANDLE h = FindFirstFileW((root + L"\\out\\obj\\*").c_str(), &fd);
        if (h == INVALID_HANDLE_VALUE) continue;
        do {
            std::wstring n = fd.cFileName;
            if ((fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) && n != L"." && n != L".." &&
                !ListFiles(root + L"\\out\\obj\\" + n + L"\\package", L"*.asi").empty())
                expanded.push_back(n);
        } while (FindNextFileW(h, &fd));
        FindClose(h);
    }

    // run folder
    SYSTEMTIME t;
    GetLocalTime(&t);
    wchar_t stamp[64];
    swprintf(stamp, 64, L"%04d%02d%02d-%02d%02d%02d-%lu", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond,
             GetCurrentProcessId());
    std::wstring runs = hdir + L"\\runs";
    CreateDirectoryW(runs.c_str(), nullptr);
    std::wstring run = runs + L"\\" + stamp;
    if (Under(run, gameDir)) {
        fprintf(stderr, "error: the run folder would be inside the game folder\n");
        return 2;
    }
    if (!CreateDirectoryW(run.c_str(), nullptr) || !CreateDirectoryW((run + L"\\scripts").c_str(), nullptr)) {
        fprintf(stderr, "error: cannot create %s\n", Narrow(run).c_str());
        return 2;
    }
    std::wstring child = run + L"\\Conviction_game.exe";
    if (!CopyFileW(self, child.c_str(), FALSE)) {
        fprintf(stderr, "error: cannot copy the host to %s\n", Narrow(child).c_str());
        return 2;
    }

    std::vector<ModRun> mods;
    for (auto& a : expanded) {
        ModRun mr;
        mr.label = a;
        if (EndsWithI(a, L".asi")) {
            std::wstring src = Full(a);
            if (!IsFileW(src)) { fprintf(stderr, "error: %s not found\n", Narrow(src).c_str()); return 2; }
            std::wstring b = Base(src);
            CopyFileW(src.c_str(), (run + L"\\scripts\\" + b).c_str(), FALSE);
            std::wstring stem = b.substr(0, b.size() - 4);
            for (auto& ini : ListFiles(Dir(src), (stem + L"*.ini").c_str()))
                CopyFileW((Dir(src) + L"\\" + ini).c_str(), (run + L"\\scripts\\" + ini).c_str(), FALSE);
            mr.asi.push_back(b);
            mr.label = stem;
        } else {
            std::wstring pkg = root + L"\\out\\obj\\" + a + L"\\package";
            auto found = ListFiles(pkg, L"*.asi");
            if (found.empty()) {
                fprintf(stderr, "error: no built package for %s (%s): run build.bat %s first\n", Narrow(a).c_str(),
                        Narrow(pkg).c_str(), Narrow(a).c_str());
                return 2;
            }
            if (!CopyTree(pkg, run + L"\\scripts")) {
                fprintf(stderr, "error: copying %s failed\n", Narrow(pkg).c_str());
                return 2;
            }
            mr.asi = found;
        }
        mods.push_back(mr);
    }
    if (!keepLogOff)
        for (auto& ini : ListFiles(run + L"\\scripts", L"*.ini"))
            if (int n = ForceLog(run + L"\\scripts\\" + ini)) printf("note: %s had Log=0; set to 1 in the run copy\n", Narrow(ini).c_str());

    printf("game exe : %s (TimeDateStamp %08lX, SizeOfImage %lX)\n", Narrow(exe).c_str(), pe.stamp, pe.sizeOfImage);
    printf("run dir  : %s\n", Narrow(run).c_str());

    // The game's user config (ProgramData\Ubisoft\Conviction): a copy in the run dir, which mods that
    // write it use through SCC_PROGRAMDATA, so a run never changes the real one.
    std::wstring pd = run + L"\\ProgramData";
    {
        std::wstring d = pd + L"\\Ubisoft\\Conviction";
        CreateDirectoryW(pd.c_str(), nullptr);
        CreateDirectoryW((pd + L"\\Ubisoft").c_str(), nullptr);
        CreateDirectoryW(d.c_str(), nullptr);
        wchar_t real[MAX_PATH];
        DWORD n = GetEnvironmentVariableW(L"ProgramData", real, MAX_PATH);
        if (n && n < MAX_PATH)
            CopyFileW((std::wstring(real) + L"\\Ubisoft\\Conviction\\ConvictionUserPC.ini").c_str(),
                      (d + L"\\ConvictionUserPC.ini").c_str(), FALSE);
        SetEnvironmentVariableW(L"SCC_PROGRAMDATA", pd.c_str());
    }

    // child command line
    std::wstring cmd = L"\"" + child + L"\" --child --exe \"" + exe + L"\" --wait " + std::to_wstring(waitS);
    cmd += L" --render " + std::to_wstring(renderMs);
    for (auto& m : mods)
        for (auto& a : m.asi) cmd += L" \"" + a + L"\"";
    STARTUPINFOW si = {sizeof(si)};
    PROCESS_INFORMATION pi;
    if (!CreateProcessW(child.c_str(), &cmd[0], nullptr, nullptr, TRUE, CREATE_SUSPENDED, nullptr, run.c_str(), &si, &pi)) {
        fprintf(stderr, "error: CreateProcess failed %lu\n", GetLastError());
        return 2;
    }
    // reserve the exe's range (and 0x10000000 for Lead3DEngine) before the child's start-up can use it
    if (!VirtualAllocEx(pi.hProcess, reinterpret_cast<void*>(pe.imageBase), pe.sizeOfImage, MEM_RESERVE, PAGE_NOACCESS))
        fprintf(stderr, "warning: reserving %08lX in the child failed (%lu)\n", pe.imageBase, GetLastError());
    VirtualAllocEx(pi.hProcess, reinterpret_cast<void*>(0x10000000), 0x63000, MEM_RESERVE, PAGE_NOACCESS);
    printf("\n--- host ---\n");
    ResumeThread(pi.hThread);
    DWORD limit = waitS * 1000 + 30000;
    bool hung = WaitForSingleObject(pi.hProcess, limit) == WAIT_TIMEOUT;
    if (hung) TerminateProcess(pi.hProcess, 4);
    DWORD code = 0;
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);

    std::string report;
    ReadAll(run + L"\\harness.txt", report);
    if (hung) printf("HANG  the child did not finish within %lu s; killed\n", limit / 1000);
    bool crashed = report.find("CRASH ") != std::string::npos;
    if (!hung && !crashed && code >= 0xC0000000u) {
        // died from an exception another top-level filter (Guard / System crash dumps) took over
        crashed = true;
        std::string lastFault;
        for (auto& l : Lines(report))
            if (l.compare(0, 6, "FAULT ") == 0) lastFault = l;
        printf("CRASH child died with %08lX; last first-chance fault: %s\n", code,
               lastFault.empty() ? "(none recorded)" : lastFault.c_str());
        report += "CRASH exit " + lastFault + "\n";
    } else if (code != 0 && code != 3 && !hung) {
        printf("EXIT  child exit code %08lX\n", code);
    }

    // logs
    std::wstring logDir = run + L"\\scripts\\.log";
    for (auto& f : ListFiles(logDir, L"*")) {
        std::string s;
        ReadAll(logDir + L"\\" + f, s);
        printf("\n--- scripts\\.log\\%s (%zu bytes) ---\n", Narrow(f).c_str(), s.size());
        if (EndsWithI(f, L".log") || EndsWithI(f, L".txt")) {
            std::string t;  // stdout is text mode: CRLF from the file would come out as CR CR LF
            for (char c : s)
                if (c != '\r') t += c;
            s.swap(t);
            fwrite(s.data(), 1, s.size(), stdout);
            if (!s.empty() && s.back() != '\n') printf("\n");
        }
    }

    // summary
    printf("\n--- summary (%s) ---\n", crashed ? "HOST CRASHED" : hung ? "HOST HUNG" : code ? "child failed" : "ok");
    for (auto& m : mods) {
        for (auto& a : m.asi) {
            std::string an = Narrow(a), stem = an.substr(0, an.size() - 4);
            const char* load = "not reached";
            for (auto& l : Lines(report))
                if (l.compare(0, 6 + an.size(), "LOAD  " + an) == 0) load = l.find(" OK ") != std::string::npos ? "loaded" : "LOAD FAILED";
            std::string log;
            bool hasLog = ReadAll(logDir + L"\\" + std::wstring(a.begin(), a.end() - 4) + L".log", log);
            auto ls = Lines(log);
            std::string last = ls.empty() ? "" : ls.back();
            if (last.size() > 110) last = last.substr(0, 107) + "...";
            std::string crashHere;
            for (auto& l : Lines(report))
                if (l.compare(0, 6, "CRASH ") == 0 && ContainsI(l, an.c_str())) crashHere = " CRASH-IN-MOD";
            printf("%-28s %-11s %-23s %3zu log line(s)%s  %s\n", stem.c_str(), load,
                   hasLog ? Verdict(log) : "no log", ls.size(), crashHere.c_str(), last.c_str());
        }
    }
    printf("RESULT %s run=%s\n", crashed ? "crash" : hung ? "hang" : code ? "failed" : "ok", Narrow(run).c_str());
    return crashed ? 3 : hung ? 4 : code ? 1 : 0;
}

int wmain(int argc, wchar_t** argv) {
    bool child = false;
    std::wstring exe = kDefaultExe;
    DWORD waitS = 5;
    int renderMs = 0;
    std::vector<std::wstring> asis;
    for (int i = 1; i < argc; ++i)
        if (wcscmp(argv[i], L"--child") == 0) child = true;
    if (!child) return Parent(argc, argv);
    setvbuf(stdout, nullptr, _IONBF, 0);
    for (int i = 1; i < argc; ++i) {
        std::wstring a = argv[i];
        if (a == L"--child") continue;
        if (a == L"--exe" && i + 1 < argc) exe = argv[++i];
        else if (a == L"--wait" && i + 1 < argc) waitS = (DWORD)_wtoi(argv[++i]);
        else if (a == L"--render" && i + 1 < argc) renderMs = _wtoi(argv[++i]);
        else asis.push_back(a);
    }
    // never return through the CRT: that would run DLL_PROCESS_DETACH of the mods
    int rc = Child(exe, waitS * 1000, renderMs, asis);
    if (g_report) fflush(g_report);
    TerminateProcess(GetCurrentProcess(), (UINT)rc);
    return rc;
}
