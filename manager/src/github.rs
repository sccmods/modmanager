//! GitHub releases: listing them and downloading their assets through the REST API.
//!
//! Public repos need no login. A token (from `SCCModManager.ini` [GitHub] Token, or the `GH_TOKEN` /
//! `GITHUB_TOKEN` environment variables) raises the rate limit and unlocks private repos. It is
//! only ever sent to api.github.com: `net::get` drops it on the redirect to the storage host.

use serde_json::Value;

use crate::net;

const API: &str = "https://api.github.com";

#[derive(Clone, Debug)]
pub struct Asset {
    pub id: u64,
    pub name: String,
    pub size: u64,
    /// API URL; downloading it with `Accept: application/octet-stream` works for private repos too.
    pub url: String,
    pub updated: String,
}

#[derive(Clone, Debug)]
pub struct Release {
    pub tag: String,
    /// Publish date, `YYYY-MM-DD`.
    pub date: String,
    pub prerelease: bool,
    pub assets: Vec<Asset>,
}

#[derive(Clone, Default)]
pub struct Client {
    pub token: Option<String>,
}

/// What went wrong, in words for the status line.
fn status_error(status: u32, repo: &str, has_token: bool) -> String {
    match status {
        401 => crate::i18n::tr("GITHUB TOKEN REJECTED").into(),
        403 | 429 => crate::i18n::tr("GITHUB RATE LIMIT: TRY AGAIN LATER OR ADD A TOKEN").into(),
        404 if !has_token => crate::i18n::trf("{0}: NOT FOUND (PRIVATE? ADD A GITHUB TOKEN)", &[&repo]),
        404 => crate::i18n::trf("{0}: NOT FOUND", &[&repo]),
        s => crate::i18n::trf("GITHUB ERROR {0}", &[&s]),
    }
}

