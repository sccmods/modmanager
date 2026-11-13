// ConvictionINI - Ultimate ASI Loader plugin for Splinter Cell: Conviction (PC, Conviction_game.exe 1.04).
//
// One plugin for every INI packed in UMDS\Conviction.umd. It overrides keys of any INI the game reads
// from a plain text file, so nothing has to be repacked and no size limit applies.
//
//   scripts\ConvictionINI.asi            this plugin (may also sit in scripts\UMDMods\)
//   scripts\ConvictionINI.ini            its own settings: [ConvictionINI] Enabled=1, Log=0
//   ConvictionINI_<Name>.ini             overrides for <Name>.ini: [Section] + Key=Value lines (format below)
//
// Override files are looked up in the scripts folder first, then in scripts\UMDMods\; the first one
// found is the only one applied. "The scripts folder" is the folder this plugin loads from, or its
// parent when the plugin sits in scripts\UMDMods\. Both folders are listed once, when the plugin
// loads (ConvictionINI_*.ini / *.asi names only), so the ~90 INI reads cost no disk access except
// reading the override files that exist. Override files added while the game runs are not seen
// (the game reads its INIs at start-up anyway).
//
// Until v2 this was 86 plugins, ConvictionINI_<Name>.asi, one per INI, each applying the
// ConvictionINI_<Name>.ini next to it. Upgrading = delete every ConvictionINI_*.asi (scripts\ and
// scripts\UMDMods\), keep the .ini override files. If an old ConvictionINI_<Name>.asi is still there
// (in either folder, or loaded from anywhere), this plugin leaves <Name>.ini to it and logs that:
// applying the file twice would duplicate every +Key line. Only one copy of this plugin hooks:
// a copy in scripts\UMDMods\ stays off when scripts\ConvictionINI.asi exists, and any further copy
// finds the per-process event Local\ConvictionINI.Hook.<pid> already created and stays off.
//
// How the game reads its INIs (see notes\ini-overrides.md):
//   GConfig ([0x13A0FE0], TConfigCacheIni<char>, vtable 0xF40534) keeps a TMap<FString, FConfigFile>
//   at +4. FConfigCacheIni::Find (0x43EBAB) adds an entry for a file it has not seen and calls
//   FConfigFile::Read (0x43E7B0, __thiscall(file, const char* name, FFileManager*), ret 8), which
//   loads the text through GFileManager (so from the UMD) and parses it. ConfigFiles.ini [Preload]
//   loads every INI this way at start-up, before any object reads its config.
//
// This plugin hooks the entry of FConfigFile::Read. After the original returns, for <Name>.ini it
// applies ConvictionINI_<Name>.ini through GConfig's own SetString / SetArray / EmptySection
// (vtable +0x3C / +0x40 / +0x2C), then restores the file's Dirty flag so nothing is written back.
// The hook chains: when another plugin already put a jmp on the entry, this one calls that hook as
// its original, so other mods (and old per-INI plugins) can sit on the same function. A file being
// applied is not applied again if the game reads it again from inside the apply (it never does).
//
// Override file format (lines starting with ';', '#' or '//' are comments):
//   [Section]            section as in the original INI, e.g. [EchelonAI.ECoopHunterSpawner]
//   Key=Value            sets Key. If the same Key is given on several lines, those lines replace
//                        every value the key had (for lists such as m_astDiversionList).
//   +Key=Value           adds a value to the key, keeping the existing ones.
//   -Key                 removes the key (every value).
//   -Key=Value           removes that one value of the key.
//   -*                   empties the section before the lines of that section are applied.
// Values are taken like the game does: text after '=', surrounding quotes removed, and a
// " // comment" (whitespace then //) cut off.
// [ConvictionINI] in an override file holds that file's own switches: Enabled=0 skips the file,
// Log=1 logs what it changes (even with the plugin's Log=0).
//
// Log: scripts\.log\ConvictionINI.log, written when ConvictionINI.ini has Log=1, for override files
// with Log=1, and always for problems (an old plugin still installed, unknown game build, a fault).
//
// Build with /DSCC_TEST to get only the parser and the folder index (tests\test_ini.cpp).

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdarg.h>
#include <share.h>

