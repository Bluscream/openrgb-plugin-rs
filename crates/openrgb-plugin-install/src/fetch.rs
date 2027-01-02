//! Downloads over https from GitHub's release hosts, and from nowhere else.

use crate::Error;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(all(windows, target_arch = "x86_64"))]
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

#[cfg(all(windows, target_arch = "x86_64"))]
mod https {
    use super::{Fetch, allowed, read_cancellable, retry};
    use crate::Error;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

    const MAX_REDIRECTS: usize = 5;
    /// Until an answer starts; OpenRGB may have to wait this long when it quits.
    const ANSWER: Duration = Duration::from_secs(10);
    const DOWNLOAD: Duration = Duration::from_secs(90);
    /// Without any data for this long the download counts as broken.
    const STALLED: Duration = Duration::from_secs(5);

    pub(crate) struct Https<'a> {
        agent: ureq::Agent,
        cancel: &'a AtomicBool,
    }

    impl<'a> Https<'a> {
        pub(crate) fn new(cancel: &'a AtomicBool) -> Self {
            let tls = TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build();
            let config = ureq::Agent::config_builder()
                .https_only(true)
                // Followed by hand, so that every hop is checked.
                .max_redirects(0)
                .http_status_as_error(false)
                .timeout_resolve(Some(ANSWER))
                .timeout_connect(Some(ANSWER))
                .timeout_recv_response(Some(ANSWER))
                .timeout_recv_body(Some(DOWNLOAD))
                .timeout_per_read(Some(STALLED))
                .user_agent("openrgb-plugin-install")
                .tls_config(tls)
                .build();
            Self {
                agent: config.new_agent(),
                cancel,
            }
        }

        fn request(&self, url: &str) -> Result<ureq::http::Response<ureq::Body>, Error> {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            if !allowed(url) {
                return Err(Error::Address(url.to_owned()));
            }
            self.agent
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

    impl Https<'_> {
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
                return read_cancellable(response.into_body().into_reader(), limit, self.cancel);
            }
            Err(Error::Release("too many redirects".to_owned()))
        }
    }

    impl Fetch for Https<'_> {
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
#[cfg_attr(not(all(windows, target_arch = "x86_64")), allow(dead_code))] // only Windows downloads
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

/// Reads in pieces and gives up in between when `cancel` is set.
#[cfg_attr(not(all(windows, target_arch = "x86_64")), allow(dead_code))] // only Windows downloads
pub(crate) fn read_cancellable(
    mut reader: impl Read,
    limit: u64,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, Error> {
    let mut data = Vec::new();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let read = reader
            .by_ref()
            .take(64 * 1024)
            .read_to_end(&mut data)
            .map_err(|e| Error::Download(e.to_string()))?;
        if data.len() as u64 > limit {
            return Err(Error::Release("a file is too large".to_owned()));
        }
        if read == 0 {
            return Ok(data);
        }
    }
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
    fn downloads_can_be_cancelled() {
        let cancel = AtomicBool::new(false);
        let data = vec![7; 200_000];
        assert_eq!(read_cancellable(&data[..], 200_000, &cancel).unwrap(), data);
        assert!(read_cancellable(&data[..], 199_999, &cancel).is_err());
        cancel.store(true, Ordering::Relaxed);
        assert!(matches!(
            read_cancellable(&data[..], 200_000, &cancel),
            Err(Error::Cancelled)
        ));
    }

    #[test]
    fn downloads_are_limited() {
        assert_eq!(read_limited(&b"12345"[..], 5).unwrap(), b"12345");
        assert!(read_limited(&b"123456"[..], 5).is_err());
    }
}
