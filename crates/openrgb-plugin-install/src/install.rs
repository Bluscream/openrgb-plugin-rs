//! Downloads, checks and places a plugin.

use crate::fetch::{Fetch, read_limited};
use crate::known::{plugins_dir, will_be_enabled};
use crate::{Consent, KnownPlugin};
use openrgb_plugin_core::Host;
use sha2::{Digest, Sha256};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

const MAX_ARCHIVE: u64 = 64 * 1024 * 1024;
const MAX_FILE: u64 = 128 * 1024 * 1024;
const MAX_SUMS: u64 = 64 * 1024;

/// Why a plugin was not installed. Nothing is left in OpenRGB's plugins folder then.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// There are only Windows x64 builds.
    #[error("there is no ready-made build for this system; please install the plugin by hand")]
    Unsupported,
    /// A file of that name is there already. It is never overwritten.
    #[error("{0} is already in the plugins folder; restart OpenRGB or enable it there")]
    AlreadyInstalled(String),
    /// Download failed.
    #[error("the download failed: {0}")]
    Download(String),
    /// A redirect pointed somewhere else.
    #[error("the download was redirected to an unexpected address: {0}")]
    Address(String),
    /// The release does not have the files or checksums expected.
    #[error("the release is not as expected: {0}")]
    Release(String),
    /// The downloaded file is not the published one.
    #[error("the downloaded file does not match its published checksum")]
    Checksum,
    /// The plugin does not fit this OpenRGB.
    #[error("the plugin does not fit this OpenRGB: {0}")]
    Incompatible(String),
    /// The caller stopped it.
    #[error("the installation was cancelled")]
    Cancelled,
    /// Writing failed.
    #[error("could not write {path}: {source}")]
    Io {
        /// File or folder
        path: PathBuf,
        /// Cause
        source: std::io::Error,
    },
}

/// A plugin that was installed. Shown as text it tells the user what to do next.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Installed {
    /// Which one.
    pub plugin: KnownPlugin,
    /// Release, e.g. `v0.2.8`.
    pub version: String,
    /// Whether OpenRGB will enable it at its next start; otherwise the user has to.
    pub will_be_enabled: bool,
}

impl std::fmt::Display for Installed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} {} is installed. Please restart OpenRGB",
            self.plugin.name(),
            self.version
        )?;
        if self.will_be_enabled {
            write!(f, ".")
        } else {
            write!(f, ", then enable the plugin in Settings > Plugins.")
        }
    }
}

/// Installs the latest release of the plugin the user agreed to. Blocks while it downloads, so
/// call it on a thread of its own.
///
/// The archive has to match the release's `SHA256SUMS`, and the library's metadata (read without
/// loading it) OpenRGB's plugin interface, API version and Qt. Existing files are never
/// replaced. OpenRGB loads the plugin at its next start.
///
/// Set `cancel` in [`openrgb_plugin_core::Plugin::unload`] and then join the thread, or OpenRGB
/// has to wait for the download when it quits.
///
/// The checksum comes from the same release page: it protects against broken downloads, not
/// against someone who can publish releases there.
///
/// # Errors
/// See [`Error`].
#[allow(clippy::needless_pass_by_value)] // a consent is good for one installation
pub fn install(host: &Host, consent: Consent, cancel: &AtomicBool) -> Result<Installed, Error> {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        install_with(host, consent.0, &crate::fetch::Https::new(cancel))
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        let _ = (host, consent.0, cancel);
        Err(Error::Unsupported)
    }
}

#[cfg_attr(not(all(windows, target_arch = "x86_64")), allow(dead_code))] // used by the tests
fn install_with(host: &Host, plugin: KnownPlugin, net: &dyn Fetch) -> Result<Installed, Error> {
    let target = plugins_dir(host)
        .ok_or_else(|| Error::Release("OpenRGB's configuration folder is unknown".to_owned()))?;
    let library = format!("{}.dll", plugin.stem());
    refuse_existing(&target, &library)?;

    let version = latest_version(plugin, net)?;
    let archive = format!("{}-windows-x64.zip", plugin.stem());
    let base = format!("{}/releases/download/{version}", plugin.repository());
    let sums = net.get(&format!("{base}/SHA256SUMS"), MAX_SUMS)?;
    let expected = published_checksum(&String::from_utf8_lossy(&sums), &archive)?;
    let data = net.get(&format!("{base}/{archive}"), MAX_ARCHIVE)?;
    if hex(&Sha256::digest(&data)) != expected {
        return Err(Error::Checksum);
    }
    let dll = unpack(&data, &library)?;
    check_library(host, &library, &dll)?;
    place(&target, &library, &dll)?;
    Ok(Installed {
        plugin,
        version,
        will_be_enabled: will_be_enabled(&host.settings_key("Plugins"), plugin.name()),
    })
}

