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
        serde_json::from_slice(bytes).map_err(|e| format!("BAD CATALOG: {e}"))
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
            title: "MOD MANAGER".into(),
            tip: "This program. Updating it restarts it.",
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
        let mut mods: Vec<&ModInfo> = mods.iter().collect();
        mods.sort_by(|a, b| a.title.cmp(&b.title));
        for m in mods {
            out.push(Item {
                id: format!("mod:{}", m.stem),
                kind: Kind::Mod { stem: m.stem.clone(), hash: m.hash.clone(), server: m.server },
                title: m.title.clone(),
                tip: leak(&m.tip),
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
        for p in &self.packages {
            out.push(Item {
                id: p.id.clone(),
                kind: Kind::Package,
                title: p.title.clone(),
                tip: leak(&p.tip),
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
    fn builtin_parses() {
        let c = Catalog::builtin();
        let items = c.items(&[ModInfo { stem: "ConvictionSights".into(), title: "SIGHTS".into(), tip: String::new(), server: true, hash: String::new(), repo: "sccmods/sights".into() }]);
        assert_eq!(items[0].kind, Kind::Menu);
        assert_eq!(items[1].asset, "ConvictionSights.zip");
        assert_eq!((items[1].repo.as_str(), items[1].home.as_str()), (c.repo.as_str(), "sccmods/sights"));
        assert!(items.iter().any(|i| i.id == "fusionfix"));
    }

    #[test]
    fn versions() {
        assert!(newer("v1.2.10", "v1.2.9"));
        assert!(newer("1.1.0", "v1.0.9"));
        assert!(!newer("v1.0.0", "1.0.0"));
    }
}
