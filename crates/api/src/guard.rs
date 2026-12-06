use axum::http::{HeaderMap, header};

pub use branding::COOKIE_NAME;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
    BadHost,
    BadOrigin,
    Unauthorized,
}

/// The access rules of docs/protocol.md: only our own host names (DNS rebinding), only our own
/// origin (cross-site requests), and a token from a cookie, a bearer header or `?token=`.
pub struct Guard {
    hosts: [String; 2],
    origins: [String; 2],
    token: String,
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0_u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

impl Guard {
    pub fn new(port: u16, token: String) -> Guard {
        let hosts = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
        let origins = [format!("http://{}", hosts[0]), format!("http://{}", hosts[1])];
        Guard { hosts, origins, token }
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    /// Host must be ours. Origin, when present, must be ours too; clients that send none
    /// (the Stream Deck plugin) pass this check and still need the token.
    pub fn check_origin(&self, headers: &HeaderMap) -> Result<(), Rejection> {
        let host = headers.get(header::HOST).and_then(|v| v.to_str().ok()).map(str::to_ascii_lowercase);
        if !host.is_some_and(|h| self.hosts.contains(&h)) {
            return Err(Rejection::BadHost);
        }
        if let Some(origin) = headers.get(header::ORIGIN) {
            let origin = origin.to_str().map(str::to_ascii_lowercase).unwrap_or_default();
            if !self.origins.contains(&origin) {
                return Err(Rejection::BadOrigin);
            }
        }
        Ok(())
    }

    pub fn check_token(&self, headers: &HeaderMap, query: Option<&str>) -> Result<(), Rejection> {
        let bearer = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "));
        let cookie = headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).find_map(|line| {
            line.split(';').find_map(|pair| pair.trim().strip_prefix(COOKIE_NAME)?.strip_prefix('='))
        });
        let from_query = query.and_then(|q| q.split('&').find_map(|pair| pair.strip_prefix("token=")));
        let accepted = [bearer, cookie, from_query]
            .into_iter()
            .flatten()
            .any(|candidate| constant_time_eq(candidate.as_bytes(), self.token.as_bytes()));
        if accepted { Ok(()) } else { Err(Rejection::Unauthorized) }
    }

    pub fn cookie(&self) -> String {
        format!("{COOKIE_NAME}={}; HttpOnly; SameSite=Strict; Path=/", self.token)
    }
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    const TOKEN: &str = "0123abcd";

    fn guard() -> Guard {
        Guard::new(47811, TOKEN.to_string())
    }

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(*name, HeaderValue::from_str(value).unwrap());
        }
        map
    }

    #[test]
    fn host_must_be_loopback_with_the_port() {
        let guard = guard();
        for host in ["127.0.0.1:47811", "localhost:47811", "LOCALHOST:47811"] {
            assert_eq!(guard.check_origin(&headers(&[("host", host)])), Ok(()), "{host}");
        }
        for host in ["evil.example:47811", "127.0.0.1", "127.0.0.1:1", "localhost.evil.com:47811", "[::1]:47811"] {
            assert_eq!(guard.check_origin(&headers(&[("host", host)])), Err(Rejection::BadHost), "{host}");
        }
        assert_eq!(guard.check_origin(&HeaderMap::new()), Err(Rejection::BadHost));
    }

    #[test]
    fn origin_is_optional_but_must_be_ours() {
        let guard = guard();
        let with = |origin| headers(&[("host", "127.0.0.1:47811"), ("origin", origin)]);
        assert_eq!(guard.check_origin(&headers(&[("host", "127.0.0.1:47811")])), Ok(()));
        assert_eq!(guard.check_origin(&with("http://127.0.0.1:47811")), Ok(()));
        assert_eq!(guard.check_origin(&with("http://localhost:47811")), Ok(()));
        for origin in ["https://evil.example", "http://127.0.0.1:47812", "null", "https://127.0.0.1:47811"] {
            assert_eq!(guard.check_origin(&with(origin)), Err(Rejection::BadOrigin), "{origin}");
        }
    }

    #[test]
    fn token_from_bearer_cookie_or_query() {
        let guard = guard();
        assert_eq!(guard.check_token(&headers(&[("authorization", "Bearer 0123abcd")]), None), Ok(()));
        assert_eq!(guard.check_token(&headers(&[("cookie", &format!("a=1; {COOKIE_NAME}=0123abcd; b=2"))]), None), Ok(()));
        assert_eq!(guard.check_token(&HeaderMap::new(), Some("x=1&token=0123abcd")), Ok(()));
    }

    #[test]
    fn wrong_or_missing_token_is_rejected() {
        let guard = guard();
        assert_eq!(guard.check_token(&HeaderMap::new(), None), Err(Rejection::Unauthorized));
        assert_eq!(guard.check_token(&headers(&[("authorization", "Bearer nope")]), None), Err(Rejection::Unauthorized));
        assert_eq!(guard.check_token(&headers(&[("authorization", "0123abcd")]), None), Err(Rejection::Unauthorized));
        assert_eq!(guard.check_token(&headers(&[("cookie", &format!("{COOKIE_NAME}=0123abcde"))]), None), Err(Rejection::Unauthorized));
        assert_eq!(guard.check_token(&headers(&[("cookie", &format!("x{COOKIE_NAME}=0123abcd"))]), None), Err(Rejection::Unauthorized));
        assert_eq!(guard.check_token(&HeaderMap::new(), Some("token=")), Err(Rejection::Unauthorized));
    }

    #[test]
    fn cookie_attributes() {
        assert_eq!(guard().cookie(), format!("{COOKIE_NAME}=0123abcd; HttpOnly; SameSite=Strict; Path=/"));
    }
}
