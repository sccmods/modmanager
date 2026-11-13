// Runs the plugin's FindPattern on Conviction_game.exe mapped as an image (no code executed).
#include "../src/ConvictionCorpseHits.cpp"
static int Check(HMODULE base, const Pattern& pat, DWORD expected, size_t operandOffset, const char* name) {
    unsigned char* site = FindPattern(base, pat);
    if (!site) { printf("%s: pattern not found\n", name); return 1; }
    UINT_PTR rva = site - (unsigned char*)base;
    printf("%s: site va 0x%IX (expected 0x%lX), operand 0x%08lX\n", name, rva + 0x400000, expected,
           *(DWORD*)(site + operandOffset));
    return rva == expected - 0x400000 ? 0 : 2;
}
int main() {
    HMODULE m = LoadLibraryExA("C:/Games/Splinter Cell Conviction/src/system/Conviction_game.exe", nullptr,
                               LOAD_LIBRARY_AS_IMAGE_RESOURCE);
    if (!m) { printf("load failed %lu\n", GetLastError()); return 1; }
    HMODULE base = (HMODULE)((UINT_PTR)m & ~(UINT_PTR)3);
    int r = Check(base, kLayerPattern, kLayerSite, kLayerImmOffset, "layer");
    r |= Check(base, kTimerPattern, kTimerSite, kTimerOperandOffset, "timer");
    r |= Check(base, kImpactPattern, kImpactSite, kImpactJeOffset, "impact gate (je bytes)");
    r |= Check(base, kTargetPattern, kTargetSite, kTargetCallOffset, "target check (call bytes)");
    {
        unsigned char* call = FindPattern(base, kTargetPattern) + kTargetCallOffset;
        LONG rel; memcpy(&rel, call + 1, 4);
        UINT_PTR t = (UINT_PTR)(call + 5 + rel) - (UINT_PTR)base + 0x400000;
        printf("target check original: 0x%IX (expected 0x%lX)\n", t, kTargetOriginal);
        if (t != kTargetOriginal) r |= 4;
    }
    return r;
}
