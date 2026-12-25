//! Reads a feed over HTTPS with its key. The key goes only to the address it was saved with: plain http and
//! redirects are refused, and a reply is limited in size and time.
use serde::de::DeserializeOwned;
use std::time::Duration;

const PATH: &str = "/api/wallpaper";
const MAX_REPLY_BYTES: u64 = 512 * 1024;
pub const MIN_KEY_LENGTH: usize = 32;
const FIRST_RETRY: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedError {
    /// The key is wrong, or was replaced.
    Refused,
    /// The feed isn't switched on yet, or the app is having trouble.
    Unavailable(u16),
    Offline,
    Unreadable,
}

impl std::fmt::Display for FeedError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Refused => write!(f, "key refused"),
            Self::Unavailable(code) => write!(f, "not ready ({code})"),
            Self::Offline => write!(f, "can't reach it"),
            Self::Unreadable => write!(f, "reply not understood"),
        }
    }
}

/// How long to wait after `failures` tries in a row that didn't get through, instead of `usual`. Starts short,
/// because Wi-Fi is often not ready right after Windows starts, and doubles until it is as long as `usual`.
pub fn retry_after(failures: u32, usual: Duration) -> Duration {
    match failures {
        0 => usual,
        tries => FIRST_RETRY.saturating_mul(1 << (tries - 1).min(10)).min(usual),
    }
}

/// "https://my-app.vercel.app" from whatever was pasted, or why it can't be used.
pub fn clean_address(typed: &str) -> Result<String, &'static str> {
    let typed = typed.trim();
    let rest = match typed.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => rest,
        Some(_) => return Err("The address must start with https://"),
        None => typed,
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':');
    if !host.contains('.') || !host.chars().all(allowed) {
        return Err("That doesn't look like a web address");
    }
    Ok(format!("https://{}", host.to_ascii_lowercase()))
}

pub fn clean_key(typed: &str) -> Result<String, &'static str> {
    let key = typed.trim();
    if key.len() < MIN_KEY_LENGTH {
        return Err("The key must be at least 32 characters");
    }
    if key.len() > 200 || !key.chars().all(|c| c.is_ascii_graphic()) {
        return Err("The key has characters it can't have");
    }
    Ok(key.to_string())
}

pub fn fetch<T: DeserializeOwned>(address: &str, key: &str) -> Result<T, FeedError> {
    get(address, key, true)
}

fn get<T: DeserializeOwned>(address: &str, key: &str, https_only: bool) -> Result<T, FeedError> {
    let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(https_only)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(concat!("horizon-wallpaper/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut reply = agent
        .get(format!("{address}{PATH}"))
        .header("Authorization", format!("Bearer {key}"))
        .header("Accept", "application/json")
        .call()
        .map_err(|_| FeedError::Offline)?;
    match reply.status().as_u16() {
        200 => {}
        401 | 403 => return Err(FeedError::Refused),
        code => return Err(FeedError::Unavailable(code)),
    }
    let body = reply.body_mut().with_config().limit(MAX_REPLY_BYTES).read_to_vec().map_err(|_| FeedError::Unreadable)?;
    serde_json::from_slice(&body).map_err(|_| FeedError::Unreadable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Market;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Answers one request and gives back what it was sent.
    fn serve(reply: String) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 4096];
            let read = stream.read(&mut request).unwrap();
            let _ = stream.write_all(reply.as_bytes());
            String::from_utf8_lossy(&request[..read]).into_owned()
        });
        (address, handle)
    }

    fn http(status: &str, extra: &str, body: &str) -> String {
        format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n{body}", body.len())
    }

    #[test]
    fn sends_the_key_in_the_header_only() {
        let (address, request) = serve(http("200 OK", "", r#"{"live":true}"#));
        let market: Market = get(&address, "secret-key", false).unwrap();
        assert!(market.live);
        let request = request.join().unwrap();
        assert!(request.starts_with("GET /api/wallpaper HTTP/1.1"));
        assert!(request.to_lowercase().contains("authorization: bearer secret-key"));
    }

    #[test]
    fn never_follows_a_redirect_with_the_key() {
        let (address, request) = serve(http("302 Found", "Location: http://127.0.0.1:1/steal\r\n", ""));
        assert_eq!(get::<Market>(&address, "k", false).unwrap_err(), FeedError::Unavailable(302));
        request.join().unwrap();
    }

    #[test]
    fn explains_failures() {
        for (status, body, error) in [("401 Unauthorized", "{}", FeedError::Refused), ("503 Service Unavailable", "{}", FeedError::Unavailable(503)), ("200 OK", "<html>", FeedError::Unreadable)] {
            let (address, request) = serve(http(status, "", body));
            assert_eq!(get::<Market>(&address, "k", false).unwrap_err(), error);
            request.join().unwrap();
        }
    }

    #[test]
    fn refuses_plain_http() {
        assert_eq!(fetch::<Market>("http://127.0.0.1:9", "k").unwrap_err(), FeedError::Offline);
    }

    /// Proves that secure connections work on this system. Needs the internet: cargo test -- --ignored
    #[test]
    #[ignore]
    fn https_works() {
        assert_eq!(fetch::<Market>("https://example.com", "not-a-real-key").unwrap_err(), FeedError::Unavailable(404));
    }

    #[test]
    fn retries_soon_then_less_often() {
        let usual = Duration::from_secs(600);
        let waits: Vec<u64> = (0..9).map(|failures| retry_after(failures, usual).as_secs()).collect();
        assert_eq!(waits, [600, 15, 30, 60, 120, 240, 480, 600, 600]);
        assert_eq!(retry_after(u32::MAX, usual), usual);
    }

    #[test]
    fn cleans_what_was_pasted() {
        assert_eq!(clean_address(" https://My-App.vercel.app/login?x=1 ").unwrap(), "https://my-app.vercel.app");
        assert_eq!(clean_address("my-app.vercel.app").unwrap(), "https://my-app.vercel.app");
        assert!(clean_address("http://my-app.vercel.app").is_err());
        assert!(clean_address("https://user@evil.example").is_err());
        assert!(clean_address("").is_err());
        assert!(clean_key("short").is_err());
        assert!(clean_key(&"a".repeat(64)).is_ok());
    }
}
