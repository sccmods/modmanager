"""Audit shipped mod INIs. Run from any directory; no game or user files are read."""
import argparse
import json
from pathlib import Path
import re
import shlex

ROOT = Path(__file__).resolve().parents[1]


def audit(path):
    section = ""
    sections, keys, entries, problems = set(), set(), [], []
    meta, section_meta, next_section = [], {}, []
    server = False
    for number, raw in enumerate(path.read_text(encoding="utf-8-sig").splitlines(), 1):
        line = raw.strip()
        if line.startswith(";@"):
            words = shlex.split(line[2:])
            if words and words[0] == "mod":
                server = "server" in words
            elif words and words[0] == "section":
                next_section = words[1:]
            elif words and words[0] == "preset":
                pass  # Full preset/schema checks are performed by check-ini.
            else:
                meta.extend(words)
            continue
        if not line or line.startswith((";", "#", "//")):
            continue
        if line.startswith("[") and line.endswith("]"):
            section = line[1:-1].strip().lower()
            if section in sections:
                problems.append(f"{number}: repeated section [{section}]")
            sections.add(section)
            section_meta[section] = next_section
            next_section, meta = [], []
        elif "=" in line:
            key, value = (part.strip() for part in line.split("=", 1))
            identity = (section, key.lower())
            if identity in keys:
                problems.append(f"{number}: repeated key [{section}] {key}")
            keys.add(identity)
            flags = meta + section_meta.get(section, [])
            shared = server and not any(flag in flags for flag in ("key", "local", "solo"))
            if shared and key.lower() in ("log", "livereload", "reloadms"):
                problems.append(f"{number}: local logging/reload control included in shared settings: {key}")
            entries.append({"section": section, "key": key, "value": value, "shared": shared})
            meta = []
    effective_server = server and any(entry["shared"] for entry in entries)
    if server and not effective_server:
        problems.append("redundant server flag: no shared settings")
    return {"mod": path.stem, "server": effective_server, "entries": entries, "problems": problems}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--json", type=Path, help="write a complete report")
    parser.add_argument("--update-registry", action="store_true", help="regenerate the shared co-op classification")
    args = parser.parse_args()
    reports = sorted((audit(path) for path in (ROOT / "mods").glob("*/*.ini")), key=lambda item: item["mod"].lower())
    registry = "// Known SCC mod classification. Generated from shipped INI metadata; audit keeps it checked.\n"
    registry += "".join(f'SCC_COOP_MOD("{item["mod"]}", {str(item["server"]).lower()})\n' for item in reports)
    target = ROOT / "common" / "coop-mods.inc"
    if args.update_registry:
        target.write_text(registry, encoding="utf-8")
    known = re.findall(r'SCC_COOP_MOD\("([^"]+)", (true|false)\)', target.read_text(encoding="utf-8"))
    classifications = dict(known)
    # The registry can also know standalone mods not included in this checkout.
    registry_matches = len(known) == len(classifications) and all(
        classifications.get(item["mod"]) == str(item["server"]).lower() for item in reports)
    failures = [(item["mod"], issue) for item in reports for issue in item["problems"]]
    if args.json:
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps({"ini_files": len(reports), "problems": failures,
                                         "registry_matches": registry_matches, "mods": reports}, indent=2) + "\n", encoding="utf-8")
    for name, issue in failures:
        print(f"{name}: {issue}")
    if not registry_matches:
        print("Co-op registry differs from the catalog. Review metadata, then run --update-registry.")
    print(f"Audited {len(reports)} mod INIs: {sum(len(item['entries']) for item in reports)} settings, "
          f"{len(failures)} problems; registry {'matches' if registry_matches else 'differs'}.")
    return int(bool(failures) or not registry_matches)


if __name__ == "__main__":
    raise SystemExit(main())