fn refuse_existing(dir: &Path, name: &str) -> Result<(), Error> {
    // Anything of that name counts, dangling links included.
    if dir.join(name).symlink_metadata().is_ok() {
        return Err(Error::AlreadyInstalled(name.to_owned()));
    }
    Ok(())
}

/// The tag `releases/latest` redirects to, so that archive and checksums are of one release.
fn latest_version(plugin: KnownPlugin, net: &dyn Fetch) -> Result<String, Error> {
    let to = net.redirect(&plugin.release_page())?;
    to.strip_prefix(&format!("{}/releases/tag/", plugin.repository()))
        .filter(|tag| {
            tag.starts_with('v')
                && tag.len() <= 32
                && !tag.contains("..")
                && tag
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        })
        .map(str::to_owned)
        .ok_or(Error::Address(to))
}

fn published_checksum(sums: &str, archive: &str) -> Result<String, Error> {
    sums.lines()
        .filter_map(|line| line.split_once(char::is_whitespace))
        .find(|(_, name)| name.trim_start().trim_start_matches('*').trim_end() == archive)
        .map(|(sum, _)| sum.to_ascii_lowercase())
        .filter(|sum| sum.len() == 64 && sum.chars().all(|c| c.is_ascii_hexdigit()))
        .ok_or_else(|| Error::Release(format!("no checksum for {archive}")))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

/// Only the file asked for, by its exact name; anything else in the archive is ignored.
fn unpack(data: &[u8], name: &str) -> Result<Vec<u8>, Error> {
    let mut zip = zip::ZipArchive::new(Cursor::new(data))
        .map_err(|e| Error::Release(format!("the archive cannot be read: {e}")))?;
    let file = zip
        .by_name(name)
        .map_err(|_| Error::Release(format!("{name} is missing")))?;
    read_limited(file, MAX_FILE)
}

/// A folder that goes away with its contents.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> Error {
    let path = path.to_owned();
    move |source| Error::Io { path, source }
}

/// Reads the library's metadata from a copy outside the plugins folder, without loading it.
fn check_library(host: &Host, name: &str, dll: &[u8]) -> Result<(), Error> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("openrgb-plugin-{}-{nanos}", std::process::id()));
    // Fails if it exists, so nobody else prepared it.
    std::fs::create_dir(&dir).map_err(io(&dir))?;
    let scratch = Scratch(dir);
    let path = scratch.0.join(name);
    std::fs::write(&path, dll).map_err(io(&path))?;
    host.check_plugin_file(&path).map_err(Error::Incompatible)
}

/// Writes the library, or leaves nothing behind. It gets its name only once it is complete, so
/// that a crash or power cut cannot leave half a library under it.
fn place(dir: &Path, name: &str, data: &[u8]) -> Result<(), Error> {
    std::fs::create_dir_all(dir).map_err(io(dir))?;
    let part = dir.join(format!("{name}.part"));
    let target = dir.join(name);
    let _ = std::fs::remove_file(&part); // of an installation that was cut off
    let result = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&part)
        .and_then(|mut file| {
            file.write_all(data)?;
            file.sync_all()
        })
        .map_err(io(&part))
        // Unlike a rename, a link never replaces a file, also not one that appeared meanwhile.
        .and_then(|()| {
            std::fs::hard_link(&part, &target).map_err(|source| match source.kind() {
                std::io::ErrorKind::AlreadyExists => Error::AlreadyInstalled(name.to_owned()),
                _ => io(&target)(source),
            })
        });
    let _ = std::fs::remove_file(&part);
    result
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
