//! HTTP(S) requests through WinHTTP, the HTTP stack built into Windows. Using it instead of a Rust HTTP
//! crate keeps TLS, proxies and certificates out of the binary (and in Windows' hands).
//!
//! Redirects are followed by hand so an `Authorization` header never travels to another host
//! (GitHub release downloads redirect to a signed storage URL that rejects it).

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Networking::WinHttp::*;

const AGENT: &str = concat!("sccmodmanager/", env!("CARGO_PKG_VERSION"));
const MAX_REDIRECTS: usize = 6;

pub struct Response {
    pub status: u32,
    pub body: Vec<u8>,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Closes a WinHTTP handle on drop.
struct H(*mut c_void);
impl Drop for H {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

struct Url<'a> {
    https: bool,
    host: &'a str,
    port: u16,
    path: &'a str,
}

fn parse(url: &str) -> Result<Url<'_>, String> {
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(crate::i18n::trf("not a web address: {0}", &[&url]));
    };
    let (authority, path) = rest.find('/').map_or((rest, "/"), |i| (&rest[..i], &rest[i..]));
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, p.parse().map_err(|_| crate::i18n::trf("bad port in {0}", &[&url]))?),
        None => (authority, if https { 443 } else { 80 }),
    };
    if host.is_empty() {
        return Err(crate::i18n::trf("no host in {0}", &[&url]));
    }
    Ok(Url { https, host, port, path })
}

fn header_u32(req: *mut c_void, query: u32) -> Option<u32> {
    let mut v: u32 = 0;
    let mut len = 4u32;
    let ok = unsafe {
        WinHttpQueryHeaders(req, query | WINHTTP_QUERY_FLAG_NUMBER, null(), &mut v as *mut u32 as *mut c_void, &mut len, null_mut())
    };
    (ok != 0).then_some(v)
}

fn header_str(req: *mut c_void, query: u32) -> Option<String> {
    let mut buf = vec![0u16; 4096];
    let mut len = (buf.len() * 2) as u32;
    let ok = unsafe { WinHttpQueryHeaders(req, query, null(), buf.as_mut_ptr() as *mut c_void, &mut len, null_mut()) };
    (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize / 2]))
}

fn last_error(what: &str) -> String {
    crate::i18n::trf("{0} failed ({1})", &[&what, &std::io::Error::last_os_error()])
}

/// GETs `url`. `headers` are sent to the first host only (and to later hops on the same host).
/// `progress(done, total)` is called as the body arrives; returning false cancels.
pub fn get(url: &str, headers: &[(&str, &str)], progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<Response, String> {
    request("GET", url, headers, &[], progress)
}

fn loopback(host: &str) -> bool {
    host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost")
}

/// Any method, with an optional JSON `body`. Loopback addresses skip the proxy and time out fast.
pub fn request(method: &str, url: &str, headers: &[(&str, &str)], body: &[u8], progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<Response, String> {
    let first_host = parse(url)?.host.to_ascii_lowercase();
    let local = loopback(&first_host);
    let open = |access| H(unsafe { WinHttpOpen(wide(AGENT).as_ptr(), access, null(), null(), 0) });
    let session = if local { open(WINHTTP_ACCESS_TYPE_NO_PROXY) } else { open(WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY) };
    // Before Windows 8.1 there is no automatic proxy mode.
    let session = if session.0.is_null() { open(WINHTTP_ACCESS_TYPE_DEFAULT_PROXY) } else { session };
    if session.0.is_null() {
        return Err(last_error(crate::i18n::tr("starting WinHTTP")));
    }
    if local {
        unsafe { WinHttpSetTimeouts(session.0, 2_000, 2_000, 5_000, 10_000) };
    } else {
        unsafe { WinHttpSetTimeouts(session.0, 10_000, 15_000, 30_000, 60_000) };
    }
    let mut current = url.to_string();
    for _ in 0..MAX_REDIRECTS {
        let u = parse(&current)?;
        let conn = H(unsafe { WinHttpConnect(session.0, wide(u.host).as_ptr(), u.port, 0) });
        if conn.0.is_null() {
            return Err(last_error(crate::i18n::tr("connecting")));
        }
        let flags = if u.https { WINHTTP_FLAG_SECURE } else { 0 };
        let req = H(unsafe { WinHttpOpenRequest(conn.0, wide(method).as_ptr(), wide(u.path).as_ptr(), null(), null(), null(), flags) });
        if req.0.is_null() {
            return Err(last_error(crate::i18n::tr("opening the request")));
        }
        let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        unsafe { WinHttpSetOption(req.0, WINHTTP_OPTION_REDIRECT_POLICY, &never as *const u32 as *const c_void, 4) };
        let same_host = u.host.eq_ignore_ascii_case(&first_host);
        let mut hdr = String::new();
        for (k, v) in headers {
            if same_host || !k.eq_ignore_ascii_case("authorization") {
                hdr.push_str(&format!("{k}: {v}\r\n"));
            }
        }
        if !body.is_empty() {
            hdr.push_str("Content-Type: application/json
");
        }
        let hw = wide(&hdr);
        let n = body.len() as u32;
        let sent = unsafe {
            WinHttpSendRequest(req.0, if hdr.is_empty() { null() } else { hw.as_ptr() }, u32::MAX, body.as_ptr() as *const c_void, n, n, 0) != 0
                && WinHttpReceiveResponse(req.0, null_mut()) != 0
        };
        if !sent {
            return Err(last_error(&crate::i18n::trf("contacting {0}", &[&u.host])));
        }
        let status = header_u32(req.0, WINHTTP_QUERY_STATUS_CODE).unwrap_or(0);
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let loc = header_str(req.0, WINHTTP_QUERY_LOCATION).ok_or(crate::i18n::tr("redirect without a location"))?;
            current = if loc.starts_with('/') { format!("{}://{}{}", if u.https { "https" } else { "http" }, u.host, loc) } else { loc };
            continue;
        }
        let total = header_u32(req.0, WINHTTP_QUERY_CONTENT_LENGTH).map(u64::from);
        let mut body = Vec::with_capacity(total.unwrap_or(0).min(256 << 20) as usize);
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut n = 0u32;
            if unsafe { WinHttpReadData(req.0, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut n) } == 0 {
                return Err(last_error(crate::i18n::tr("downloading")));
            }
            if n == 0 {
                break;
            }
            body.extend_from_slice(&buf[..n as usize]);
            if !progress(body.len() as u64, total) {
                return Err(crate::i18n::tr("cancelled").into());
            }
        }
        return Ok(Response { status, body });
    }
    Err(crate::i18n::tr("too many redirects").into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn urls() {
        let u = super::parse("https://api.github.com/repos/a/b/releases?per_page=5").unwrap();
        assert!(u.https && u.host == "api.github.com" && u.port == 443 && u.path == "/repos/a/b/releases?per_page=5");
        let u = super::parse("http://localhost:8080").unwrap();
        assert!(!u.https && u.port == 8080 && u.path == "/");
        assert!(super::parse("ftp://x").is_err());
    }
}
