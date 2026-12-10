//! What the download picker offers: this repo's mods and the manager itself (from the newest
//! release's `mods.json`), the mods of the sources' `scc-*` repos (each from its own newest
//! release's `mods.json`), plus the third-party packages listed in `catalog.json`. Nothing outside
//! these repos is ever offered.

use serde::Deserialize;

/// Built into the exe; the repo's current copy replaces it once fetched.
pub const BUILTIN: &str = include_str!("../../catalog.json");

#[derive(Clone, Debug, Deserialize)]
pub struct FileRule {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct IniSet {
    pub file: String,
    pub section: String,
    pub key: String,
    pub value: String,
    /// Only on this game build ("retail", "ubi2015", "steam"); empty = any.
    #[serde(default)]
    pub build: String,
}

impl IniSet {
    /// Set on this game exe (None: unreadable)? A build-only entry needs that build.
    pub fn applies(&self, exe: Option<crate::game::ExeId>) -> bool {
        use crate::game::Build;
        let want = match self.build.as_str() {
            "" => return true,
            "retail" => Build::Retail,
            "ubi2015" => Build::Ubi2015,
            "steam" => Build::Steam,
            _ => return false,
        };
        exe.is_some_and(|id| id.build() == want)
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Detect {
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub marker: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Package {
    pub id: String,
    pub title: String,
    pub tip: String,
    pub repo: String,
    #[serde(default)]
    pub tag: Option<String>,
    pub asset: String,
    #[serde(default)]
    pub skip_asset: Option<String>,
    pub files: Vec<FileRule>,
    #[serde(default)]
    pub set: Vec<IniSet>,
    #[serde(default)]
    pub detect: Detect,
    #[serde(default)]
    pub keep: Vec<String>,
    #[serde(default)]
    pub tr: Tr,
}

/// Title and tip per language code (`"fr": ["TITRE", "Astuce."]`).
pub type Tr = std::collections::BTreeMap<String, [String; 2]>;

/// `title` and `tip` in the chosen language.
fn pick<'a>(title: &'a str, tip: &'a str, tr: &'a Tr) -> (String, &'static str) {
    let l = crate::i18n::current();
    match tr.get(crate::i18n::CODES[l]) {
        Some([t, p]) if l != crate::i18n::EN && !t.is_empty() => {
            let v = |s: &str| if crate::i18n::is_rtl(l) { crate::i18n::bidi::visual(s) } else { s.to_string() };
            (v(t), leak(&v(if p.is_empty() { tip } else { p })))
        }
        _ => (title.to_string(), leak(tip)),
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct MenuSpec {
    pub asset: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ModsSpec {
    pub manifest: String,
    pub asset: String,
    pub files: Vec<FileRule>,
    #[serde(default)]
    pub keep: Vec<String>,
    /// Per mod stem: files an install of that mod replaces (e.g. the 86 old ConvictionINI_*.asi).
    #[serde(default)]
    pub obsolete: std::collections::BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Catalog {
    pub repo: String,
    pub menu: MenuSpec,
    pub mods: ModsSpec,
    pub packages: Vec<Package>,
    /// GitHub users and organizations whose `scc-*` repos are offered as mods, before the ones the
    /// player adds under SOURCES.
    #[serde(default)]
    pub sources: Vec<String>,
}

/// One entry of a release's `mods.json` (written by `check-ini --manifest`).
#[derive(Clone, Debug, Deserialize)]
pub struct ModInfo {
    pub stem: String,
    pub title: String,
    #[serde(default)]
    pub tip: String,
    #[serde(default)]
    pub server: bool,
    /// BLAKE3 of the released .asi, to tell whether the installed copy is the same build.
    #[serde(default)]
    pub hash: String,
    /// Unfinished (`;@mod ... experimental`): shown with the yellow EXPERIMENTAL tag.
    #[serde(default)]
    pub experimental: bool,
    /// Its source repo (`owner/name`).
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub tr: Tr,
}

/// A mod of a source's `scc-*` repo: one entry of the `mods.json` in that repo's release.
#[derive(Clone, Debug)]
pub struct Found {
    pub repo: String,
    pub info: ModInfo,
}

/// Picker id of a source repo's mod (the bundled ones are `mod:<stem>`).
pub fn found_id(repo: &str, stem: &str) -> String {
    format!("ext:{}:{}", repo.to_ascii_lowercase(), stem)
}

/// A mod stem a source repo may use: becomes `scripts\<stem>.asi`, so plain file-name characters
/// only, and no Windows device name.
pub fn valid_stem(s: &str) -> bool {
    let base = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&base.as_str())
        || (base.len() == 4 && (base.starts_with("COM") || base.starts_with("LPT")) && base.as_bytes()[3].is_ascii_digit());
    !s.is_empty()
        && s.len() <= 64
        && !s.starts_with(['.', '-'])
        && !s.ends_with('.')
        && !device
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// `owner/name` with an `scc-` prefix dropped, lower case: a renamed mod repo still matches.
pub fn repo_key(repo: &str) -> String {
    let r = repo.trim().to_ascii_lowercase();
    match r.split_once('/') {
        Some((owner, name)) => format!("{owner}/{}", name.strip_prefix("scc-").unwrap_or(name)),
        None => r,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// The manager itself (self-update).
    Menu,
    /// An ASI mod: one of this repo's, or of a source's `scc-*` repo.
    Mod { stem: String, hash: String, server: bool, experimental: bool },
    /// Third-party package from `catalog.json`.
    Package,
}

/// A row of the picker, whatever its source.
#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub tip: &'static str,
    /// Where its releases are read from.
    pub repo: String,
    pub tag: Option<String>,
    pub asset: String,
    pub skip_asset: Option<String>,
    pub files: Vec<FileRule>,
    pub set: Vec<IniSet>,
    pub detect: Detect,
    /// Globs of files left alone once they exist, and on removal.
    pub keep: Vec<String>,
    /// Globs of files this install retires.
    pub obsolete: Vec<String>,
}

/// Tips are shown through `&'static str` like the mods' own; the catalog is loaded once or twice
/// per run, so leaking these few strings is fine.
fn leak(s: &str) -> &'static str {
    Box::leak(s.to_string().into_boxed_str())
}

impl Catalog {
    pub fn parse(bytes: &[u8]) -> Result<Catalog, String> {
        serde_json::from_slice(bytes).map_err(|e| crate::i18n::trf("BAD CATALOG: {0}", &[&e]))
    }

    pub fn builtin() -> Catalog {
        Self::parse(BUILTIN.as_bytes()).expect("built-in catalog.json")
    }

    /// The manager, then the mods (this repo's from its newest release, then the sources'; empty
    /// until fetched) by title, then the third-party packages.
    pub fn items(&self, mods: &[ModInfo], found: &[Found]) -> Vec<Item> {
        let mut out = vec![Item {
            id: "menu".into(),
            kind: Kind::Menu,
            title: crate::i18n::tr("MOD MANAGER").into(),
            tip: crate::i18n::tr("This program. Updating it restarts it."),
            repo: self.repo.clone(),
            tag: None,
            asset: self.menu.asset.clone(),
            skip_asset: None,
            files: Vec::new(),
            set: Vec::new(),
            detect: Detect::default(),
            keep: Vec::new(),
            obsolete: Vec::new(),
        }];
        for m in mods {
            out.push(self.mod_item(format!("mod:{}", m.stem), &self.repo, m, false));
        }
        for f in found {
            out.push(self.mod_item(found_id(&f.repo, &f.info.stem), &f.repo, &f.info, true));
        }
        out[1..].sort_by(|a, b| a.title.cmp(&b.title));
        for p in &self.packages {
            let (title, tip) = pick(&p.title, &p.tip, &p.tr);
            out.push(Item {
                id: p.id.clone(),
                kind: Kind::Package,
                title,
                tip,
                repo: p.repo.clone(),
                tag: p.tag.clone(),
                asset: p.asset.clone(),
                skip_asset: p.skip_asset.clone(),
                files: p.files.clone(),
                set: p.set.clone(),
                detect: p.detect.clone(),
                keep: p.keep.clone(),
                obsolete: Vec::new(),
            });
        }
        out
    }

    /// The row of an ASI mod released by `repo` (`source`: a source's repo, named in its tip).
    fn mod_item(&self, id: String, repo: &str, m: &ModInfo, source: bool) -> Item {
        let (title, tip) = pick(&m.title, &m.tip, &m.tr);
        let tip = if source { leak(&format!("{tip}\ngithub.com/{repo}")) } else { tip };
        Item {
            id,
            kind: Kind::Mod { stem: m.stem.clone(), hash: m.hash.clone(), server: m.server, experimental: m.experimental },
            title,
            tip,
            repo: repo.to_string(),
            tag: None,
            asset: self.mods.asset.replace("{stem}", &m.stem),
            skip_asset: None,
            files: self.mods.files.clone(),
            set: Vec::new(),
            detect: Detect { files: vec![format!("scripts/{}.asi", m.stem), format!("scripts/{}.asi.disabled", m.stem)], marker: None },
            keep: self.mods.keep.clone(),
            obsolete: if source { Vec::new() } else { self.mods.obsolete.get(&m.stem).cloned().unwrap_or_default() },
        }
    }
}

impl Item {
    /// The asset of `release` this item installs from, if the release has one.
    pub fn pick_asset<'a>(&self, release: &'a crate::github::Release) -> Option<&'a crate::github::Asset> {
        use crate::github::glob;
        release
            .assets
            .iter()
            .find(|a| glob(&self.asset, &a.name) && !self.skip_asset.as_deref().is_some_and(|s| glob(s, &a.name)))
    }
}

/// `v1.2.10` > `v1.2.9`, and a release > its pre-releases (`1.1.0` > `1.1.0-rc.2` > `1.1.0-rc.1`).
pub fn newer(a: &str, b: &str) -> bool {
    cmp_version(a, b) == std::cmp::Ordering::Greater
}

/// Semantic version order of two tags (`v` prefix and `+build` ignored; missing parts are 0).
pub fn cmp_version(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering::{Equal, Greater, Less};
    let split = |s: &str| -> (Vec<u64>, Option<String>) {
        let s = s.trim().trim_start_matches(['v', 'V']);
        let s = s.split('+').next().unwrap_or("");
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p.to_string())),
            None => (s, None),
        };
        (core.split('.').map(|p| p.parse().unwrap_or(0)).collect(), pre)
    };
    let ((mut na, pa), (mut nb, pb)) = (split(a), split(b));
    let len = na.len().max(nb.len());
    na.resize(len, 0);
    nb.resize(len, 0);
    na.cmp(&nb).then_with(|| match (pa, pb) {
        (None, None) => Equal,
        (None, Some(_)) => Greater,
        (Some(_), None) => Less,
        (Some(x), Some(y)) => {
            let (xs, ys): (Vec<&str>, Vec<&str>) = (x.split('.').collect(), y.split('.').collect());
            for (p, q) in xs.iter().zip(&ys) {
                let o = match (p.parse::<u64>(), q.parse::<u64>()) {
                    (Ok(m), Ok(n)) => m.cmp(&n),
                    (Ok(_), Err(_)) => Less,
                    (Err(_), Ok(_)) => Greater,
                    _ => p.cmp(q),
                };
                if o != Equal {
                    return o;
                }
            }
            xs.len().cmp(&ys.len())
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_have_every_language() {
        for p in Catalog::builtin().packages {
            for code in &crate::i18n::CODES[1..] {
                assert!(p.tr.get(*code).is_some_and(|[t, tip]| !t.is_empty() && !tip.is_empty()), "catalog.json {}: no {code}", p.id);
            }
        }
    }

    #[test]
    fn builtin_parses() {
        let c = Catalog::builtin();
        let info = |stem: &str| ModInfo { stem: stem.into(), title: stem.to_uppercase(), tip: String::new(), server: true, hash: String::new(), experimental: false, repo: String::new(), tr: Default::default() };
        let found = [Found { repo: "someone/scc-hello".into(), info: ModInfo { experimental: true, ..info("SCCHello") } }];
        let items = c.items(&[ModInfo { title: "SIGHTS".into(), ..info("ConvictionSights") }], &found);
        assert_eq!(items[0].kind, Kind::Menu);
        let sights = items.iter().find(|i| i.id == "mod:ConvictionSights").unwrap();
        assert_eq!(sights.asset, "ConvictionSights.zip");
        assert_eq!(sights.repo, c.repo);
        let hello = items.iter().find(|i| i.id == "ext:someone/scc-hello:SCCHello").unwrap();
        assert_eq!((hello.repo.as_str(), hello.asset.as_str()), ("someone/scc-hello", "SCCHello.zip"));
        assert!(matches!(hello.kind, Kind::Mod { experimental: true, .. }) && hello.tip.ends_with("github.com/someone/scc-hello"));
        assert_eq!(hello.files[0].to, "scripts/");
        assert!(hello.obsolete.is_empty());
        assert!(c.sources.iter().any(|s| s == "sccmods"));
        assert!(items.iter().any(|i| i.id == "dxvk"));
    }

    #[test]
    fn set_builds_are_known() {
        use crate::game::{RETAIL, UBI2015};
        for p in Catalog::builtin().packages {
            for s in &p.set {
                assert!(["", "retail", "ubi2015", "steam"].contains(&s.build.as_str()), "catalog.json {}: build \"{}\"", p.id, s.build);
            }
        }
        let s = |b: &str| IniSet { file: String::new(), section: String::new(), key: String::new(), value: String::new(), build: b.into() };
        assert!(s("").applies(None) && s("").applies(Some(RETAIL)));
        assert!(s("ubi2015").applies(Some(UBI2015)) && !s("ubi2015").applies(Some(RETAIL)) && !s("ubi2015").applies(None));
        assert!(s("retail").applies(Some(RETAIL)) && !s("retail").applies(Some(UBI2015)));
        assert!(!s("steam").applies(Some(RETAIL)));
        assert!(s("steam").applies(Some(crate::game::STEAM)));
        assert!(!s("ubi2015").applies(Some(crate::game::STEAM)));
        assert!(!s("retail").applies(Some(crate::game::STEAM)));
    }

    #[test]
    fn versions() {
        assert!(newer("v1.2.10", "v1.2.9"));
        assert!(newer("1.1.0", "v1.0.9"));
        assert!(!newer("v1.0.0", "1.0.0"));
        assert!(!newer("1.0", "1.0.0") && !newer("1.0.0", "1.0"));
        // A release is newer than its pre-releases, which order among themselves.
        assert!(newer("v1.1.0", "v1.1.0-rc.1"));
        assert!(!newer("v1.1.0-rc.1", "v1.1.0"));
        assert!(newer("v1.1.0-rc.2", "v1.1.0-rc.1"));
        assert!(newer("v1.1.0-rc.10", "v1.1.0-rc.9"));
        assert!(newer("v1.1.0-rc.1", "v1.0.9"));
        assert!(newer("1.1.0-beta", "1.1.0-alpha.3"));
        assert!(newer("1.1.0-rc.1.1", "1.1.0-rc.1"));
        assert!(!newer("1.1.0+abc", "1.1.0"));
    }

    #[test]
    fn stems_and_repos() {
        for ok in ["SCCHello", "Conviction.Sync", "my-mod_2"] {
            assert!(valid_stem(ok), "{ok}");
        }
        for bad in ["", "..", "../x", "a/b", "a\\b", "con", "NUL.x", "com1", "LPT9", ".hidden", "-x", "x.", "spa ce", "C:x", &"x".repeat(65)] {
            assert!(!valid_stem(bad), "{bad}");
        }
        assert!(valid_stem("console") && valid_stem("COM"));
        assert_eq!(repo_key("sccmods/scc-attachments"), repo_key("SCCmods/attachments"));
        assert_ne!(repo_key("sccmods/scc-attachments"), repo_key("other/attachments"));
    }
}
