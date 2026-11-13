//! `check-ini <file.ini | folder>...`: exits with 1 if a mod INI is missing the `;@` lines the mod
//! manager needs (format described at the top of `src/schema.rs`). The root build.bat runs it on
//! every mod, so a mod can't be built without them.
//!
//! `check-ini --manifest <mods.json> <folder>`: writes a release's mod list (stem, title, tip,
//! server flag and BLAKE3 of the .asi) for every annotated `<stem>.ini` with a `<stem>.asi` beside
//! it. The manager's download picker reads it.
#![allow(dead_code)]

#[path = "../ini.rs"]
mod ini;
#[path = "../mods.rs"]
mod mods;
#[path = "../schema.rs"]
mod schema;

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--manifest") {
        let (Some(out), Some(dir)) = (args.get(1), args.get(2)) else {
            eprintln!("usage: check-ini --manifest <mods.json> <folder>");
            std::process::exit(2);
        };
        std::process::exit(manifest(std::path::Path::new(out), std::path::Path::new(dir)));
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
                let problems = schema::check(&ini);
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

fn manifest(out: &std::path::Path, dir: &std::path::Path) -> i32 {
    let mut list = Vec::new();
    for ini_path in schema::mod_inis(dir) {
        let Some(stem) = ini_path.file_stem().and_then(|s| s.to_str()).map(str::to_string) else { continue };
        let Ok(asi) = std::fs::read(dir.join(format!("{stem}.asi"))) else { continue };
        let Ok(ini) = ini::IniFile::load(&ini_path) else {
            eprintln!("{}: can't read it", ini_path.display());
            return 1;
        };
        list.push(serde_json::json!({
            "stem": stem,
            "title": schema::mod_title(&stem, Some(&ini)),
            "tip": schema::mod_tip(&stem, Some(&ini)),
            "server": schema::mod_server(&ini),
            "hash": blake3::hash(&asi).to_hex().to_string(),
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
