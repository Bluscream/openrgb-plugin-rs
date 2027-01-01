//! `build.rs` helper for [`openrgb-plugin`](https://docs.rs/openrgb-plugin) plugins.
//!
//! Generates the Qt plugin metadata OpenRGB requires, runs Qt's `moc` on the C++ shim and
//! compiles and links it into the plugin. Needs a Qt 6 installation found through the
//! `QMAKE` environment variable (or `qmake` on `PATH`); use the same Qt version and compiler
//! family as the OpenRGB build the plugin is for, or OpenRGB will refuse to load it.
//!
//! In `build.rs`:
//!
//! ```no_run
//! openrgb_plugin_build::PluginBuild::new("org.example.hello", "Hello")
//!     .url("https://example.org")
//!     .build()
//!     .expect("building the OpenRGB plugin shim");
//! ```

use std::path::{Path, PathBuf};
use std::process::Command;

/// The OpenRGB plugin API version the vendored headers implement (OpenRGB 1.1).
pub const OPENRGB_PLUGIN_API_VERSION: u32 = 5;

const SHIM_FILES: [&str; 12] = [
    "openrgb_rs.h",
    "RustPlugin.h",
    "RustPlugin.cpp",
    "RustHost.cpp",
    "RustNotify.cpp",
    "RustMessages.cpp",
    "FormWidget.h",
    "FormWidget.cpp",
    "FormInputs.cpp",
    "FormContainers.cpp",
    "FormHelpers.h",
    "FormHelpers.cpp",
];

/// The shim's translation units (the rest of `SHIM_FILES` are headers).
fn shim_sources() -> impl Iterator<Item = &'static str> {
    SHIM_FILES.into_iter().filter(|f| {
        Path::new(f)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("cpp"))
    })
}

/// Errors while building the shim.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Qt could not be found or used.
    #[error("Qt: {0}")]
    Qt(String),
    /// Reading or writing build files failed.
    #[error("{path}: {source}")]
    Io {
        /// File involved
        path: PathBuf,
        /// Cause
        source: std::io::Error,
    },
    /// A required Cargo build-script variable is missing.
    #[error("environment variable {0} is not set (run from build.rs)")]
    Env(&'static str),
}

/// Configures and builds the C++ shim for one plugin.
#[derive(Debug, Clone)]
pub struct PluginBuild {
    id: String,
    name: String,
    version: Option<String>,
    url: String,
}

impl PluginBuild {
    /// `id` must be unique among OpenRGB plugins (reverse-DNS style is a good choice).
    #[must_use]
    pub fn new(id: &str, name: &str) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            version: None,
            url: String::new(),
        }
    }

    /// Version shown in OpenRGB (default: the plugin crate's version).
    #[must_use]
    pub fn version(mut self, version: &str) -> Self {
        self.version = Some(version.to_owned());
        self
    }

    /// Project URL shown in OpenRGB.
    #[must_use]
    pub fn url(mut self, url: &str) -> Self {
        url.clone_into(&mut self.url);
        self
    }

    /// Generates metadata, runs moc, compiles and links the shim.
    ///
    /// # Errors
    /// When Qt cannot be found or a build file cannot be written.
    pub fn build(self) -> Result<(), Error> {
        let out_dir = PathBuf::from(std::env::var("OUT_DIR").map_err(|_| Error::Env("OUT_DIR"))?);
        let shim_dir = out_dir.join("openrgb-shim");
        std::fs::create_dir_all(&shim_dir).map_err(|source| Error::Io {
            path: shim_dir.clone(),
            source,
        })?;

        let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        for file in SHIM_FILES {
            let from = crate_dir.join("cpp").join(file);
            std::fs::copy(&from, shim_dir.join(file))
                .map_err(|source| Error::Io { path: from, source })?;
            println!(
                "cargo::rerun-if-changed={}",
                crate_dir.join("cpp").join(file).display()
            );
        }
        let metadata = shim_dir.join("plugin.json");
        std::fs::write(&metadata, self.metadata_json()).map_err(|source| Error::Io {
            path: metadata,
            source,
        })?;
        println!("cargo::rerun-if-env-changed=QMAKE");

        let vendor = crate_dir.join("vendor").join("openrgb");
        let modules = ["Core", "Gui", "Widgets"].map(String::from).to_vec();
        let mut qt = qt_build_utils::QtBuild::new(modules).map_err(|e| Error::Qt(e.to_string()))?;
        // moc must see OpenRGBPluginInterface.h to expand OpenRGBPluginInterface_IID.
        let moc_args = qt_build_utils::MocArguments::default().include_paths([
            shim_dir.clone(),
            vendor.clone(),
            vendor.join("RGBController"),
        ]);
        let moc = qt.moc().compile(shim_dir.join("RustPlugin.h"), moc_args);

        let mut cc = cc::Build::new();
        cc.cpp(true)
            .std("c++17")
            .include(&shim_dir)
            .include(&vendor)
            .include(vendor.join("RGBController"))
            .includes(qt.include_paths())
            .files(shim_sources().map(|f| shim_dir.join(f)))
            .file(moc.cpp)
            // Exported under the real names by openrgb_plugin::ffi (see there for why).
            .define("qt_plugin_instance", "orgb_qt_plugin_instance")
            .define(
                "qt_plugin_query_metadata_v2",
                "orgb_qt_plugin_query_metadata_v2",
            )
            // OpenRGB uses Qt's release libraries; without this the plugin metadata says
            // "debug" and QPluginLoader refuses it ("Cannot mix debug and release libraries").
            .define("QT_NO_DEBUG", None)
            .warnings(false);
        if cc.get_compiler().is_like_msvc() {
            cc.flag("/Zc:__cplusplus")
                .flag("/permissive-")
                .flag("/utf-8")
                .flag("/EHsc");
        }
        qt.cargo_link_libraries(&mut cc);
        cc.compile("openrgb_rs_shim");
        Ok(())
    }

    fn metadata_json(&self) -> String {
        let version = self
            .version
            .clone()
            .or_else(|| std::env::var("CARGO_PKG_VERSION").ok())
            .unwrap_or_default();
        serde_json::json!({
            "OpenRGBPluginAPIVersion": OPENRGB_PLUGIN_API_VERSION,
            "Id": self.id,
            "Name": self.name,
            "VersionStr": version,
            "Commit": git_commit().unwrap_or_default(),
            "Url": self.url,
        })
        .to_string()
    }
}

fn git_commit() -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_has_what_openrgb_requires() {
        let json = PluginBuild::new("org.test.x", "X")
            .version("1.2.3")
            .url("https://x")
            .metadata_json();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["OpenRGBPluginAPIVersion"], 5);
        assert_eq!(v["Id"], "org.test.x");
        assert_eq!(v["Name"], "X");
        assert_eq!(v["VersionStr"], "1.2.3");
        assert_eq!(v["Url"], "https://x");
    }

    #[test]
    fn shim_and_headers_are_packaged() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        for f in SHIM_FILES {
            assert!(dir.join("cpp").join(f).is_file(), "missing cpp/{f}");
        }
        for f in [
            "OpenRGBPluginInterface.h",
            "filesystem.h",
            "RGBController/RGBControllerInterface.h",
            "nlohmann/json.hpp",
        ] {
            assert!(
                dir.join("vendor/openrgb").join(f).is_file(),
                "missing vendor/openrgb/{f}"
            );
        }
    }
}
