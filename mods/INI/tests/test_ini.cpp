// Unit tests for ConvictionINI's override-file parser, key merging and folder index. No game memory
// is touched: the plugin source is built with SCC_TEST, which leaves out the hook and DllMain.
// Build and run: tests\build.bat

#define SCC_TEST
#include "../src/ConvictionINI.cpp"

static int g_fail = 0, g_pass = 0;

#define CHECK(c)                                                       \
    do {                                                               \
        if (c) {                                                       \
            ++g_pass;                                                  \
        } else {                                                       \
            ++g_fail;                                                  \
            printf("FAIL %s:%d: %s\n", __FILE__, __LINE__, #c);        \
        }                                                              \
    } while (0)

static bool Eq(const char* a, const char* b) { return a && b && !strcmp(a, b); }

static void Parse(Overrides& o, const char* text) {
    char* t = _strdup(text);
    CHECK(ParseOverrides(o, t));
}

static Section* Sec(Overrides& o, const char* name) {
    for (int i = 0; i < o.nSecs; ++i)
        if (!_stricmp(o.secs[i].name, name)) return &o.secs[i];
    return nullptr;
}

static void TestParser() {
    Overrides o;
    Parse(o,
          "\xEF\xBB\xBF; header comment\r\n"
          "Orphan=1\r\n"                       // before any section: ignored
          "[ConvictionINI]\r\n"
          "Enabled = 0\r\n"
          "Log=1\r\n"
          "[Echelon.EHunterMatchManager]\r\n"
          "  m_fStatsDisplayTime = 20.0 // seconds\r\n"
          "# hash comment\r\n"
          "// slash comment\r\n"
          "Quoted=\"a // b\"\r\n"
          "Url=http://x//y\r\n"              // no blank before //: kept
          "+m_List=A\r\n"
          "-m_Gone\r\n"
          "-m_List=B\r\n"
          "NoEquals\r\n"                     // plain key without '=': ignored
          "+NoValue\r\n"                     // + without value: ignored
          "=5\r\n"                           // empty key: ignored
          "-*\r\n"
          "[  Second  ]\r\n"
          "K=1\r\n"
          "[echelon.ehuntermatchmanager]\r\n"  // same section again (any case): merged
          "Late=2\n"                         // LF only
          "[]\r\n"
          "Lost=3\r\n"                       // under an empty section name: ignored
          "Last=end");                       // no newline at the end
    CHECK(!o.enabled);
    CHECK(o.log);
    CHECK(o.nSecs == 2);
    Section* a = Sec(o, "Echelon.EHunterMatchManager");
    CHECK(a && a->nOps == 8);
    if (a && a->nOps == 8) {
        CHECK(a->ops[0].kind == OP_SET && Eq(a->ops[0].key, "m_fStatsDisplayTime") && Eq(a->ops[0].value, "20.0"));
        CHECK(a->ops[1].kind == OP_SET && Eq(a->ops[1].key, "Quoted") && Eq(a->ops[1].value, "a // b"));
        CHECK(a->ops[2].kind == OP_SET && Eq(a->ops[2].value, "http://x//y"));
        CHECK(a->ops[3].kind == OP_ADD && Eq(a->ops[3].key, "m_List") && Eq(a->ops[3].value, "A"));
        CHECK(a->ops[4].kind == OP_DEL_KEY && Eq(a->ops[4].key, "m_Gone") && !a->ops[4].value);
        CHECK(a->ops[5].kind == OP_DEL_VALUE && Eq(a->ops[5].key, "m_List") && Eq(a->ops[5].value, "B"));
        CHECK(a->ops[6].kind == OP_EMPTY);
        CHECK(a->ops[7].kind == OP_SET && Eq(a->ops[7].key, "Late") && Eq(a->ops[7].value, "2"));
    }
    Section* b = Sec(o, "Second");
    CHECK(b && b->nOps == 1 && Eq(b->ops[0].key, "K") && Eq(b->ops[0].value, "1"));
    CHECK(!Sec(o, "") && !Sec(o, "ConvictionINI"));
    FreeOverrides(o);

    // Defaults when the file has no [ConvictionINI]; empty value allowed for Key=
    Overrides d;
    Parse(d, "[S]\nKey=\nTrail=x   \t\n");
    CHECK(d.enabled && !d.log);
    CHECK(d.nSecs == 1 && d.secs[0].nOps == 2 && Eq(d.secs[0].ops[0].value, "") && Eq(d.secs[0].ops[1].value, "x"));
    FreeOverrides(d);

    // Empty file
    Overrides e;
    Parse(e, "");
    CHECK(e.nSecs == 0 && e.enabled);
    FreeOverrides(e);

    // Many sections and keys (array growth)
    char* big = static_cast<char*>(malloc(200000));
    char* p = big;
    for (int s = 0; s < 40; ++s) {
        p += sprintf(p, "[Sec%d]\n", s);
        for (int k = 0; k < 50; ++k) p += sprintf(p, "+K%d=V%d\n", k, s);
    }
    Overrides g;
    CHECK(ParseOverrides(g, big));
    CHECK(g.nSecs == 40 && g.secs[39].nOps == 50 && Eq(g.secs[39].ops[49].value, "V39"));
    FreeOverrides(g);
}

static void List(StrList& l, const char* csv) {
    char buf[256];
    strcpy_s(buf, csv);
    for (char* t = strtok(buf, ","); t; t = strtok(nullptr, ",")) l.Add(t);
}

static bool ListIs(const StrList& l, const char* csv) {
    StrList want;
    if (*csv) List(want, csv);
    return SameList(l, want);
}

// Merges every key of the section like ApplySection does; `before` holds the current values of key `which`.
static void Merge(const char* text, const char* before, const char* expect, int expectDone) {
    Overrides o;
    Parse(o, text);
    CHECK(o.nSecs == 1);
    if (o.nSecs != 1) return;
    Section& s = o.secs[0];
    bool done[64] = {};
    StrList b, out;
    if (*before) List(b, before);
    MergeKey(s, 0, b, out, done);
    if (!ListIs(out, expect)) {
        printf("  merge of [%s] got:", text);
        for (int i = 0; i < out.n; ++i) printf(" '%s'", out.v[i]);
        printf("  expected: %s\n", expect);
    }
    CHECK(ListIs(out, expect));
    int n = 0;
    for (int i = 0; i < s.nOps; ++i) n += done[i];
    CHECK(n == expectDone);
    FreeOverrides(o);
}

static void TestMerge() {
    Merge("[S]\nK=1\n", "0", "1", 1);                          // plain set
    Merge("[S]\nK=a\nK=b\n", "x,y,z", "a,b", 2);               // repeated Key= replaces the list
    Merge("[S]\n+K=c\n", "a,b", "a,b,c", 1);                   // add keeps existing
    Merge("[S]\n-K=b\n", "a,b,B,c", "a,c", 1);                 // remove one value (any case, every copy)
    Merge("[S]\n-K\n", "a,b", "", 1);                          // remove key
    Merge("[S]\n-K\n+K=n\n", "a,b", "n", 2);                   // remove then add
    Merge("[S]\n+K=n\n-K\n", "a,b", "", 2);                    // add then remove: file order
    Merge("[S]\n+K=c\nK=a\n", "x", "a,c", 2);                  // Key= lines first, then + lines
    Merge("[S]\nk=1\nOther=2\nK=3\n", "", "1,3", 2);           // keys compare case-insensitively
    Merge("[S]\n+K=a\n", "", "a", 1);                          // add to an unset key
    Merge("[S]\nK=1\n", "1", "1", 1);                          // unchanged
}

static void TestIniStem() {
    char s[MAX_PATH];
    CHECK(IniStem("HunterMatchManager.ini", s, sizeof(s)) && Eq(s, "HunterMatchManager"));
    CHECK(IniStem("..\\Config\\NPC_Sychev.INI", s, sizeof(s)) && Eq(s, "NPC_Sychev"));
    CHECK(IniStem("a/b/X.y.ini", s, sizeof(s)) && Eq(s, "X.y"));
    CHECK(!IniStem("Conviction.int", s, sizeof(s)));
    CHECK(!IniStem(".ini", s, sizeof(s)));
    CHECK(!IniStem("User", s, sizeof(s)));
    char tiny[4];
    CHECK(!IniStem("Long.ini", tiny, sizeof(tiny)));
}

static void TestIndex() {
    DirIndex x;
    CHECK(x.Add(DIR_UMDMods, "ConvictionINI_AiConfig.ini"));
    CHECK(x.Add(DIR_Scripts, "convictionini_aiconfig.INI"));
    CHECK(x.Add(DIR_UMDMods, "ConvictionINI_NPC_Sychev.ini"));
    CHECK(x.Add(DIR_UMDMods, "ConvictionINI_Gameflow.asi"));
    CHECK(!x.Add(DIR_Scripts, "ConvictionINI_Gameflow.asi.disabled"));
    CHECK(!x.Add(DIR_Scripts, "ConvictionINI_Gameflow.asi.old"));
    CHECK(!x.Add(DIR_Scripts, "ConvictionINI_Gameflow.ini.bak"));
    CHECK(!x.Add(DIR_Scripts, "ConvictionINI.ini"));   // the plugin's own settings
    CHECK(!x.Add(DIR_Scripts, "ConvictionINI.asi"));
    CHECK(!x.Add(DIR_Scripts, "ConvictionINI_.ini"));  // no name
    CHECK(!x.Add(DIR_Scripts, "ConvictionWhistle.ini"));
    CHECK(x.n == 4);
    CHECK(x.Find("AIConfig", KIND_Ini) == DIR_Scripts);  // scripts wins over UMDMods
    CHECK(x.Find("NPC_Sychev", KIND_Ini) == DIR_UMDMods);
    CHECK(x.Find("Gameflow", KIND_Ini) == -1);
    CHECK(x.Find("Gameflow", KIND_Asi) == DIR_UMDMods);
    CHECK(x.Find("AiConfig", KIND_Asi) == -1);
    CHECK(x.Find("NPC", KIND_Ini) == -1);  // no prefix matching
    x.Clear();
    CHECK(x.n == 0);

    // Real folders: <tmp>\scripts\ and <tmp>\scripts\UMDMods\, found from either plugin location.
    char tmp[MAX_PATH], root[MAX_PATH], scripts[MAX_PATH], umd[MAX_PATH], f[MAX_PATH];
    GetTempPathA(sizeof(tmp), tmp);
    snprintf(root, sizeof(root), "%sscc-ini-test-%lu", tmp, GetCurrentProcessId());
    snprintf(scripts, sizeof(scripts), "%s\\scripts", root);
    snprintf(umd, sizeof(umd), "%s\\UMDMods", scripts);
    CreateDirectoryA(root, nullptr);
    CreateDirectoryA(scripts, nullptr);
    CreateDirectoryA(umd, nullptr);
    const char* inScripts[] = {"ConvictionINI_AiConfig.ini", "ConvictionINI.ini", "ConvictionINI.asi",
                               "ConvictionWhistle.ini", "ConvictionINI_Old.asi.disabled"};
    const char* inUmd[] = {"ConvictionINI_AiConfig.ini", "ConvictionINI_Gameflow.ini", "ConvictionINI_Gameflow.asi"};
    for (const char* n : inScripts) {
        snprintf(f, sizeof(f), "%s\\%s", scripts, n);
        fclose(fopen(f, "wb"));
    }
    for (const char* n : inUmd) {
        snprintf(f, sizeof(f), "%s\\%s", umd, n);
        fclose(fopen(f, "wb"));
    }
    snprintf(f, sizeof(f), "%s\\ConvictionINI_Folder.ini", scripts);  // a folder, not a file
    CreateDirectoryA(f, nullptr);

    for (int from = 0; from < 3; ++from) {
        char asiDir[MAX_PATH];
        if (from == 0) strcpy_s(asiDir, scripts);
        else if (from == 1) snprintf(asiDir, sizeof(asiDir), "%s\\umdmods", scripts);  // any case
        else snprintf(asiDir, sizeof(asiDir), "%s\\", scripts);                        // trailing slash
        bool inUmdDir = SetFolders(asiDir);
        CHECK(inUmdDir == (from == 1));
        CHECK(!_stricmp(g_scripts, scripts));
        CHECK(!_stricmp(g_umd, umd));
        DirIndex r;
        CHECK(r.Scan(DIR_Scripts, g_scripts) == 1);
        CHECK(r.Scan(DIR_UMDMods, g_umd) == 3);
        CHECK(r.Find("AiConfig", KIND_Ini) == DIR_Scripts);
        CHECK(r.Find("Gameflow", KIND_Ini) == DIR_UMDMods);
        CHECK(r.Find("Gameflow", KIND_Asi) == DIR_UMDMods);
        CHECK(r.Find("Old", KIND_Asi) == -1);
        CHECK(r.Find("Folder", KIND_Ini) == -1);
        r.Clear();
    }
    DirIndex none;
    CHECK(none.Scan(DIR_Scripts, "C:\\no\\such\\folder") == 0 && none.n == 0);
    CHECK(none.Scan(DIR_Scripts, "") == 0);

    // A real override file read through LoadOverrides
    snprintf(f, sizeof(f), "%s\\ConvictionINI_AiConfig.ini", scripts);
    FILE* w = fopen(f, "wb");
    fputs("[ConvictionINI]\r\nLog=1\r\n[EchelonAI.EAIManager]\r\nm_fX=2.5\r\n", w);
    fclose(w);
    Overrides lo;
    CHECK(LoadOverrides(lo, f));
    CHECK(lo.log && lo.enabled && lo.nSecs == 1 && Eq(lo.secs[0].ops[0].value, "2.5"));
    FreeOverrides(lo);
    Overrides missing;
    snprintf(f, sizeof(f), "%s\\nope.ini", scripts);
    CHECK(!LoadOverrides(missing, f));
    FreeOverrides(missing);

    // clean up
    for (const char* n : inScripts) {
        snprintf(f, sizeof(f), "%s\\%s", scripts, n);
        DeleteFileA(f);
    }
    for (const char* n : inUmd) {
        snprintf(f, sizeof(f), "%s\\%s", umd, n);
        DeleteFileA(f);
    }
    snprintf(f, sizeof(f), "%s\\ConvictionINI_Folder.ini", scripts);
    RemoveDirectoryA(f);
    RemoveDirectoryA(umd);
    RemoveDirectoryA(scripts);
    RemoveDirectoryA(root);
}

int main() {
    TestParser();
    TestMerge();
    TestIniStem();
    TestIndex();
    printf("%d passed, %d failed\n", g_pass, g_fail);
    return g_fail ? 1 : 0;
}
