"""Build the final 512x512 Discord images from loading-video frames, plus stand-in difficulty badges."""
import os, subprocess, shutil
from PIL import Image, ImageDraw, ImageFilter

VID = r"C:\Games\Splinter Cell Conviction\data\Videos"
import sys
OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join("assets", "final")
TMP = os.path.join(OUT, "_tmp")
os.makedirs(TMP, exist_ok=True)

# key -> (video, seconds, crop-x of a 576x576 square in the 1040x576 frame)
def t8(dur, i): return dur * (i + 0.5) / 8
MAPS = {
    "01_market":     ("M01_Market_se010_Load_I", 13.2, 464),
    "02_museum":     ("M02_Musem_se010_Load_M", t8(60.05, 5), 232),
    "03_airfield":   ("M03_AirFi_se010_Load_A", t8(61.57, 4), 232),
    "04_fbcoste":    ("M04_FBCos_se010_Load_L", t8(114.45, 2), 232),
    "05_washington": ("M05_WasMo_se010_Load_W", t8(66.7, 5), 232),
    "06_whitebox":   ("M06_WindB_se010_Load_W", t8(60.15, 3), 232),
    "07_lincoln":    ("M07_LincM_se010_Load_L", t8(60.0, 3), 232),
    "08_thirdechelon": ("M08_ThirE_se020_Load_L", t8(60.05, 1), 232),
    "09_reservoir":  ("M09_AbanR_se010_Load_A", t8(60.55, 6), 232),
    "10_downtown":   ("M10_StGar_se010_Load_F", t8(76.4, 2), 232),
    "11_whitehouse": ("M11_White_se010_Load_W", 20.6, 0),
    "c01_banya":     ("C01_BANYA_SE510_Load_I", t8(73.7, 4), 232),
    "c02_embassy":   ("C02_EMBAS_SE510_Load_E", t8(60.05, 1), 232),
    "c03_yastreb":   ("C03_REDST_SE510_Load_R", t8(60.5, 7), 232),
    "c04_mozdok":    ("C04_MPROV_SE510_Load_M", t8(66.83, 3), 232),
    "c05_antonov":   ("C05_Antonov_se208_T", t8(28.07, 6), 232),
}


def grab(video, t):
    fn = os.path.join(TMP, f"{video}_{t:.2f}.png")
    if not os.path.exists(fn):
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-ss", f"{t:.2f}", "-i", os.path.join(VID, video + ".bik"),
                        "-frames:v", "1", fn], check=True)
    return Image.open(fn).convert("RGB")


for key, (video, t, x) in MAPS.items():
    im = grab(video, t).crop((x, 0, x + 576, 576)).resize((512, 512), Image.LANCZOS)
    im.save(os.path.join(OUT, f"map_{key}.png"), optimize=True)

# Main menu: the title card, letterboxed onto black so the whole logo fits the square.
logo = grab("M01_Market_se010_Load_I", 23.8).crop((40, 0, 1000, 576))
sq = Image.new("RGB", (960, 960), "black")
sq.paste(logo, (0, (960 - 576) // 2))
sq.resize((512, 512), Image.LANCZOS).save(os.path.join(OUT, "menu.png"), optimize=True)

# Character headshots (cropped earlier from the supplied artwork).
for c in ("archer", "kestrel"):
    shutil.copy(os.path.join(os.path.dirname(OUT), "out", f"{c}.png"), os.path.join(OUT, f"char_{c}.png"))

# Stand-in difficulty badges: dark disc, N lit night-vision lenses (1 = Rookie, 2 = Normal, 3 = Realistic).
S = 256
for level, name in ((1, "rookie"), (2, "normal"), (3, "realistic")):
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.ellipse((6, 6, S - 6, S - 6), fill=(18, 22, 20, 255), outline=(70, 90, 75, 255), width=6)
    glow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    g = ImageDraw.Draw(glow)
    r = 30
    xs = {1: [S // 2], 2: [S // 2 - 42, S // 2 + 42], 3: [S // 2 - 70, S // 2, S // 2 + 70]}[level]
    for cx in xs:
        g.ellipse((cx - r - 14, S // 2 - r - 14, cx + r + 14, S // 2 + r + 14), fill=(60, 255, 90, 150))
    glow = glow.filter(ImageFilter.GaussianBlur(14))
    img = Image.alpha_composite(img, glow)
    d = ImageDraw.Draw(img)
    for cx in xs:
        d.ellipse((cx - r, S // 2 - r, cx + r, S // 2 + r), fill=(150, 255, 150, 255), outline=(20, 120, 40, 255), width=5)
        d.ellipse((cx - r // 2, S // 2 - r // 2 - 6, cx, S // 2 - 6), fill=(235, 255, 235, 255))
    img.save(os.path.join(OUT, f"diff_{name}.png"), optimize=True)

shutil.rmtree(TMP)
print("\n".join(sorted(os.listdir(OUT))))