fn public_fallback(response: net::Response, authenticated: bool,
                   retry: impl FnOnce() -> Result<net::Response, String>) -> net::Response {
    if authenticated && matches!(response.status, 401 | 403) {
        if let Ok(public) = retry() {
            if public.status == 200 { return public; }
        }
    }
    response
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn parse_release(r: &Value) -> Option<Release> {
    if r.get("draft").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let assets = r
        .get("assets")?
        .as_array()?
        .iter()
        .filter_map(|a| {
            Some(Asset {
                id: a.get("id")?.as_u64()?,
                name: s(a, "name"),
                size: a.get("size").and_then(Value::as_u64).unwrap_or(0),
                url: s(a, "url"),
                updated: s(a, "updated_at"),
            })
        })
        .collect();
    Some(Release {
        tag: s(r, "tag_name"),
        date: s(r, "published_at").chars().take(10).collect(),
        prerelease: r.get("prerelease").and_then(Value::as_bool).unwrap_or(false),
        assets,
    })
}

impl Client {
    pub fn from_env(ini_token: Option<&str>) -> Self {
        let token = ini_token
            .map(str::to_string)
            .or_else(|| std::env::var("GH_TOKEN").ok())
            .or_else(|| std::env::var("GITHUB_TOKEN").ok())
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
        Client { token }
    }

    fn get(&self, url: &str, accept: &str, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<net::Response, String> {
        let auth = self.token.as_ref().map(|t| format!("Bearer {t}"));
        let mut h = vec![("Accept", accept), ("X-GitHub-Api-Version", "2022-11-28")];
        // Catalog entries may supply URLs: credentials only belong on the GitHub API.
        if let Some(a) = auth.as_ref().filter(|_| url.starts_with("https://api.github.com/")) {
            h.push(("Authorization", a));
        }
        let response = net::get(url, &h, progress)?;
        let authenticated = h.iter().any(|(key, _)| *key == "Authorization");
        Ok(public_fallback(response, authenticated, || {
            h.retain(|(key, _)| *key != "Authorization");
            // A stale token must not prevent anonymous access to a public release.
            // Preserve the authenticated error when anonymous access also fails.
            net::get(url, &h, progress)
        }))
    }

    fn json(&self, path: &str, repo: &str) -> Result<Value, String> {
        let r = self.get(&format!("{API}{path}"), "application/vnd.github+json", &mut |_, _| true)?;
        if r.status != 200 {
            return Err(status_error(r.status, repo, self.token.is_some()));
        }
        serde_json::from_slice(&r.body).map_err(|e| crate::i18n::trf("BAD REPLY FROM GITHUB: {0}", &[&e]))
    }

    /// Newest first. With `tag`, only that release (for repos that keep one rolling release per
    /// game, like WidescreenFixesPack's `scc`).
    pub fn releases(&self, repo: &str, tag: Option<&str>) -> Result<Vec<Release>, String> {
        if let Some(tag) = tag {
            let v = self.json(&format!("/repos/{repo}/releases/tags/{tag}"), repo)?;
            return Ok(parse_release(&v).into_iter().collect());
        }
        let v = self.json(&format!("/repos/{repo}/releases?per_page=30"), repo)?;
        Ok(v.as_array().map(|a| a.iter().filter_map(parse_release).collect()).unwrap_or_default())
    }

    pub fn download(&self, asset: &Asset, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<Vec<u8>, String> {
        let r = self.get(&asset.url, "application/octet-stream", progress)?;
        if r.status != 200 {
            return Err(status_error(r.status, &asset.name, self.token.is_some()));
        }
        if asset.size != 0 && r.body.len() as u64 != asset.size {
            return Err(crate::i18n::trf("{0}: DOWNLOAD INCOMPLETE", &[&asset.name]));
        }
        Ok(r.body)
    }

    /// A file from the repo's default branch (used for the live catalog).
    pub fn file(&self, repo: &str, path: &str) -> Result<Vec<u8>, String> {
        let r = self.get(&format!("{API}/repos/{repo}/contents/{path}"), "application/vnd.github.raw+json", &mut |_, _| true)?;
        if r.status != 200 {
            return Err(status_error(r.status, repo, self.token.is_some()));
        }
        Ok(r.body)
    }
}

/// `*` matches any run of characters (including `/`); case-insensitive, like Windows file names.
pub fn glob(pattern: &str, name: &str) -> bool {
    let (p, n) = (pattern.to_ascii_lowercase(), name.to_ascii_lowercase());
    let parts: Vec<&str> = p.split('*').collect();
    if parts.len() == 1 {
        return p == n;
    }
    let mut rest = n.as_str();
    for (i, part) in parts.iter().enumerate() {
        if i == 0 {
            let Some(r) = rest.strip_prefix(part) else { return false };
            rest = r;
        } else if i == parts.len() - 1 {
            return rest.ends_with(part);
        } else {
            let Some(at) = rest.find(part) else { return false };
            rest = &rest[at + part.len()..];
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::glob;

    #[test]
    fn public_releases_survive_a_stale_token() {
        let response = |status| crate::net::Response { status, body: vec![] };
        assert_eq!(super::public_fallback(response(401), true, || Ok(response(200))).status, 200);
        assert_eq!(super::public_fallback(response(403), true, || Ok(response(200))).status, 200);
        assert_eq!(super::public_fallback(response(401), true, || Ok(response(404))).status, 401);
        assert_eq!(super::public_fallback(response(403), true, || Err("offline".into())).status, 403);
        assert_eq!(super::public_fallback(response(200), true, || panic!("already succeeded")).status, 200);
        assert_eq!(super::public_fallback(response(403), false, || panic!("already anonymous")).status, 403);
    }

    #[test]
    fn globs() {
        assert!(glob("dxvk-*.tar.gz", "dxvk-3.1.1.tar.gz"));
        assert!(glob("*native*", "dxvk-native-3.1.1-steamrt-sniper.tar.gz"));
        assert!(glob("*/x32/d3d9.dll", "dxvk-3.1.1/x32/d3d9.dll"));
        assert!(!glob("*/x32/d3d9.dll", "dxvk-3.1.1/x64/d3d9.dll"));
        assert!(glob("Systemdetection.DLL", "systemdetection.dll"));
        assert!(glob("*", "a/b"));
        assert!(!glob("a*b*c", "a-c-b"));
    }

    /// Live check against GitHub (run with `cargo test -- --ignored`).
    #[test]
    #[ignore]
    fn live_releases() {
        let c = super::Client::from_env(None);
        let r = c.releases("ThirteenAG/WidescreenFixesPack", Some("scc")).unwrap();
        assert!(r[0].assets.iter().any(|a| a.name == "SplinterCellConviction.FusionFix.zip"));
        let r = c.releases("doitsujin/dxvk", None).unwrap();
        assert!(!r.is_empty());
    }
}
