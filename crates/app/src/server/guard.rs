use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;
use std::time::Instant;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::{CONTENT_TYPE, HOST, HeaderValue, ORIGIN};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use super::Server;
use super::error::ApiError;
use crate::state::lock;

/// Changes one address may make at once, and how fast more become available.
const BURST: f64 = 40.0;
const PER_SECOND: f64 = 1.0;
const MAX_CLIENTS: usize = 4096;

const PAGE_POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; \
    font-src 'self'; connect-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'none'; \
    frame-ancestors 'none'";

pub struct Guard {
    names: Vec<String>,
    clients: Mutex<HashMap<IpAddr, (f64, Instant)>>,
}

/// Splits `host[:port]`, including `[::1]:8400`.
fn host_name(host: &str) -> &str {
    if let Some(rest) = host.strip_prefix('[') {
        return rest.split(']').next().unwrap_or("");
    }
    host.rsplit_once(':').map_or(host, |(name, _)| name)
}

impl Guard {
    pub fn new(names: &[String]) -> Self {
        let clean = |n: &String| n.trim().trim_end_matches('.').to_ascii_lowercase();
        Self { names: names.iter().map(clean).filter(|n| !n.is_empty()).collect(), clients: Mutex::default() }
    }

    fn allows_host(&self, host: &str) -> bool {
        let name = host_name(host).trim_end_matches('.').to_ascii_lowercase();
        name == "localhost" || name.parse::<IpAddr>().is_ok() || self.names.contains(&name)
    }

    fn take(&self, client: IpAddr) -> bool {
        let now = Instant::now();
        let mut clients = lock(&self.clients);
        if clients.len() >= MAX_CLIENTS {
            clients.retain(|_, (_, seen)| seen.elapsed().as_secs() < 60);
        }
        let (tokens, seen) = clients.entry(client).or_insert((BURST, now));
        *tokens = (*tokens + seen.elapsed().as_secs_f64() * PER_SECOND).min(BURST);
        *seen = now;
        if *tokens < 1.0 {
            return false;
        }
        *tokens -= 1.0;
        true
    }

    fn check(&self, method: &Method, headers: &HeaderMap, client: IpAddr) -> Result<(), ApiError> {
        let read = |name| headers.get(name).and_then(|v: &HeaderValue| v.to_str().ok());
        let host = read(HOST).unwrap_or("");
        if !self.allows_host(host) {
            return Err(ApiError::new(
                StatusCode::FORBIDDEN,
                "host",
                "This name is not allowed. Use the computer's IP address, or add the name to ALLOWED_HOSTS.",
            ));
        }
        if matches!(*method, Method::GET | Method::HEAD) {
            return Ok(());
        }
        let origin = read(ORIGIN).and_then(|o| o.strip_prefix("http://").or_else(|| o.strip_prefix("https://")));
        if !origin.is_some_and(|o| o.eq_ignore_ascii_case(host)) {
            return Err(ApiError::new(StatusCode::FORBIDDEN, "origin", "Changes can only be made from this page."));
        }
        let kind = read(CONTENT_TYPE).and_then(|c| c.split(';').next()).unwrap_or("").trim();
        if !kind.eq_ignore_ascii_case("application/json") {
            return Err(ApiError::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, "type", "Changes must be sent as JSON."));
        }
        if !self.take(client) {
            return Err(ApiError::new(
                StatusCode::TOO_MANY_REQUESTS,
                "too_many",
                "Too many changes at once. Wait a moment and try again.",
            ));
        }
        Ok(())
    }
}

pub async fn check(
    State(server): State<Server>,
    ConnectInfo(client): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    let mut response = match server.guard.check(request.method(), request.headers(), client.ip()) {
        Ok(()) => next.run(request).await,
        Err(error) => error.into_response(),
    };
    let headers = response.headers_mut();
    let mut set = |name: &'static str, value: &'static str| {
        headers.entry(name).or_insert(HeaderValue::from_static(value));
    };
    set("content-security-policy", PAGE_POLICY);
    set("x-content-type-options", "nosniff");
    set("x-frame-options", "DENY");
    set("referrer-policy", "no-referrer");
    set("cross-origin-resource-policy", "same-origin");
    set("cross-origin-opener-policy", "same-origin");
    set("permissions-policy", "camera=(), geolocation=(), microphone=()");
    set("cache-control", "no-store");
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guard() -> Guard {
        Guard::new(&["My-PC.local".into(), " ".into()])
    }

    #[test]
    fn only_local_names_are_allowed() {
        let guard = guard();
        for host in ["localhost", "localhost:8400", "192.168.1.5:8400", "[::1]:8400", "my-pc.local:8400", "MY-PC.LOCAL"]
        {
            assert!(guard.allows_host(host), "{host}");
        }
        for host in ["", "evil.example", "localhost.evil.example:8400", "127.0.0.1.nip.io"] {
            assert!(!guard.allows_host(host), "{host}");
        }
    }

    fn change(host: &str, origin: Option<&str>, kind: &str) -> Result<(), ApiError> {
        let mut headers = HeaderMap::new();
        headers.insert(HOST, host.parse().unwrap());
        headers.insert(CONTENT_TYPE, kind.parse().unwrap());
        if let Some(origin) = origin {
            headers.insert(ORIGIN, origin.parse().unwrap());
        }
        guard().check(&Method::POST, &headers, [10, 0, 0, 1].into())
    }

    #[test]
    fn changes_need_a_matching_origin_and_json() {
        let json = "application/json";
        assert!(change("localhost:8400", Some("http://localhost:8400"), json).is_ok());
        assert!(change("localhost:8400", None, json).is_err());
        assert!(change("localhost:8400", Some("null"), json).is_err());
        assert!(change("localhost:8400", Some("http://localhost:9999"), json).is_err());
        assert!(change("localhost:8400", Some("http://evil.example"), json).is_err());
        assert!(change("localhost:8400", Some("http://localhost:8400"), "text/plain").is_err());
    }

    #[test]
    fn bursts_are_limited_per_client() {
        let guard = guard();
        let allowed = (0..100).filter(|_| guard.take([10, 0, 0, 1].into())).count();
        assert!((40..=42).contains(&allowed));
        assert!(guard.take([10, 0, 0, 2].into()));
    }
}
