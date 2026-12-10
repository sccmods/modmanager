// Offline shared-header regression test. It changes only this test process's mapped PE header.
// No game files or game code are loaded. Run steam_test.bat.
#include "scc.h"

int main(int argc, char** argv) {
    if (argc != 2) return 2;
    const int which = atoi(argv[1]);
    const DWORD stamps[] = {0, 0x4BF6EA5E, 0x55DC9376, 0x4C097BE1, 0x4C097BE1};
    const DWORD sizes[] = {0, 0x1121000, 0x1122000, 0x117A000, 0x1121000};
    if (which < 0 || which > 4) return 2;
    BYTE* base = reinterpret_cast<BYTE*>(GetModuleHandleA(nullptr));
    if (base != reinterpret_cast<BYTE*>(0x400000)) return 3;
    auto dos = reinterpret_cast<IMAGE_DOS_HEADER*>(base);
    auto nt = reinterpret_cast<IMAGE_NT_HEADERS32*>(base + dos->e_lfanew);
    DWORD old;
    if (!VirtualProtect(nt, sizeof(*nt), PAGE_READWRITE, &old)) return 4;
    nt->FileHeader.TimeDateStamp = stamps[which];
    nt->OptionalHeader.SizeOfImage = sizes[which];
    VirtualProtect(nt, sizeof(*nt), old, &old);
    const int expected = which == 4 ? scc::BUILD_UNKNOWN : which; // Steam stamp, wrong size
    if (scc::GameBuild() != expected || scc::GameImageSize() != (expected ? sizes[which] : 0)) return 5;
    if (scc::GameBuildStamp() != (expected ? stamps[which] : 0)) return 6;
    if (scc::GameBuildImage() != (expected ? sizes[which] : 0)) return 7;
    if (scc::UbiLayout() != (expected >= 2)) return 8;
    if (scc::SteamVA(0) || scc::SteamVA(0xFFFFFFFF)) return 9;
    const size_t count = sizeof(scc::kSteamAddresses) / sizeof(scc::kSteamAddresses[0]);
    for (size_t i = 0; i < count; ++i) {
        const auto& a = scc::kSteamAddresses[i];
        if (!a.ubi || !a.steam || (i && scc::kSteamAddresses[i - 1].ubi >= a.ubi)) return 10;
        if (scc::SteamVA(a.ubi) != a.steam) return 11;
        DWORD want = expected == 1 ? 123 : expected == 2 ? a.ubi : expected == 3 ? a.steam : 0;
        if (scc::VA(123, a.ubi) != want) return 12;
    }
    if (expected == 3 && scc::VA(123, 0xFFFFFFFF) != 0) return 13;
    const size_t sigCount = sizeof(scc::kSteamSignatures) / sizeof(scc::kSteamSignatures[0]);
    const char* fallback = "8B ?? 00";
    for (size_t i = 1; i < sigCount; ++i) {
        const auto& sig = scc::kSteamSignatures[i];
        if (!sig.va || !sig.hex || (i > 1 && scc::kSteamSignatures[i - 1].va >= sig.va)) return 17;
        if (scc::SteamPattern(sig.va, fallback) != (expected == 3 ? sig.hex : fallback)) return 18;
    }
    BYTE probe[] = {0x8B, 0x17, 0};
    DWORD probeVA = reinterpret_cast<DWORD>(probe);
    if (!scc::CheckBytes(probeVA, fallback) || scc::CheckBytes(probeVA, "8B 18 00")) return 19;
    if (scc::SteamPattern(0xFFFFFFFF, fallback) != fallback) return 20;
    // Renderer detection is independent: the Steam renderer uses the retail stamp.
    BYTE render[512] = {};
    auto rd = reinterpret_cast<IMAGE_DOS_HEADER*>(render);
    rd->e_magic = IMAGE_DOS_SIGNATURE;
    rd->e_lfanew = 0x80;
    auto rn = reinterpret_cast<IMAGE_NT_HEADERS32*>(render + 0x80);
    rn->FileHeader.TimeDateStamp = 0x4C097A39;
    HMODULE rm = reinterpret_cast<HMODULE>(render);
    if (scc::RenderBuild(rm) != scc::BUILD_RETAIL || scc::RVA(rm, 111, 222) != 111) return 14;
    rn->FileHeader.TimeDateStamp = 0x55DB6413;
    if (scc::RenderBuild(rm) != scc::BUILD_UBI2015 || scc::RVA(rm, 111, 222) != 222) return 15;
    rn->FileHeader.TimeDateStamp = 0x4C097BE1;
    rn->OptionalHeader.SizeOfImage = 0x117A000;
    if (scc::RenderBuild(rm) != scc::BUILD_UNKNOWN || scc::RVA(rm, 111, 222)) return 16;
    printf("PASS %s size=%lX wire=%08lX/%lX; %u sorted address lookups; renderer identities unchanged\n",
           scc::BuildName(expected), sizes[which], scc::GameBuildStamp(), scc::GameBuildImage(), unsigned(count));
    return 0;
}
