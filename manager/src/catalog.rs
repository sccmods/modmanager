//! What the download picker offers: this repo's mods and the manager itself (from the newest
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
    /// Only on this game build ("retail" or "ubi2015"); empty = any.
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
    /// The repo holding its source (tooltip only: downloads come from `Catalog::repo`'s release).
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub tr: Tr,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// The manager itself (self-update).
    Menu,
    /// One of this repo's ASI mods.
    Mod { stem: String, hash: String, server: bool },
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
    /// Where it comes from, for the tooltip.
    pub home: String,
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

    /// The manager, then this repo's mods (`mods` from the newest release; empty until fetched),
    /// then the third-party packages.
    pub fn items(&self, mods: &[ModInfo]) -> Vec<Item> {
        let mut out = vec![Item {
            id: "menu".into(),
            kind: Kind::Menu,
            title: crate::i18n::tr("MOD MANAGER").into(),
            tip: crate::i18n::tr("This program. Updating it restarts it."),
            repo: self.repo.clone(),
            home: self.repo.clone(),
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
            let (title, tip) = pick(&m.title, &m.tip, &m.tr);
            out.push(Item {
                id: format!("mod:{}", m.stem),
                kind: Kind::Mod { stem: m.stem.clone(), hash: m.hash.clone(), server: m.server },
                title,
                tip,
                repo: self.repo.clone(),
                home: if m.repo.is_empty() { self.repo.clone() } else { m.repo.clone() },
                tag: None,
                asset: self.mods.asset.replace("{stem}", &m.stem),
                skip_asset: None,
                files: self.mods.files.clone(),
                set: Vec::new(),
                detect: Detect { files: vec![format!("scripts/{}.asi", m.stem), format!("scripts/{}.asi.disabled", m.stem)], marker: None },
                keep: self.mods.keep.clone(),
                obsolete: self.mods.obsolete.get(&m.stem).cloned().unwrap_or_default(),
            });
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
                home: p.repo.clone(),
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

/// `v1.2.10` > `v1.2.9`; non-numeric parts compare as text.
pub fn newer(a: &str, b: &str) -> bool {
    let parts = |s: &str| -> Vec<u64> { s.trim_start_matches(['v', 'V']).split(['.', '-']).map(|p| p.parse().unwrap_or(0)).collect() };
    parts(a) > parts(b)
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
        let items = c.items(&[ModInfo { stem: "ConvictionSights".into(), title: "SIGHTS".into(), tip: String::new(), server: true, hash: String::new(), repo: "sccmods/sights".into(), tr: Default::default() }]);
        assert_eq!(items[0].kind, Kind::Menu);
        assert_eq!(items[1].asset, "ConvictionSights.zip");
        assert_eq!((items[1].repo.as_str(), items[1].home.as_str()), (c.repo.as_str(), "sccmods/sights"));
        assert!(items.iter().any(|i| i.id == "dxvk"));
        // Fusion Fix and scc-lan-fix are not offered: our mods do their jobs.
        assert!(!items.iter().any(|i| i.id == "fusionfix" || i.id == "lan-fix"));
    }

    #[test]
    fn set_builds_are_known() {
        use crate::game::{RETAIL, UBI2015};
        for p in Catalog::builtin().packages {
            for s in &p.set {
                assert!(["", "retail", "ubi2015"].contains(&s.build.as_str()), "catalog.json {}: build \"{}\"", p.id, s.build);
            }
        }
        let s = |b: &str| IniSet { file: String::new(), section: String::new(), key: String::new(), value: String::new(), build: b.into() };
        assert!(s("").applies(None) && s("").applies(Some(RETAIL)));
        assert!(s("ubi2015").applies(Some(UBI2015)) && !s("ubi2015").applies(Some(RETAIL)) && !s("ubi2015").applies(None));
        assert!(s("retail").applies(Some(RETAIL)) && !s("retail").applies(Some(UBI2015)));
        assert!(!s("steam").applies(Some(RETAIL)));
    }

    #[test]
    fn versions() {
        assert!(newer("v1.2.10", "v1.2.9"));
        assert!(newer("1.1.0", "v1.0.9"));
        assert!(!newer("v1.0.0", "1.0.0"));
    }
}
