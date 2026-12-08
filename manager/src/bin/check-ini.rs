//! `check-ini <file.ini | folder>...`: exits with 1 if a mod INI is missing the `;@` lines the mod
//! manager needs (format described at the top of `src/schema.rs`). The root build.bat runs it on
//! every mod, so a mod can't be built without them.
//!
//! `check-ini --texts <file.ini>...`: prints, per file, the English its `<stem>.lang` must translate.
//!
//! `check-ini --manifest <mods.json> <folder> [repos.txt]`: writes a release's mod list (stem, title,
//! tip and their translations, server flag, BLAKE3 of the .asi and, from repos.txt, its source repo) for every annotated
//! `<stem>.ini` with a `<stem>.asi` beside it. The manager's download picker reads it.
#![allow(dead_code)]

#[path = "../i18n.rs"]
mod i18n;
#[path = "../coop_registry.rs"]
mod coop_registry;
#[path = "../ini.rs"]
mod ini;
#[path = "../mods.rs"]
mod mods;
#[path = "../schema.rs"]
mod schema;
#[path = "../text.rs"]
mod text;

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--manifest") {
        let (Some(out), Some(dir)) = (args.get(1), args.get(2)) else {
            eprintln!("usage: check-ini --manifest <mods.json> <folder> [repos.txt]");
            std::process::exit(2);
        };
        let repos = match args.get(3).map(|p| repo_map(std::path::Path::new(p))) {
            None => Default::default(),
            Some(Ok(m)) => m,
            Some(Err(e)) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        };
        std::process::exit(manifest(std::path::Path::new(out), std::path::Path::new(dir), &repos));
    }
    if args.first().map(String::as_str) == Some("--texts") {
        // The English its <stem>.lang must translate, as a JSON list.
        for f in &args[1..] {
            match ini::IniFile::load(std::path::Path::new(f)) {
                Ok(ini) => println!("{}", serde_json::to_string(&schema::texts(&ini)).unwrap()),
                Err(e) => {
                    eprintln!("{f}: {e}");
                    std::process::exit(1);
                }
            }
        }
        return;
    }
    if args.is_empty() {
        eprintln!("usage: check-ini <file.ini | folder>...");
        std::process::exit(2);
    }
    let mut files = Vec::new();
    for a in &args {
        let p = PathBuf::from(a);
        if p.is_dir() {
            files.extend(schema::mod_inis(&p));
        } else {
            files.push(p);
        }
    }
    let mut bad = 0;
    for f in &files {
        match ini::IniFile::load(f) {
            Err(e) => {
                println!("{}: can't read it: {e}", f.display());
                bad += 1;
            }
            Ok(ini) => {
                let mut problems = schema::check(&ini);
                problems.extend(schema::check_shipped(&ini));
                problems.extend(schema::check_lang(&ini));
                if problems.is_empty() {
                    println!("{}: ok", f.display());
                } else {
                    bad += 1;
                    for p in problems {
                        println!("{}: {p}", f.display());
                    }
                }
            }
        }
    }
    if bad > 0 {
        println!("{bad} INI(s) not ready for the mod manager. The ;@ format is described at the top of ConvictionModManager\\src\\schema.rs.");
        std::process::exit(1);
    }
}

/// Stem -> repo from repos.txt (`<Folder> <owner/repo>` per line, # comments). The stem is
/// `name=` in `mods\<Folder>\mod.cfg` beside repos.txt, else `Conviction<Folder>`.
fn repo_map(list: &std::path::Path) -> Result<std::collections::HashMap<String, String>, String> {
    let text = std::fs::read_to_string(list).map_err(|e| format!("{}: {e}", list.display()))?;
    let root = list.parent().unwrap_or(std::path::Path::new("."));
    let mut map = std::collections::HashMap::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let mut it = line.split_whitespace();
        let (Some(folder), Some(repo), None) = (it.next(), it.next(), it.next()) else {
            return Err(format!("{}: bad line: {line}", list.display()));
        };
        let cfg = std::fs::read_to_string(root.join("mods").join(folder).join("mod.cfg")).unwrap_or_default();
        let stem = cfg
            .lines()
            .find_map(|l| l.trim().strip_prefix("name=").map(|v| v.trim().to_string()))
            .unwrap_or_else(|| format!("Conviction{folder}"));
        map.insert(stem, repo.to_string());
    }
    Ok(map)
}

/// {"fr": ["title", "tip"], ...} from the mod's .lang (empty when it has none).
fn translations(ini: &std::path::Path, en: &[&str]) -> serde_json::Value {
    let text = std::fs::read_to_string(i18n::lang_path(ini)).unwrap_or_default();
    let groups = i18n::parse(&text, &mut Vec::new());
    let mut out = serde_json::Map::new();
    for l in 1..i18n::COUNT {
        let t: Option<Vec<&str>> = en
            .iter()
            .map(|e| groups.iter().find(|g| g.en == *e).and_then(|g| g.tr.iter().find(|(x, _)| *x == l)).map(|(_, t)| t.as_str()))
            .collect();
        if let Some(t) = t {
            out.insert(i18n::CODES[l].to_string(), serde_json::json!(t));
        }
    }
    serde_json::Value::Object(out)
}

fn manifest(out: &std::path::Path, dir: &std::path::Path, repos: &std::collections::HashMap<String, String>) -> i32 {
    let mut list = Vec::new();
    for ini_path in schema::mod_inis(dir) {
        let Some(stem) = ini_path.file_stem().and_then(|s| s.to_str()).map(str::to_string) else { continue };
        let Ok(asi) = std::fs::read(dir.join(format!("{stem}.asi"))) else { continue };
        let Ok(ini) = ini::IniFile::load(&ini_path) else {
            eprintln!("{}: can't read it", ini_path.display());
            return 1;
        };
        let (title, tip) = (schema::mod_title(&stem, Some(&ini)), schema::mod_tip(&stem, Some(&ini)));
        list.push(serde_json::json!({
            "stem": stem,
            "title": title,
            "tip": tip,
            "tr": translations(&ini_path, &[&title, tip]),
            "server": schema::mod_server(&ini),
            "experimental": schema::mod_experimental(&ini),
            "hash": blake3::hash(&asi).to_hex().to_string(),
            "repo": repos.get(&stem).cloned().unwrap_or_default(),
        }));
    }
    list.sort_by(|a, b| a["stem"].as_str().cmp(&b["stem"].as_str()));
    match std::fs::write(out, serde_json::to_vec_pretty(&list).unwrap()) {
        Ok(()) => {
            println!("{}: {} mods", out.display(), list.len());
            0
        }
        Err(e) => {
            eprintln!("{}: {e}", out.display());
            1
        }
    }
}
