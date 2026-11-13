"""Grab N evenly spaced square frames from each loading video and build labeled contact sheets."""
import subprocess, os, sys
from PIL import Image, ImageDraw

VID = r"C:\Games\Splinter Cell Conviction\data\Videos"
OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join("assets", "frames")
VIDEOS = """M01_Market_se010_Load_I M02_Musem_se010_Load_M M03_AirFi_se010_Load_A M04_FBCos_se010_Load_L
M05_WasMo_se010_Load_W M06_WindB_se010_Load_W M07_LincM_se010_Load_L M08_ThirE_se020_Load_L
M09_AbanR_se010_Load_A M10_StGar_se010_Load_F M11_White_se010_Load_W C01_BANYA_SE510_Load_I
C02_EMBAS_SE510_Load_E C03_REDST_SE510_Load_R C04_MPROV_SE510_Load_M C05_Antonov_se208_T""".split()
N, TH = 8, 150
os.makedirs(OUT, exist_ok=True)


def dur(path):
    r = subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", path],
                       capture_output=True, text=True)
    return float(r.stdout.strip())


rows = []
for v in VIDEOS:
    p = os.path.join(VID, v + ".bik")
    d = dur(p)
    thumbs = []
    for i in range(N):
        t = d * (i + 0.5) / N
        fn = os.path.join(OUT, f"{v}_{i}.png")
        if not os.path.exists(fn):
            # centre square crop, full res
            subprocess.run(["ffmpeg", "-v", "error", "-y", "-ss", f"{t:.2f}", "-i", p, "-frames:v", "1",
                            "-vf", "crop=576:576:(iw-576)/2:0", fn], check=True)
        thumbs.append(Image.open(fn).convert("RGB").resize((TH, TH)))
    rows.append((v, thumbs))

for s in range(0, len(rows), 8):
    chunk = rows[s:s + 8]
    sheet = Image.new("RGB", (N * TH, len(chunk) * (TH + 16)), "black")
    dr = ImageDraw.Draw(sheet)
    for r, (v, thumbs) in enumerate(chunk):
        y = r * (TH + 16)
        dr.text((4, y + 2), v + "   (frames 0..7)", fill="yellow")
        for i, im in enumerate(thumbs):
            sheet.paste(im, (i * TH, y + 16))
            dr.text((i * TH + 3, y + 18), str(i), fill="white")
    sheet.save(os.path.join(OUT, f"_sheet{s // 8}.png"))
print("ok")
