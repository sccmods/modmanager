r"""Writes one override template per INI packed in Conviction.umd (applied by ConvictionINI.asi), plus names.txt.

usage: python gen_templates.py <unpacked UMD folder> <ConvictionINI project folder>
The unpacked folder must come from the retail UMD: bak\Conviction.umd (md5 1878DB71F2C73B95E633BD9179651CDF), not the modded one.
Each template is the retail INI, with ';' in front of every line, under the plugin's own
[ConvictionINI] section, so a fresh install changes nothing until a line is uncommented.
"""
import os
import sys

# Names as ConfigFiles.ini [Preload] spells them; the rest are not preloaded.
EXTRA = {"aianimconfig.ini": "AIAnimConfig.ini", "configfiles.ini": "ConfigFiles.ini",
         "npc_sychev.ini": "NPC_Sychev.ini", "pec.ini": "PEC.ini"}

HEADER = """\
; ConvictionINI_{stem}.ini - overrides for {name} (packed in UMDS\\Conviction.umd)
;
; ConvictionINI.asi applies this file as the game reads {name} (INIs are read once, at start-up).
; It is used from scripts\\ or scripts\\UMDMods\\ (scripts\\ wins when both have one).
; Below is the retail (vanilla) {name}, every line commented out with ';', so nothing changes
; until you remove the ';' in front of a key. Inside a [Section]:
;   Key=Value     set the key. Several lines with the same key replace every value of the key
;                 (keys that are lists, like m_astDiversionList, need all the lines you want kept)
;   +Key=Value    add one more value to the key
;   -Key          remove the key            -Key=Value   remove that one value
;   -*            empty the section before the lines after it
; Values work like in the game: quotes are removed, and " // comment" at the end is ignored.
; Keys and sections not in the original are added. Enabled=0 below skips this file;
; Log=1 writes what it changes to ConvictionINI.log in the scripts\\.log folder.
; {preload}

[ConvictionINI]
Enabled=1
Log=0

; ================ retail {name} (from bak\\Conviction.umd) ================
"""


def main():
    src, proj = sys.argv[1], sys.argv[2]
    pre = {}
    for line in open(os.path.join(src, "configfiles.ini"), encoding="latin-1"):
        if line.startswith("File="):
            n = line.split("=", 1)[1].strip()
            pre[n.lower()] = n
    out_dir = os.path.join(proj, "templates")
    os.makedirs(out_dir, exist_ok=True)
    names = []
    for f in sorted(os.listdir(src)):
        if not f.lower().endswith(".ini"):
            continue
        name = pre.get(f.lower()) or EXTRA.get(f.lower()) or f
        stem = name[:-4]
        preload = ("It is in ConfigFiles.ini [Preload], so it is read at start-up."
                   if f.lower() in pre else
                   "It is not in ConfigFiles.ini [Preload]; overrides apply whenever the game first reads it.")
        text = open(os.path.join(src, f), "rb").read().decode("latin-1")
        lines = text.replace("\r\n", "\n").replace("\r", "\n").split("\n")
        body = []
        for ln in lines:
            s = ln.strip()
            if not s:
                body.append("")
            elif s.startswith("[") and s.endswith("]"):
                body.append(s)  # section headers stay live; they do nothing without keys
            else:
                body.append(";" + ln.rstrip())
        while body and not body[-1]:
            body.pop()
        content = HEADER.format(stem=stem, name=name, preload=preload) + "\n".join(body) + "\n"
        with open(os.path.join(out_dir, f"ConvictionINI_{stem}.ini"), "w", encoding="latin-1", newline="\r\n") as o:
            o.write(content)
        names.append(name)
    with open(os.path.join(proj, "names.txt"), "w", newline="\r\n") as o:
        o.write("\n".join(names) + "\n")
    print(f"{len(names)} templates written to {out_dir}")


if __name__ == "__main__":
    main()