namespace {

constexpr DWORD FN_ConfigFileRead = 0x0043E7B0;  // void __thiscall(FConfigFile*, const char* name, FFileManager*)
constexpr DWORD FN_MapFind = 0x0043DD0E;         // FConfigFile* __thiscall(TMap<FString,FConfigFile>*, FString*)
constexpr DWORD VA_GConfig = 0x013A0FE0;         // FConfigCache* (char)
constexpr DWORD VA_GConfig2 = 0x013A0FE4;        // second cache created right after it
constexpr DWORD VT_ConfigCacheIni = 0x00F40534;  // TConfigCacheIni<char>
constexpr DWORD CFG_Files = 0x4;                 // TMap<FString, FConfigFile>
constexpr DWORD FILE_Dirty = 0x18;
constexpr DWORD PAIR_Size = 0x34;                // section TMultiMap<FString,FString> pair
constexpr DWORD PAIR_Key = 0x4;
constexpr DWORD PAIR_Value = 0x1C;
constexpr DWORD STR_Size = 0x14;                 // FString in memory

// vtable slots of TConfigCacheIni<char>
constexpr DWORD VF_GetSectionPrivate = 0x28;  // TMultiMap* (section, force, const, file) -> 0x43EFCC
constexpr DWORD VF_EmptySection = 0x2C;       // (section, file) -> 0x43F243
constexpr DWORD VF_SetString = 0x3C;          // (section, key, value, file) -> 0x43F0B1
constexpr DWORD VF_SetArray = 0x40;           // (section, key, TArray<FString>*, file) -> 0x43F3E7

constexpr char kPrefix[] = "ConvictionINI_";
constexpr size_t kPrefixLen = sizeof(kPrefix) - 1;

char g_scripts[MAX_PATH];  // the scripts folder
char g_umd[MAX_PATH];      // scripts\UMDMods
char g_logPath[MAX_PATH];  // empty: no log possible
bool g_logOn = false;      // ConvictionINI.ini Log=1
bool g_logFailed = false;
FILE* g_log = nullptr;
CRITICAL_SECTION g_lock;   // log + the list of files being applied

// on: write this line (the plugin's Log, the override file's Log, or true for problems).
void Log(bool on, const char* fmt, ...) {
    if (!on || !g_logPath[0]) return;
    EnterCriticalSection(&g_lock);
    if (!g_log && !g_logFailed) {
        char dir[MAX_PATH];
        strcpy_s(dir, g_logPath);
        if (char* s = strrchr(dir, '\\')) *s = 0;
        CreateDirectoryA(dir, nullptr);  // logs go in scripts\.log
        g_log = _fsopen(g_logPath, "w", _SH_DENYWR);
        g_logFailed = !g_log;
    }
    if (g_log) {
        SYSTEMTIME t;
        GetLocalTime(&t);
        fprintf(g_log, "[%02d:%02d:%02d.%03d] ", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds);
        va_list ap;
        va_start(ap, fmt);
        vfprintf(g_log, fmt, ap);
        va_end(ap);
        fputc('\n', g_log);
        fflush(g_log);
    }
    LeaveCriticalSection(&g_lock);
}

template <class T>
bool Grow(T*& arr, int& max, int need) {
    if (need <= max) return true;
    int n = max ? max * 2 : 16;
    while (n < need) n *= 2;
    T* p = static_cast<T*>(realloc(arr, sizeof(T) * n));
    if (!p) return false;
    arr = p;
    max = n;
    return true;
}

const char* BaseName(const char* p) {
    const char* b = p;
    for (const char* q = p; *q; ++q)
        if (*q == '\\' || *q == '/') b = q + 1;
    return b;
}

// "Foo.ini" -> "Foo" in out; false when the name does not end in .ini (or is too long).
bool IniStem(const char* path, char* out, size_t outSize) {
    const char* b = BaseName(path);
    size_t n = strlen(b);
    if (n <= 4 || _stricmp(b + n - 4, ".ini") || n - 4 >= outSize) return false;
    memcpy(out, b, n - 4);
    out[n - 4] = 0;
    return true;
}

// ---------------------------------------------------------------------------------------------
// Folder index: which ConvictionINI_<Name>.ini / .asi exist in scripts\ and scripts\UMDMods\
// ---------------------------------------------------------------------------------------------
enum { DIR_Scripts = 0, DIR_UMDMods = 1, DIR_Count = 2 };
enum FileKind : BYTE { KIND_Ini, KIND_Asi };

struct IndexEntry {
    char* stem;  // <Name>
    BYTE dir;
    FileKind kind;
};

struct DirIndex {
    IndexEntry* e = nullptr;
    int n = 0, max = 0;

