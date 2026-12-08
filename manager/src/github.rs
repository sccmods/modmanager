//! GitHub releases: listing them and downloading their assets through the REST API.
//!
//! Public repos need no login. A token (from `SCCModManager.ini` [GitHub] Token, or the `GH_TOKEN` /
//! `GITHUB_TOKEN` environment variables) raises the rate limit and unlocks private repos. It is
//! only ever sent to api.github.com: `net::get` drops it on the redirect to the storage host.
//! Without a token, release files come from their github.com download links, which don't count
//! against the API's 60 requests an hour.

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
    /// The github.com download link (`browser_download_url`): public repos only, no API quota.
    pub browser: String,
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
                browser: s(a, "browser_download_url"),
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

    /// Without a token, a public file comes from its github.com link first; the API (one request
    /// of the hour's 60) is the fallback, and with a token the only way.
    pub fn download(&self, asset: &Asset, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<Vec<u8>, String> {
        if self.token.is_none() && asset.browser.starts_with("https://github.com/") {
            let mut stopped = false;
            let got = net::get(&asset.browser, &[("Accept", "application/octet-stream")], &mut |done, total| {
                let go = progress(done, total);
                stopped |= !go;
                go
            });
            match got {
                Ok(r) if r.status == 200 => return Self::whole(asset, r, false),
                Err(e) if stopped => return Err(e),
                // Not public after all, or the link failed: the API says what is wrong.
                _ => {}
            }
        }
        let r = self.get(&asset.url, "application/octet-stream", progress)?;
        Self::whole(asset, r, self.token.is_some())
    }

    fn whole(asset: &Asset, r: net::Response, has_token: bool) -> Result<Vec<u8>, String> {
        if r.status != 200 {
            return Err(status_error(r.status, &asset.name, has_token));
        }
        if asset.size != 0 && r.body.len() as u64 != asset.size {
            return Err(crate::i18n::trf("{0}: DOWNLOAD INCOMPLETE", &[&asset.name]));
        }
        Ok(r.body)
    }

    /// The `scc-*` repos (not archived) of a GitHub organization or user, as `owner/name`. With a
    /// token, an organization's private repos the token can read count too, and so do a user's own
    /// private repos when the token is theirs.
    pub fn scc_repos(&self, owner: &str) -> Result<Vec<String>, String> {
        let org = format!("/orgs/{owner}/repos?type=all&per_page=100");
        let (mut base, mut first) = (org.clone(), self.list(&format!("{org}&page=1"), owner)?);
        if first.is_none() {
            // Not an organization.
            base = if self.token.is_some() && self.login().is_some_and(|l| l.eq_ignore_ascii_case(owner)) {
                "/user/repos?affiliation=owner&per_page=100".into()
            } else {
                format!("/users/{owner}/repos?type=owner&per_page=100")
            };
            first = self.list(&format!("{base}&page=1"), owner)?;
        }
        let Some(mut all) = first else { return Err(status_error(404, owner, self.token.is_some())) };
        let mut last = all.len();
        let mut page = 2;
        while last == 100 && page <= 10 {
            let more = self.list(&format!("{base}&page={page}"), owner)?.unwrap_or_default();
            last = more.len();
            all.extend(more);
            page += 1;
        }
        let flag = |r: &Value, k: &str| r.get(k).and_then(Value::as_bool).unwrap_or(false);
        let mut out: Vec<String> = all
            .iter()
            .filter(|r| !flag(r, "archived") && !flag(r, "disabled"))
            .map(|r| s(r, "full_name"))
            .filter(|n| is_scc(n) && n.split('/').next().is_some_and(|o| o.eq_ignore_ascii_case(owner)))
            .collect();
        out.sort_by_key(|n| n.to_ascii_lowercase());
        out.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        Ok(out)
    }

    /// One page of a repo list; None if there is no such owner (404).
    fn list(&self, path: &str, owner: &str) -> Result<Option<Vec<Value>>, String> {
        let r = self.get(&format!("{API}{path}"), "application/vnd.github+json", &mut |_, _| true)?;
        match r.status {
            200 => {
                let v: Value = serde_json::from_slice(&r.body).map_err(|e| crate::i18n::trf("BAD REPLY FROM GITHUB: {0}", &[&e]))?;
                Ok(Some(v.as_array().cloned().unwrap_or_default()))
            }
            404 => Ok(None),
            s => Err(status_error(s, owner, self.token.is_some())),
        }
    }

    /// The token's own account name.
    fn login(&self) -> Option<String> {
        let v = self.json("/user", "user").ok()?;
        Some(s(&v, "login")).filter(|l| !l.is_empty())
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

/// A repo whose name starts with `scc-` is a mod repo.
pub fn is_scc(full_name: &str) -> bool {
    full_name.rsplit('/').next().is_some_and(|n| n.len() > 4 && n.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("scc-")))
}

/// The GitHub user or organization in what the player pasted: `name`, `@name`, or a link to it
/// or one of its repos. None if it can't be one.
pub fn parse_owner(input: &str) -> Option<String> {
    let mut t = input.trim();
    for prefix in ["https://", "http://", "www.", "github.com/", "@"] {
        if t.get(..prefix.len()).is_some_and(|head| head.eq_ignore_ascii_case(prefix)) {
            t = &t[prefix.len()..];
        }
    }
    let name = t.split(['/', '?', '#']).next()?;
    let ok = (1..=39).contains(&name.len())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && !name.starts_with('-')
        && !name.ends_with('-');
    ok.then(|| name.to_string())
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
    fn owners_and_mod_repos() {
        use super::{is_scc, parse_owner};
        for (input, want) in [
            ("sccmods", Some("sccmods")),
            (" @Some-One ", Some("Some-One")),
            ("https://github.com/sccmods", Some("sccmods")),
            ("github.com/sccmods/scc-hello", Some("sccmods")),
            ("HTTPS://WWW.GITHUB.COM/x/?tab=repositories", Some("x")),
            ("", None),
            ("-bad", None),
            ("bad-", None),
            ("two words", None),
            ("a_b", None),
            ("ééé/x", None),
            ("../x", None),
            (&"x".repeat(40), None),
        ] {
            assert_eq!(parse_owner(input).as_deref(), want, "{input:?}");
        }
        assert!(is_scc("o/scc-hello") && is_scc("o/SCC-Hello") && is_scc("scc-x"));
        assert!(!is_scc("o/scc-") && !is_scc("o/scchello") && !is_scc("o/my-scc-mod") && !is_scc("scc-/x"));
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

    #[test]
    fn assets_keep_their_github_com_link() {
        let v: serde_json::Value = serde_json::from_str(
            r#"{"tag_name":"v1.0.0","assets":[{"id":7,"name":"X.zip","size":3,
                "url":"https://api.github.com/repos/o/scc-x/releases/assets/7",
                "browser_download_url":"https://github.com/o/scc-x/releases/download/v1.0.0/X.zip"}]}"#,
        )
        .unwrap();
        let a = &super::parse_release(&v).unwrap().assets[0];
        assert_eq!(a.url, "https://api.github.com/repos/o/scc-x/releases/assets/7");
        assert_eq!(a.browser, "https://github.com/o/scc-x/releases/download/v1.0.0/X.zip");
    }

    /// Live: a public mod's file comes anonymously from its github.com link, whole (run with
    /// `cargo test -- --ignored`).
    #[test]
    #[ignore]
    fn live_anonymous_download() {
        let anonymous = super::Client::default();
        let r = anonymous.releases("sccmods/scc-hello", None).unwrap();
        let a = r[0].assets.iter().find(|a| a.name.ends_with(".zip")).unwrap();
        assert!(a.browser.starts_with("https://github.com/sccmods/scc-hello/releases/download/"), "{}", a.browser);
        let api_only = super::Asset { browser: String::new(), ..a.clone() };
        assert_eq!(anonymous.download(a, &mut |_, _| true).unwrap(), anonymous.download(&api_only, &mut |_, _| true).unwrap());
        assert!(anonymous.download(a, &mut |_, _| false).is_err(), "a cancel must not fall back to the API");
    }

    /// Live: the public example mod is found anonymously (run with `cargo test -- --ignored`).
    #[test]
    #[ignore]
    fn live_scc_repos() {
        let anonymous = super::Client::default();
        let found = anonymous.scc_repos("sccmods").unwrap();
        assert!(found.iter().any(|r| r == "sccmods/scc-hello"), "{found:?}");
        assert!(found.iter().all(|r| super::is_scc(r)));
        assert!(anonymous.scc_repos("this-owner-does-not-exist-sccmm").is_err());
    }
}
