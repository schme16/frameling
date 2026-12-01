//! `fetch` for a plugin that was allowed the internet. The Electron app's sandbox page lets a plugin's `fetch` reach only the https
//! sites the plugin listed and the person allowed (`public/plugin-host-net.html`: the policy `connect-src` narrowed to those origins;
//! plain http is never allowed). This is the same rule in plain code, over an HTTP client: the address must be https, its origin must be
//! one of the listed ones, and every hop of a redirect is checked again, so a listed site cannot send a plugin somewhere it was not
//! allowed to go.
//!
//! The limits: a minute for the whole request, 64 MB of answer, and at most eight requests at a time for each plugin.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The longest a request may take, start to finish.
pub const TIMEOUT: Duration = Duration::from_secs(60);
/// The most an answer may hold.
pub const MAX_BODY: usize = 64 * 1024 * 1024;
/// How many requests one plugin may have going at once.
pub const MAX_IN_FLIGHT: usize = 8;
const MAX_REDIRECTS: usize = 20;

/// Headers a page's `fetch` may not set (the browser fills them in itself), so a plugin cannot either.
const FORBIDDEN: [&str; 14] = ["host", "cookie", "cookie2", "origin", "referer", "connection", "content-length", "keep-alive", "te", "trailer", "transfer-encoding", "upgrade", "via", "expect"];

#[derive(Clone, Debug, Default)]
pub struct Request {
    pub url: String,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct Reply {
    pub status: u16,
    pub status_text: String,
    /// The address the answer came from (after redirects).
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// Splits `https://host:port/path` into (host, port, rest). None for anything that is not a plain https address.
pub fn split_https(url: &str) -> Option<(String, u16)> {
    let rest = url.strip_prefix("https://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let auth = &rest[..end];
    // No user names or passwords in an address a plugin reaches.
    if auth.contains('@') || auth.is_empty() {
        return None;
    }
    let (host, port) = match auth.rsplit_once(':') {
        // A bracketed IPv6 address keeps its own colons.
        Some((h, p)) if !p.contains(']') => (h, p.parse::<u16>().ok()?),
        _ => (auth, 443),
    };
    if host.is_empty() {
        return None;
    }
    Some((host.to_ascii_lowercase(), port))
}

/// Is this address one of the allowed origins (`https://api.example.com`, or with a port)?
pub fn allowed(url: &str, sites: &[String]) -> bool {
    let Some((host, port)) = split_https(url) else { return false };
    sites.iter().any(|s| split_https(s).is_some_and(|(h, p)| h == host && p == port))
}

/// The header names and values a plugin may send, cleaned.
pub fn clean_headers(list: &[(String, String)]) -> Vec<(String, String)> {
    list.iter()
        .filter(|(k, v)| {
            let k = k.to_ascii_lowercase();
            !k.is_empty() && !FORBIDDEN.contains(&k.as_str()) && !k.starts_with("proxy-") && !k.starts_with("sec-") && !v.contains(['\r', '\n']) && k.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
        })
        .cloned()
        .collect()
}

/// What the address a redirect points at is, made absolute against the one it came from.
fn resolve(from: &str, location: &str) -> Option<String> {
    if location.starts_with("https://") || location.starts_with("http://") {
        return Some(location.to_string());
    }
    let (host, port) = split_https(from)?;
    let origin = if port == 443 { format!("https://{host}") } else { format!("https://{host}:{port}") };
    if let Some(p) = location.strip_prefix("//") {
        return Some(format!("https://{p}"));
    }
    if location.starts_with('/') {
        return Some(format!("{origin}{location}"));
    }
    // A relative path: next to where it came from.
    let base = from.split(['?', '#']).next().unwrap_or(from);
    let dir = base.rfind('/').filter(|i| *i >= "https://".len()).map(|i| &base[..=i]).unwrap_or(&origin);
    Some(format!("{}{location}", if dir.ends_with('/') { dir.to_string() } else { format!("{dir}/") }))
}

fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .https_only(true)
        // Redirects are followed here, one hop at a time, so each can be checked against the allowed sites.
        .max_redirects(0)
        .max_redirects_will_error(false)
        .user_agent(format!("Frameling-plugin/{}", env!("CARGO_PKG_VERSION")))
        .build();
    ureq::Agent::new_with_config(config)
}

fn reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        410 => "Gone",
        413 => "Payload Too Large",
        422 => "Unprocessable Entity",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "",
    }
}