    // Records fileName if it is ConvictionINI_<Name>.ini or ConvictionINI_<Name>.asi (exactly that
    // extension: .asi.disabled / .asi.old are not plugins). Returns true if recorded.
    bool Add(int dir, const char* fileName) {
        size_t len = strlen(fileName);
        if (len <= kPrefixLen + 4 || _strnicmp(fileName, kPrefix, kPrefixLen)) return false;
        const char* ext = fileName + len - 4;
        FileKind kind;
        if (!_stricmp(ext, ".ini")) kind = KIND_Ini;
        else if (!_stricmp(ext, ".asi")) kind = KIND_Asi;
        else return false;
        size_t stemLen = len - 4 - kPrefixLen;
        char* stem = static_cast<char*>(malloc(stemLen + 1));
        if (!stem || !Grow(e, max, n + 1)) {
            free(stem);
            return false;
        }
        memcpy(stem, fileName + kPrefixLen, stemLen);
        stem[stemLen] = 0;
        e[n++] = IndexEntry{stem, static_cast<BYTE>(dir), kind};
        return true;
    }

    // Lists folder `path` as `dir`; returns the number of files recorded (0 if it doesn't exist).
    int Scan(int dir, const char* path) {
        if (!path || !path[0]) return 0;
        char pat[MAX_PATH];
        if (snprintf(pat, sizeof(pat), "%s\\%s*", path, kPrefix) >= (int)sizeof(pat)) return 0;
        WIN32_FIND_DATAA fd;
        HANDLE h = FindFirstFileA(pat, &fd);
        if (h == INVALID_HANDLE_VALUE) return 0;
        int added = 0;
        do {
            if (!(fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) && Add(dir, fd.cFileName)) ++added;
        } while (FindNextFileA(h, &fd));
        FindClose(h);
        return added;
    }

    // The folder (DIR_*) of the first `kind` file for <stem>, scripts before UMDMods; -1 if none.
    int Find(const char* stem, FileKind kind) const {
        int best = -1;
        for (int i = 0; i < n; ++i)
            if (e[i].kind == kind && !_stricmp(e[i].stem, stem) && (best < 0 || e[i].dir < best)) best = e[i].dir;
        return best;
    }

