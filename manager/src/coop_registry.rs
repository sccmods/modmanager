//! Shipped SCC classifications do not disappear when an INI is missing or edited.
const MODS: &str = include_str!("../../common/coop-mods.inc");

pub fn server(stem: &str) -> Option<bool> {
    MODS.lines().filter_map(|line| {
        let rest = line.strip_prefix("SCC_COOP_MOD(\"")?;
        let (name, value) = rest.split_once("\", ")?;
        name.eq_ignore_ascii_case(stem).then(|| value.trim_end_matches(')') == "true")
    }).next()
}