/// Makes the request, following redirects only to allowed sites. The error is the short, plain reason (a page's `fetch` says only that it
/// failed, so the plugin is told "Failed to fetch" and the reason goes to the log).
pub fn run(req: &Request, sites: &[String], stop: &AtomicBool) -> Result<Reply, String> {
    let mut url = req.url.clone();
    let mut method = req.method.to_ascii_uppercase();
    let mut body = req.body.clone();
    let agent = agent();
    for hop in 0..=MAX_REDIRECTS {
        if stop.load(Ordering::Relaxed) {
            return Err("stopped".into());
        }
        if !allowed(&url, sites) {
            return Err(if hop == 0 { "that site is not on the plugin's list".into() } else { "a redirect to a site that is not on the plugin's list".into() });
        }
        let mut b = ureq::http::Request::builder().method(method.as_str()).uri(url.as_str());
        for (k, v) in clean_headers(&req.headers) {
            b = b.header(k, v);
        }
        let result = if body.is_empty() { agent.run(b.body(()).map_err(|e| e.to_string())?) } else { agent.run(b.body(body.clone()).map_err(|e| e.to_string())?) };
        let mut resp = result.map_err(|e| e.to_string())?;
        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) && method != "HEAD" {
            if let Some(loc) = resp.headers().get("location").and_then(|v| v.to_str().ok()).and_then(|l| resolve(&url, l)) {
                if hop == MAX_REDIRECTS {
                    return Err("too many redirects".into());
                }
                // A post that is redirected to a page to read becomes a plain get, as a browser does.
                if status == 303 || ((status == 301 || status == 302) && method == "POST") {
                    method = "GET".into();
                    body.clear();
                }
                url = loc;
                continue;
            }
        }
        let headers: Vec<(String, String)> = resp.headers().iter().filter_map(|(k, v)| v.to_str().ok().map(|v| (k.as_str().to_string(), v.to_string()))).collect();
        let bytes = resp.body_mut().with_config().limit(MAX_BODY as u64).read_to_vec().map_err(|e| e.to_string())?;
        return Ok(Reply { status, status_text: reason(status).to_string(), url, headers, body: bytes });
    }
    Err("too many redirects".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sites() -> Vec<String> {
        vec!["https://api.example.com".into(), "https://other.example.org:8443".into()]
    }

    #[test]
    fn only_the_listed_https_sites_are_reachable() {
        assert!(allowed("https://api.example.com/v1/things?x=1", &sites()));
        assert!(allowed("https://API.example.com", &sites()));
        assert!(allowed("https://other.example.org:8443/a", &sites()));
        // Another port, another host, a lookalike, a user name in the address, and plain http are all out.
        assert!(!allowed("https://other.example.org/a", &sites()));
        assert!(!allowed("https://api.example.com:8443/", &sites()));
        assert!(!allowed("https://api.example.com.evil.net/", &sites()));
        assert!(!allowed("https://api.example.com@evil.net/", &sites()));
        assert!(!allowed("http://api.example.com/", &sites()));
        assert!(!allowed("https://evil.net/", &sites()));
        assert!(!allowed("api.example.com", &sites()));
        assert!(!allowed("https://api.example.com/", &[]));
    }

    #[test]
    fn a_plugin_cannot_set_the_headers_a_browser_keeps_for_itself() {
        let given = vec![("Authorization".to_string(), "Bearer x".to_string()), ("Cookie".to_string(), "a=b".to_string()), ("Host".to_string(), "evil".to_string()), ("X-Thing".to_string(), "1\r\nInjected: 1".to_string()), ("Sec-Fetch-Mode".to_string(), "x".to_string()), ("Accept".to_string(), "text/plain".to_string())];
        let kept: Vec<String> = clean_headers(&given).into_iter().map(|(k, _)| k).collect();
        assert_eq!(kept, ["Authorization", "Accept"]);
    }

    #[test]
    fn a_redirect_is_read_against_where_it_came_from() {
        assert_eq!(resolve("https://a.example.com/x/y?q=1", "/z").as_deref(), Some("https://a.example.com/z"));
        assert_eq!(resolve("https://a.example.com:8443/x/y", "/z").as_deref(), Some("https://a.example.com:8443/z"));
        assert_eq!(resolve("https://a.example.com/x/y", "w").as_deref(), Some("https://a.example.com/x/w"));
        assert_eq!(resolve("https://a.example.com/x/y", "//b.example.com/q").as_deref(), Some("https://b.example.com/q"));
        assert_eq!(resolve("https://a.example.com/x", "http://b.example.com/").as_deref(), Some("http://b.example.com/"));
    }

    #[test]
    fn a_request_to_an_unlisted_site_is_refused_before_anything_is_sent() {
        let stop = AtomicBool::new(false);
        let r = Request { url: "https://evil.net/".into(), method: "GET".into(), ..Default::default() };
        assert!(run(&r, &sites(), &stop).unwrap_err().contains("not on the plugin's list"));
        let r = Request { url: "http://api.example.com/".into(), method: "GET".into(), ..Default::default() };
        assert!(run(&r, &sites(), &stop).is_err());
    }
}
