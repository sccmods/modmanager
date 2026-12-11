//! SCC Mod Manager: edit the Splinter Cell: Conviction ASI mods' INIs, switch mods on / off,
//! download and update mods and tools from GitHub, and launch, stop or restart the game. Styled
//! after the game's pause menu.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod app;
mod archive;
mod catalog;
mod coop_registry;
mod diagnostics;
mod fingerprint;
mod folder;
mod game;
mod gamefont;
mod github;
mod guard;
mod i18n;
mod ini;
mod install;
mod keys;
mod laa;
mod mods;
mod profiles;
mod net;
mod reg;
mod saves;
mod schema;
mod selfinstall;
mod text;
mod zerotier;

use std::path::PathBuf;

use ini::IniFile;
use schema::{Ctl, Rule, Vis};

const DEFAULT_SYSTEM_DIR: &str = r"C:\Games\Splinter Cell Conviction\src\system";

/// Game folder: first command-line argument, else `SCCModManager.ini` ([Game] SystemDir) next to the
/// exe (or the older `ConvictionModManager.ini`). None if neither names one.
fn configured_system_dir() -> Option<PathBuf> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--dump" {
            i += 2;
            continue;
        }
        if args[i].starts_with("--") {
            i += 1;
            continue;
        }
        return Some(PathBuf::from(&args[i]));
    }
    if let Ok(exe) = std::env::current_exe() {
        // One-time move from the old SCC Mod Menu name.
        let (old, new) = (exe.with_file_name("SCCModMenu.ini"), exe.with_file_name("SCCModManager.ini"));
        if old.exists() && !new.exists() {
            let _ = std::fs::rename(&old, &new);
        }
        for name in ["SCCModManager.ini", "ConvictionModManager.ini"] {
            if let Ok(f) = IniFile::load_utf8(&exe.with_file_name(name)) {
                if let Some(dir) = f.get("Game", "SystemDir").filter(|d| !d.is_empty()) {
                    return Some(PathBuf::from(dir));
                }
            }
        }
    }
    None
}

/// The game's system folder (the configured folder may also be the game root). Nothing
/// configured: the default path, else a Ubisoft Connect or Steam install. false: the game isn't
/// there, so the window asks where it is.
fn find_system_dir() -> (PathBuf, bool) {
    let dir = configured_system_dir();
    let found = match &dir {
        Some(d) => game::find_system(d),
        None => game::find_system(std::path::Path::new(DEFAULT_SYSTEM_DIR)).or_else(game::detect),
    };
    match found {
        Some(d) => (d, true),
        None => (dir.unwrap_or_else(|| PathBuf::from(DEFAULT_SYSTEM_DIR)), false),
    }
}

/// `--dump <file>`: writes what the settings screens show (mods, sections, names, values) as text.
fn dump(system_dir: &std::path::Path, out: &std::path::Path) {
    use std::fmt::Write;
    let desc = std::env::args().any(|a| a == "--desc");
    let mut s = String::new();
    for m in mods::scan(&system_dir.join("scripts")) {
        let _ = writeln!(s, "\n== {}   [{}]{}", m.title, if m.on() { "ENABLED" } else { "DISABLED" }, if m.server { "  [SERVER]" } else { "" });
        let Some(ini) = m.ini.as_ref().and_then(|p| IniFile::load(p).ok()) else { continue };
        let rows = schema::rows(&m.name, &ini);
        let (basic, advanced): (Vec<_>, Vec<_>) = rows.iter().copied().partition(|(_, r)| r.vis != Vis::Advanced);
        let groups: Vec<(&str, &Vec<(usize, Rule)>)> = if basic.is_empty() {
            vec![("", &advanced)]
        } else {
            vec![("", &basic), ("  [ADVANCED +]", &advanced)]
        };
        for (title, rows) in groups {
            if rows.is_empty() {
                continue;
            }
            if !title.is_empty() {
                let _ = writeln!(s, "{title}");
            }
            let mut sections: Vec<&str> = Vec::new();
            for (i, _) in rows.iter() {
                if !sections.contains(&ini.entries[*i].section.as_str()) {
                    sections.push(&ini.entries[*i].section);
                }
            }
            for sec in &sections {
                if sections.len() > 1 {
                    let _ = writeln!(s, "  -- {}", schema::section_title(&m.name, &ini, sec));
                }
                for (i, r) in rows.iter().filter(|(i, _)| ini.entries[*i].section == *sec) {
                    let e = &ini.entries[*i];
                    let v = match r.ctl {
                        Ctl::Switch => if e.value.trim() == "1" { "[ON]".to_string() } else { "[OFF]".to_string() },
                        Ctl::Key => {
                            let v = e.value.trim();
                            if v.is_empty() || v == "0" || v.eq_ignore_ascii_case("none") {
                                "<key: UNBOUND>".to_string()
                            } else {
                                format!("<key: {}>", keys::label(v))
                            }
                        }
                        Ctl::Choice(opts) => {
                            let all: Vec<_> = opts.iter().map(|(_, l)| *l).collect();
                            format!("<{}>  of {}", schema::shown_value(r, &e.value).0, all.join(" / "))
                        }
                        _ => {
                            let (t, word) = schema::shown_value(r, &e.value);
                            if r.unit.is_empty() || word { t } else { format!("{t} {}", r.unit) }
                        }
                    };
                    let _ = writeln!(s, "  {}: {v}", schema::label(r, e));
                    if desc && !e.desc.is_empty() {
                        let d: String = e.desc.replace('\n', " ").chars().take(260).collect();
                        let _ = writeln!(s, "      [{}] {d}", e.key);
                    }
                    // What the tooltip shows.
                    if desc && !r.tip.is_empty() {
                        let _ = writeln!(s, "      tip: {}", r.tip.replace('\n', " "));
                    }
                }
            }
        }
    }
    let _ = std::fs::write(out, s);
}

fn main() {
    // The elevated co-op setup step (see `zerotier`).
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.first().is_some_and(|a| a == zerotier::SETUP_ARG) {
        std::process::exit(zerotier::setup_main(&raw[1..]));
    }
    // SCCModManager-Setup.exe, --install, --uninstall.
    if let Some(code) = selfinstall::main(&raw) {
        std::process::exit(code);
    }
    let (system_dir, found) = find_system_dir();
    let (old, new) = (system_dir.join(".sccmodmenu"), system_dir.join(install::STATE_DIR));
    if old.is_dir() && !new.exists() {
        let _ = std::fs::rename(&old, &new);
    }
    let args: Vec<String> = std::env::args().collect();
    if let Some(p) = args.iter().position(|a| a == "--dump") {
        if let Some(out) = args.get(p + 1) {
            dump(&system_dir, std::path::Path::new(out));
        }
        return;
    }
    install::clean_after_update();
    selfinstall::refresh();
    app::run(system_dir, found);
}
