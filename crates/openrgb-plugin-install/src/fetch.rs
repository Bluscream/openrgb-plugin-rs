//! Downloads over https from GitHub's release hosts, and from nowhere else.

use crate::Error;
use std::io::Read;

#[cfg(windows)]
pub(crate) use https::Https;

/// What [`crate::install`] needs from the network; replaced in tests.
pub(crate) trait Fetch {
    /// Where `url` redirects to.
    fn redirect(&self, url: &str) -> Result<String, Error>;
    /// The contents of `url`, at most `limit` bytes.
    fn get(&self, url: &str, limit: u64) -> Result<Vec<u8>, Error>;
}

/// GitHub and the hosts it serves release files from. Everything else, other schemes, ports and
/// user names included, is refused.
pub(crate) fn allowed(url: &str) -> bool {
    url.strip_prefix("https://")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(host, _)| {
            matches!(
                host,
                "github.com"
                    | "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
            )
        })
}

#[cfg(windows)]
mod https {
    use super::{Fetch, allowed, read_limited, retry};
    use crate::Error;
    use std::time::Duration;
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

    const MAX_REDIRECTS: usize = 5;
    const TIMEOUT: Duration = Duration::from_secs(120);

    pub(crate) struct Https(ureq::Agent);

    impl Https {
        pub(crate) fn new() -> Self {
            let tls = TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build();
            let config = ureq::Agent::config_builder()
                .https_only(true)
                // Followed by hand, so that every hop is checked.
                .max_redirects(0)
                .http_status_as_error(false)
                .timeout_global(Some(TIMEOUT))
                .user_agent("openrgb-plugin-install")
                .tls_config(tls)
                .build();
            Self(config.new_agent())
        }

        fn request(&self, url: &str) -> Result<ureq::http::Response<ureq::Body>, Error> {
            if !allowed(url) {
                return Err(Error::Address(url.to_owned()));
            }
            self.0
                .get(url)
                .call()
                .map_err(|e| Error::Download(e.to_string()))
        }
    }

    fn location(response: &ureq::http::Response<ureq::Body>) -> Option<String> {
        response
            .status()
            .is_redirection()
            .then(|| response.headers().get("location")?.to_str().ok())
            .flatten()
            .map(str::to_owned)
    }

    impl Https {
        fn download(&self, url: &str, limit: u64) -> Result<Vec<u8>, Error> {
            let mut url = url.to_owned();
            for _ in 0..=MAX_REDIRECTS {
                let response = self.request(&url)?;
                if let Some(next) = location(&response) {
                    url = next;
                    continue;
                }
                if response.status() != 200 {
                    return Err(Error::Release(format!("HTTP {}", response.status())));
                }
                return read_limited(response.into_body().into_reader(), limit);
            }
            Err(Error::Release("too many redirects".to_owned()))
        }
    }

    impl Fetch for Https {
        fn redirect(&self, url: &str) -> Result<String, Error> {
            retry(|| {
                let response = self.request(url)?;
                location(&response).ok_or_else(|| {
                    Error::Release(format!("no release found (HTTP {})", response.status()))
                })
            })
        }

        fn get(&self, url: &str, limit: u64) -> Result<Vec<u8>, Error> {
            retry(|| self.download(url, limit))
        }
    }
}

/// Tries again after a broken connection, but not after an answer that was wrong.
#[cfg_attr(not(windows), allow(dead_code))] // only Windows downloads
fn retry<T>(mut attempt: impl FnMut() -> Result<T, Error>) -> Result<T, Error> {
    for pause_ms in [500, 2000] {
        match attempt() {
            Err(Error::Download(_)) => {
                std::thread::sleep(std::time::Duration::from_millis(pause_ms));
            }
            done => return done,
        }
    }
    attempt()
}

pub(crate) fn read_limited(reader: impl Read, limit: u64) -> Result<Vec<u8>, Error> {
    let mut data = Vec::new();
    reader
        .take(limit + 1)
        .read_to_end(&mut data)
        .map_err(|e| Error::Download(e.to_string()))?;
    if data.len() as u64 > limit {
        return Err(Error::Release("a file is too large".to_owned()));
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_github_over_https() {
        for ok in [
            "https://github.com/a/b",
            "https://release-assets.githubusercontent.com/x?y",
        ] {
            assert!(allowed(ok), "{ok}");
        }
        for bad in [
            "http://github.com/a",
            "https://github.com.evil.example/a",
            "https://github.com@evil.example/a",
            "https://github.com:8443/a",
            "https://evil.example/https://github.com/",
            "https://raw.githubusercontent.com/a",
            "https://github.com",
            "file:///github.com/",
            "/relative",
        ] {
            assert!(!allowed(bad), "{bad}");
        }
    }

    #[test]
    fn only_broken_connections_are_retried() {
        let mut calls = 0;
        let ok = retry(|| {
            calls += 1;
            if calls < 2 {
                Err(Error::Download("aborted".into()))
            } else {
                Ok(calls)
            }
        });
        assert_eq!(ok.unwrap(), 2);
        calls = 0;
        let wrong: Result<(), _> = retry(|| {
            calls += 1;
            Err(Error::Checksum)
        });
        assert!(wrong.is_err());
        assert_eq!(calls, 1);
    }

    #[test]
    fn downloads_are_limited() {
        assert_eq!(read_limited(&b"12345"[..], 5).unwrap(), b"12345");
        assert!(read_limited(&b"123456"[..], 5).is_err());
    }
}