    void Clear() {
        for (int i = 0; i < n; ++i) free(e[i].stem);
        free(e);
        e = nullptr;
        n = max = 0;
    }
};

DirIndex g_index;

const char* DirPath(int dir) { return dir == DIR_Scripts ? g_scripts : g_umd; }

// ---------------------------------------------------------------------------------------------
// Override file
// ---------------------------------------------------------------------------------------------
enum OpKind { OP_SET, OP_ADD, OP_DEL_KEY, OP_DEL_VALUE, OP_EMPTY };

struct Op {
    OpKind kind;
    char* key;    // points into the file buffer
    char* value;
};

struct Section {
    char* name;
    Op* ops;
    int nOps, maxOps;
};

struct Overrides {
    char* text = nullptr;
    Section* secs = nullptr;
    int nSecs = 0, maxSecs = 0;
    bool enabled = true;
    bool log = false;
};

char* TrimInPlace(char* s) {
    while (*s == ' ' || *s == '\t') ++s;
    size_t n = strlen(s);
    while (n && (s[n - 1] == ' ' || s[n - 1] == '\t' || s[n - 1] == '\r' || s[n - 1] == '\n')) s[--n] = 0;
    return s;
}

// The value rules of FConfigFile::Read (0x43E957..0x43E9BD): quotes removed when the value starts and
// ends with one; otherwise a "//" preceded by a space or tab ends the value (trailing blanks removed).
char* CleanValue(char* v) {
    while (*v == ' ' || *v == '\t') ++v;  // the game keeps leading blanks; values never need them
    size_t n = strlen(v);
    while (n && (v[n - 1] == '\r' || v[n - 1] == '\n')) v[--n] = 0;
    if (n >= 2 && v[0] == '"' && v[n - 1] == '"') {
        v[n - 1] = 0;
        return v + 1;
    }
    char* c = strstr(v, "//");
    if (c && c > v && (c[-1] == ' ' || c[-1] == '\t')) {
        while (c > v && (c[-1] == ' ' || c[-1] == '\t')) --c;
        *c = 0;
    }
    n = strlen(v);
    while (n && (v[n - 1] == ' ' || v[n - 1] == '\t')) v[--n] = 0;
    return v;
}

void FreeOverrides(Overrides& o) {
    for (int i = 0; i < o.nSecs; ++i) free(o.secs[i].ops);
    free(o.secs);
    free(o.text);
    o = Overrides();
}

// Parses `text` (malloc'd, NUL-terminated; o takes ownership and edits it in place).
bool ParseOverrides(Overrides& o, char* text) {
    o.text = text;
    char* p = o.text;
    if ((BYTE)p[0] == 0xEF && (BYTE)p[1] == 0xBB && (BYTE)p[2] == 0xBF) p += 3;  // UTF-8 BOM
    Section* cur = nullptr;
    bool inOwn = false;
    while (*p) {
        char* line = p;
        char* e = p;
        while (*e && *e != '\n') ++e;
        p = *e ? e + 1 : e;
        *e = 0;
        line = TrimInPlace(line);
        if (!*line || *line == ';' || *line == '#' || (line[0] == '/' && line[1] == '/')) continue;
        size_t n = strlen(line);
        if (line[0] == '[' && line[n - 1] == ']') {
            line[n - 1] = 0;
            char* name = TrimInPlace(line + 1);
            inOwn = !_stricmp(name, "ConvictionINI");
            cur = nullptr;
            if (inOwn || !*name) continue;
            for (int i = 0; i < o.nSecs; ++i)
                if (!_stricmp(o.secs[i].name, name)) cur = &o.secs[i];
            if (!cur) {
                if (!Grow(o.secs, o.maxSecs, o.nSecs + 1)) return false;
                cur = &o.secs[o.nSecs++];
                cur->name = name;
                cur->ops = nullptr;
                cur->nOps = cur->maxOps = 0;
            }
            continue;
        }
        char* eq = strchr(line, '=');
        if (inOwn) {
            if (!eq) continue;
            *eq = 0;
            char* k = TrimInPlace(line);
            int v = atoi(TrimInPlace(eq + 1));
            if (!_stricmp(k, "Enabled")) o.enabled = v != 0;
            else if (!_stricmp(k, "Log")) o.log = v != 0;
            continue;
        }
        if (!cur) continue;  // keys before any section
        Op op{};
        if (!strcmp(line, "-*")) {
            op.kind = OP_EMPTY;
        } else {
            char first = line[0];
            char* k = line;
            if (first == '+' || first == '-') ++k;
            char* v = nullptr;
            if (eq) {
                *eq = 0;
                v = CleanValue(eq + 1);
            }
            k = TrimInPlace(k);
            if (!*k) continue;
            op.key = k;
            op.value = v;
            if (first == '+') {
                if (!v) continue;
                op.kind = OP_ADD;
            } else if (first == '-') {
                op.kind = v ? OP_DEL_VALUE : OP_DEL_KEY;
            } else {
                if (!v) continue;
                op.kind = OP_SET;
            }
        }
        if (!Grow(cur->ops, cur->maxOps, cur->nOps + 1)) return false;
        cur->ops[cur->nOps++] = op;
    }
    return true;
}

bool LoadOverrides(Overrides& o, const char* path) {
    FILE* f = _fsopen(path, "rb", _SH_DENYNO);
    if (!f) return false;
    fseek(f, 0, SEEK_END);
    long size = ftell(f);
    fseek(f, 0, SEEK_SET);
    if (size < 0 || size > 64 * 1024 * 1024) {
        fclose(f);
        return false;
    }
    char* text = static_cast<char*>(malloc(size + 1));
    if (!text) {
        fclose(f);
        return false;
    }
    size_t got = fread(text, 1, size, f);
    fclose(f);
    text[got] = 0;
    return ParseOverrides(o, text);
}

// A list of owned strings.
struct StrList {
    char** v = nullptr;
    int n = 0, max = 0;
    void Add(const char* s) {
        if (!Grow(v, max, n + 1)) return;
        v[n++] = _strdup(s);
    }
    void RemoveAt(int i) {
        free(v[i]);
        memmove(v + i, v + i + 1, sizeof(char*) * (n - i - 1));
        --n;
    }
    void Clear() {
        for (int i = 0; i < n; ++i) free(v[i]);
        n = 0;
    }
    ~StrList() {
        Clear();
        free(v);
    }
};

bool SameList(const StrList& a, const StrList& b) {
    if (a.n != b.n) return false;
    for (int i = 0; i < a.n; ++i)
        if (strcmp(a.v[i], b.v[i])) return false;
    return true;
}

// The new values of the key of s.ops[i], given its current values `before`: Key= lines (from op i
// on) replace them, then +Key / -Key / -Key=Value apply in file order. Marks every op of that key
// from i on in done[] (they are handled by this call).
void MergeKey(const Section& s, int i, const StrList& before, StrList& list, bool* done) {
    const char* key = s.ops[i].key;
    bool replaced = false;
    for (int j = i; j < s.nOps; ++j)
        if (s.ops[j].kind == OP_SET && !_stricmp(s.ops[j].key, key)) replaced = true;
    if (replaced) {
        for (int j = i; j < s.nOps; ++j)
            if (s.ops[j].kind == OP_SET && !_stricmp(s.ops[j].key, key)) list.Add(s.ops[j].value);
    } else {
        for (int j = 0; j < before.n; ++j) list.Add(before.v[j]);
    }
    for (int j = i; j < s.nOps; ++j) {
        const Op& op = s.ops[j];
        if (op.kind == OP_EMPTY || _stricmp(op.key, key)) continue;
        done[j] = true;
        if (op.kind == OP_ADD) {
            list.Add(op.value);
        } else if (op.kind == OP_DEL_KEY) {
            list.Clear();
        } else if (op.kind == OP_DEL_VALUE) {
            for (int k = list.n - 1; k >= 0; --k)
                if (!_stricmp(list.v[k], op.value)) list.RemoveAt(k);
        }
    }
}

#ifndef SCC_TEST
// ---------------------------------------------------------------------------------------------
// Game calls
// ---------------------------------------------------------------------------------------------
bool CheckBytes(DWORD va, const char* hex) {
    auto p = reinterpret_cast<const BYTE*>(va);
    __try {
        for (const char* h = hex; *h;) {
            while (*h == ' ') ++h;
            if (!*h) break;
            char b[3] = {h[0], h[1], 0};
            if (*p++ != (BYTE)strtoul(b, nullptr, 16)) return false;
            h += 2;
        }
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
}

// Shared with the other Conviction mods that patch code (see ConvictionBloom): one patch at a time.
// Bounded wait, so a stuck holder can never hang the loader.
bool WriteCode(DWORD at, const void* bytes, size_t n) {
    HANDLE m = CreateMutexA(nullptr, FALSE, "Local\\ConvictionCodePatch");
    DWORD w = m ? WaitForSingleObject(m, 2000) : WAIT_FAILED;
    bool locked = w == WAIT_OBJECT_0 || w == WAIT_ABANDONED;
    DWORD old;
    bool ok = VirtualProtect(reinterpret_cast<void*>(at), n, PAGE_EXECUTE_READWRITE, &old) != 0;
    if (ok) {
        memcpy(reinterpret_cast<void*>(at), bytes, n);
        VirtualProtect(reinterpret_cast<void*>(at), n, old, &old);
        FlushInstructionCache(GetCurrentProcess(), reinterpret_cast<void*>(at), n);
    }
    if (locked) ReleaseMutex(m);
    if (m) CloseHandle(m);
    return ok;
}

struct FakeStr {  // read-only view laid out like FString (0x14 bytes)
    const char* data;
    int num;
    int max;
    int pad0, pad1;
};
static_assert(sizeof(FakeStr) == STR_Size, "FString size");

struct FakeArray {
    FakeStr* data;
    int num;
    int max;
    int pad;
};

FakeStr Str(const char* s) {
    FakeStr f{};
    f.data = s;
    f.num = f.max = (int)strlen(s) + 1;
    return f;
}

inline void** VT(void* obj) { return *reinterpret_cast<void***>(obj); }

using MapFindFn = void*(__thiscall*)(void* map, FakeStr* key);
using GetSectionFn = BYTE*(__thiscall*)(void* cfg, const char* sec, int force, int isConst, const char* file);
using EmptySectionFn = void(__thiscall*)(void* cfg, const char* sec, const char* file);
using SetStringFn = void(__thiscall*)(void* cfg, const char* sec, const char* key, const char* val, const char* file);
using SetArrayFn = void(__thiscall*)(void* cfg, const char* sec, const char* key, FakeArray* vals, const char* file);

const char* StrData(BYTE* fstr) {
    const char* d = *reinterpret_cast<const char**>(fstr);
    int num = *reinterpret_cast<int*>(fstr + 4);
    return (num && d) ? d : "";
}

void ExistingValues(void* cfg, const char* sec, const char* key, const char* file, StrList& out) {
    BYTE* map = reinterpret_cast<GetSectionFn>(VT(cfg)[VF_GetSectionPrivate / 4])(cfg, sec, 0, 1, file);
    if (!map) return;
    BYTE* pairs = *reinterpret_cast<BYTE**>(map);
    int num = *reinterpret_cast<int*>(map + 4);
    for (int i = 0; i < num; ++i) {
        BYTE* pr = pairs + i * PAIR_Size;
        if (!_stricmp(StrData(pr + PAIR_Key), key)) out.Add(StrData(pr + PAIR_Value));
    }
}

struct ApplyCtx {
    const char* name;  // the INI as the game named it
    bool log;
    int applied;
};

void ApplySection(void* cfg, ApplyCtx& c, Section& s) {
    for (int i = 0; i < s.nOps; ++i) {
        if (s.ops[i].kind == OP_EMPTY) {
            reinterpret_cast<EmptySectionFn>(VT(cfg)[VF_EmptySection / 4])(cfg, s.name, c.name);
            Log(c.log, "  [%s] emptied", s.name);
            ++c.applied;
            break;
        }
    }
    bool* done = static_cast<bool*>(calloc(s.nOps ? s.nOps : 1, sizeof(bool)));
    if (!done) return;
    for (int i = 0; i < s.nOps; ++i) {
        if (done[i] || s.ops[i].kind == OP_EMPTY) continue;
        const char* key = s.ops[i].key;
        StrList before, list;
        ExistingValues(cfg, s.name, key, c.name, before);
        MergeKey(s, i, before, list, done);
        if (SameList(before, list)) {
            Log(c.log, "  [%s] %s unchanged", s.name, key);
            continue;
        }
        if (before.n <= 1 && list.n == 1) {
            reinterpret_cast<SetStringFn>(VT(cfg)[VF_SetString / 4])(cfg, s.name, key, list.v[0], c.name);
            Log(c.log, "  [%s] %s=%s (was %s)", s.name, key, list.v[0], before.n ? before.v[0] : "<unset>");
        } else {
            FakeStr* strs = static_cast<FakeStr*>(calloc(list.n ? list.n : 1, sizeof(FakeStr)));
            if (!strs) continue;
            for (int k = 0; k < list.n; ++k) strs[k] = Str(list.v[k]);
            FakeArray arr{strs, list.n, list.n, 0};
            reinterpret_cast<SetArrayFn>(VT(cfg)[VF_SetArray / 4])(cfg, s.name, key, &arr, c.name);
            free(strs);
            Log(c.log, "  [%s] %s: %d value(s) -> %d value(s)", s.name, key, before.n, list.n);
            for (int k = 0; k < list.n; ++k) Log(c.log, "      %s=%s", key, list.v[k]);
        }
        ++c.applied;
    }
    free(done);
}

// The cache whose file map holds `file` under `name`, or null.
void* OwningCache(void* file, const char* name) {
    const DWORD globals[2] = {VA_GConfig, VA_GConfig2};
    for (DWORD g : globals) {
        void* cfg = *reinterpret_cast<void**>(g);
        if (!cfg || *reinterpret_cast<DWORD*>(cfg) != VT_ConfigCacheIni) continue;
        FakeStr key = Str(name);
        void* found = reinterpret_cast<MapFindFn>(FN_MapFind)(static_cast<BYTE*>(cfg) + CFG_Files, &key);
        if (found == file) return cfg;
    }
    return nullptr;
}

// Applies every section; false if that faulted part-way. Kept apart so the caller always puts the
// file's dirty flag back (a fault must not make the game write the merged INI to disk). The lists
// of the section that faulted are not freed then (a few small strings, only after a fault).
bool ApplySections(void* cfg, ApplyCtx& c, Overrides& o) {
    __try {
        for (int i = 0; i < o.nSecs; ++i) ApplySection(cfg, c, o.secs[i]);
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        Log(true, "%s: applying the overrides faulted (code %08lX); the file may be partly overridden", c.name,
            GetExceptionCode());
        return false;
    }
}

void ApplyOverrides(void* file, const char* name, const char* path) {
    Overrides o;
    if (!LoadOverrides(o, path)) {
        Log(true, "%s: could not read %s; nothing applied", name, path);
        FreeOverrides(o);
        return;
    }
    ApplyCtx c{name, g_logOn || o.log, 0};
    if (!o.enabled) {
        Log(c.log, "%s: %s has Enabled=0; skipped", name, path);
        FreeOverrides(o);
        return;
    }
    void* cfg = OwningCache(file, name);
    if (!cfg) {
        Log(c.log, "%s read, but no config cache owns it under that name; nothing applied", name);
        FreeOverrides(o);
        return;
    }
    int& dirty = *reinterpret_cast<int*>(static_cast<BYTE*>(file) + FILE_Dirty);
    int wasDirty = dirty;
    Log(c.log, "%s: applying %s", name, path);
    bool ok = ApplySections(cfg, c, o);
    dirty = wasDirty;  // never write the merged INI back to disk (also after a fault)
    if (ok) Log(c.log, "%s: %d change(s) applied", name, c.applied);
    FreeOverrides(o);
}

// Files being applied right now (re-entry guard, per file: a different INI read from inside an
// apply is still handled).
constexpr int kMaxActive = 16;
const char* g_active[kMaxActive];
int g_nActive = 0;

bool BeginApply(const char* stem) {
    bool ok = true;
    EnterCriticalSection(&g_lock);
    for (int i = 0; i < g_nActive; ++i)
        if (!_stricmp(g_active[i], stem)) ok = false;
    if (ok && g_nActive < kMaxActive) g_active[g_nActive++] = stem;
    else ok = false;
    LeaveCriticalSection(&g_lock);
    return ok;
}

void EndApply(const char* stem) {
    EnterCriticalSection(&g_lock);
    for (int i = g_nActive - 1; i >= 0; --i)
        if (g_active[i] == stem) {
            g_active[i] = g_active[--g_nActive];
            break;
        }
    LeaveCriticalSection(&g_lock);
}

void OnIniRead(void* file, const char* name) {
    char stem[MAX_PATH];
    if (!IniStem(name, stem, sizeof(stem))) return;
    int dir = g_index.Find(stem, KIND_Ini);
    if (dir < 0) {
        Log(g_logOn, "%s read; no override file", name);
        return;
    }
    char path[MAX_PATH], old[MAX_PATH];
    snprintf(path, sizeof(path), "%s\\%s%s.ini", DirPath(dir), kPrefix, stem);
    snprintf(old, sizeof(old), "%s%s.asi", kPrefix, stem);
    int oldDir = g_index.Find(stem, KIND_Asi);
    if (oldDir >= 0 || GetModuleHandleA(old)) {
        char where[MAX_PATH];
        if (oldDir >= 0) snprintf(where, sizeof(where), "%s\\%s", DirPath(oldDir), old);
        else if (!GetModuleFileNameA(GetModuleHandleA(old), where, sizeof(where))) strcpy_s(where, old);
        Log(true, "%s: old per-INI plugin %s is installed and applies its own override file; "
                  "%s skipped here so nothing is applied twice (delete the old .asi)", name, where, path);
        return;
    }
    if (!BeginApply(stem)) {
        Log(g_logOn, "%s read again while its overrides are being applied; left alone", name);
        return;
    }
    __try {
        ApplyOverrides(file, name, path);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        Log(true, "%s: applying %s faulted (code %08lX); the file may be partly overridden", name, path,
            GetExceptionCode());
    }
    EndApply(stem);
}

using ReadFn = void(__fastcall*)(void* file, void* edx, const char* name, void* fm);
ReadFn g_origRead;

void __fastcall Hook_Read(void* file, void* edx, const char* name, void* fm) {
    g_origRead(file, edx, name, fm);
    if (name) OnIniRead(file, name);
}

// Entry hook that chains onto an existing jmp (another plugin) or relocates the vanilla prologue.
bool InstallReadHook() {
    BYTE* at = reinterpret_cast<BYTE*>(FN_ConfigFileRead);
    if (at[0] == 0xE9) {
        DWORD prev = FN_ConfigFileRead + 5 + *reinterpret_cast<int*>(at + 1);
        g_origRead = reinterpret_cast<ReadFn>(prev);
        Log(g_logOn, "FConfigFile::Read already hooked (-> %08lX); chaining", prev);
    } else {
        // push ebp; lea ebp,[esp-70h]  (5 bytes, position independent)
        if (!CheckBytes(FN_ConfigFileRead, "55 8D 6C 24 90 81 EC 94 00 00 00 53 89 4D 68 E8")) {
            Log(true, "FConfigFile::Read at %08lX has unexpected bytes; disabled", FN_ConfigFileRead);
            return false;
        }
        auto t = static_cast<BYTE*>(VirtualAlloc(nullptr, 16, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE));
        if (!t) return false;
        memcpy(t, at, 5);
        t[5] = 0xE9;
        *reinterpret_cast<DWORD*>(t + 6) = (FN_ConfigFileRead + 5) - reinterpret_cast<DWORD>(t + 10);
        FlushInstructionCache(GetCurrentProcess(), t, 16);
        g_origRead = reinterpret_cast<ReadFn>(t);
    }
    BYTE j[5] = {0xE9};
    *reinterpret_cast<DWORD*>(j + 1) = reinterpret_cast<DWORD>(&Hook_Read) - (FN_ConfigFileRead + 5);
    return WriteCode(FN_ConfigFileRead, j, 5);
}

bool CheckGame() {
    if (GetModuleHandleA(nullptr) != reinterpret_cast<HMODULE>(0x400000)) return false;
    // vtable slots this plugin calls, the map lookup and the Find code that calls Read
    const DWORD* vt = reinterpret_cast<const DWORD*>(VT_ConfigCacheIni);
    __try {
        if (vt[VF_GetSectionPrivate / 4] != 0x0043EFCC || vt[VF_EmptySection / 4] != 0x0043F243 ||
            vt[VF_SetString / 4] != 0x0043F0B1 || vt[VF_SetArray / 4] != 0x0043F3E7)
            return false;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return false;
    }
    return CheckBytes(FN_MapFind, "53 56 8B D9 8B 73") &&
           CheckBytes(0x0043EBEC, "8D 7E 04 50 8B CF E8 17 F1 FF FF") &&  // Find: map at cache+4, MapFind
           CheckBytes(0x0043EC94, "E8 17 FB FF FF") &&                     // Find calls Read
           CheckBytes(0x0043EA3B, "C2 08 00") &&                           // Read: ret 8
           CheckBytes(0x0044552D, "A3 E0 0F 3A 01");                       // GConfig store
}
#endif  // !SCC_TEST

// Sets g_scripts / g_umd from the folder the plugin loads from: that folder is the scripts folder,
// unless it is named UMDMods, then its parent is. Returns true when the plugin sits in UMDMods.
bool SetFolders(const char* asiDir) {
    strcpy_s(g_scripts, asiDir);
    size_t n = strlen(g_scripts);
    while (n > 3 && (g_scripts[n - 1] == '\\' || g_scripts[n - 1] == '/')) g_scripts[--n] = 0;
    bool inUmd = false;
    char* s = strrchr(g_scripts, '\\');
    if (s && !_stricmp(s + 1, "UMDMods")) {
        *s = 0;
        inUmd = true;
    }
    snprintf(g_umd, sizeof(g_umd), "%s\\UMDMods", g_scripts);
    return inUmd;
}

}  // namespace

#ifndef SCC_TEST
BOOL APIENTRY DllMain(HMODULE mod, DWORD reason, LPVOID) {
    if (reason != DLL_PROCESS_ATTACH) return TRUE;
    DisableThreadLibraryCalls(mod);
    char exe[MAX_PATH];
    GetModuleFileNameA(nullptr, exe, MAX_PATH);
    if (_stricmp(BaseName(exe), "Conviction_game.exe")) return TRUE;

    InitializeCriticalSection(&g_lock);
    char path[MAX_PATH], dir[MAX_PATH];
    GetModuleFileNameA(mod, path, MAX_PATH);
    strcpy_s(dir, path);
    if (char* s = strrchr(dir, '\\')) *s = 0;
    bool inUmd = SetFolders(dir);

    char ini[MAX_PATH];
    snprintf(ini, sizeof(ini), "%s\\ConvictionINI.ini", g_scripts);
    if (GetFileAttributesA(ini) == INVALID_FILE_ATTRIBUTES && inUmd)
        snprintf(ini, sizeof(ini), "%s\\ConvictionINI.ini", dir);  // settings next to the plugin
    bool enabled = GetPrivateProfileIntA("ConvictionINI", "Enabled", 1, ini) != 0;
    g_logOn = GetPrivateProfileIntA("ConvictionINI", "Log", 0, ini) != 0;
    snprintf(g_logPath, sizeof(g_logPath), "%s\\.log\\ConvictionINI.log", g_scripts);

    Log(g_logOn, "ConvictionINI 2 loaded from %s (settings %s): Enabled=%d Log=%d", path, ini, enabled, g_logOn);
    if (!enabled) return TRUE;
    if (inUmd) {
        char rootAsi[MAX_PATH];
        snprintf(rootAsi, sizeof(rootAsi), "%s\\ConvictionINI.asi", g_scripts);
        if (GetFileAttributesA(rootAsi) != INVALID_FILE_ATTRIBUTES) {
            Log(true, "%s exists; it takes precedence, so the copy in UMDMods stays off", rootAsi);
            return TRUE;
        }
    }
    char evName[64];
    snprintf(evName, sizeof(evName), "Local\\ConvictionINI.Hook.%lu", GetCurrentProcessId());
    HANDLE ev = CreateEventA(nullptr, TRUE, FALSE, evName);  // kept open for the process lifetime
    if (ev && GetLastError() == ERROR_ALREADY_EXISTS) {
        Log(true, "Another copy of ConvictionINI.asi is already active in this process; this one (%s) stays off", path);
        CloseHandle(ev);
        return TRUE;
    }
    if (!CheckGame()) {
        Log(true, "Unexpected Conviction_game.exe build; disabled");
        return TRUE;
    }
    int nScripts = g_index.Scan(DIR_Scripts, g_scripts);
    int nUmd = g_index.Scan(DIR_UMDMods, g_umd);
    int nIni = 0, nAsi = 0;
    for (int i = 0; i < g_index.n; ++i) (g_index.e[i].kind == KIND_Ini ? nIni : nAsi)++;
    Log(g_logOn, "Indexed %d file(s) in %s and %d in %s: %d override file(s), %d old per-INI plugin(s)",
        nScripts, g_scripts, nUmd, g_umd, nIni, nAsi);
    if (nAsi)
        Log(true, "%d old ConvictionINI_<Name>.asi plugin(s) found; the INIs they handle are skipped here "
                  "(delete them and keep the .ini files)", nAsi);
    bool hooked = InstallReadHook();
    Log(g_logOn || !hooked, "%s", hooked ? "Hook installed on FConfigFile::Read" : "Hook install failed");
    return TRUE;
}
#endif
