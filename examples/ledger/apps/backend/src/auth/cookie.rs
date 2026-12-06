//! The session cookie: reading it from `Cookie` headers and writing `Set-Cookie`. A few lines
//! of string handling do not justify the `cookie` crate.

use hornero::axum::http::HeaderMap;
use hornero::axum::http::header::COOKIE;

use crate::API_PREFIX;

pub const NAME: &str = "ledger_session";

/// The session token in the request's `Cookie` headers, if there is a non-empty one.
pub fn token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == NAME)
        .map(|(_, value)| value.trim())
        .filter(|value| !value.is_empty())
}

/// Sets the session cookie for `max_age` seconds. `HttpOnly` keeps it from scripts, `SameSite`
/// from most cross-site requests, and `Path` from everything but the API.
pub fn set(token: &str, max_age: u64, secure: bool) -> String {
    let secure = if secure { "; Secure" } else { "" };
    format!("{NAME}={token}; HttpOnly; SameSite=Lax; Path={API_PREFIX}; Max-Age={max_age}{secure}")
}

/// Makes the browser forget the session cookie.
pub fn clear(secure: bool) -> String {
    set("", 0, secure)
}

#[cfg(test)]
mod tests {
    use hornero::axum::http::HeaderValue;

    use super::*;

    fn headers(values: &[&str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append(COOKIE, HeaderValue::from_str(value).unwrap());
        }
        headers
    }

    #[test]
    fn the_token_is_found_among_other_cookies() {
        assert_eq!(token(&headers(&["ledger_session=abc"])), Some("abc"));
        assert_eq!(
            token(&headers(&["theme=dark; ledger_session=abc ; lang=zh"])),
            Some("abc")
        );
        // HTTP/2 may split cookies over several headers.
        assert_eq!(
            token(&headers(&["theme=dark", "ledger_session=abc"])),
            Some("abc")
        );
    }

    #[test]
    fn no_token_without_the_cookie() {
        assert_eq!(token(&headers(&[])), None);
        assert_eq!(token(&headers(&["theme=dark"])), None);
        assert_eq!(token(&headers(&["ledger_session="])), None);
        assert_eq!(token(&headers(&["ledger_session_old=abc"])), None);
        assert_eq!(token(&headers(&["xledger_session=abc"])), None);
    }

    #[test]
    fn the_cookie_is_http_only_lax_and_scoped_to_the_api() {
        assert_eq!(
            set("abc", 60, false),
            "ledger_session=abc; HttpOnly; SameSite=Lax; Path=/api; Max-Age=60"
        );
        assert!(set("abc", 60, true).ends_with("; Secure"));
        assert_eq!(
            clear(false),
            "ledger_session=; HttpOnly; SameSite=Lax; Path=/api; Max-Age=0"
        );
    }
}
