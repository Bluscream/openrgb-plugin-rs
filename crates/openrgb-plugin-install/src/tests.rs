//! The whole installation against a fake network and a temporary configuration folder.

use super::*;
use openrgb_plugin_core::ui::Event;
use openrgb_plugin_core::{Backend, LogLevel};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const HASS: KnownPlugin = KnownPlugin::HomeAssistant;
const DLL: &str = "openrgb_hass_plugin.dll";
const BASE: &str = "https://github.com/Bluscream/openrgb-hass-plugin-rs/releases";

#[derive(Default)]
struct Calls {
    opened: Mutex<Vec<String>>,
    checked: Mutex<Vec<PathBuf>>,
}

struct Fake {
    dir: PathBuf,
    plugins: String,
    fits: bool,
    calls: Arc<Calls>,
}

impl Backend for Fake {
    fn log(&self, _: LogLevel, _: &str) {}
    fn settings(&self) -> String {
        "{}".into()
    }
    fn set_settings(&self, _: &str) {}
    fn device_create(&self, _: &str, _: u64) -> Option<u64> {
        None
    }
    fn device_update(&self, _: u64, _: &str) {}
    fn device_remove(&self, _: u64) {}
    fn device_colors(&self, _: u64) -> Vec<u32> {
        Vec::new()
    }
    fn device_set_colors(&self, _: u64, _: &[u32]) {}
    fn ui_update(&self, _: &str) {}
    fn config_dir(&self) -> String {
        self.dir.to_string_lossy().into_owned()
    }
    fn plugins(&self) -> String {
        self.plugins.clone()
    }
    fn settings_key(&self, _: &str) -> String {
        r#"{"plugins":[{"name":"X","enabled":false}]}"#.into()
    }
    fn open_url(&self, url: &str) {
        self.calls.opened.lock().unwrap().push(url.to_owned());
    }
    fn check_plugin_file(&self, path: &str) -> Result<(), String> {
        assert!(Path::new(path).is_file(), "the copy exists while checked");
        self.calls.checked.lock().unwrap().push(path.into());
        if self.fits {
            Ok(())
        } else {
            Err("API 4".into())
        }
    }
}

struct Setup {
    host: Host,
    calls: Arc<Calls>,
    dir: Scratch,
}

fn setup(name: &str, fits: bool, plugins: &str) -> Setup {
    let dir = std::env::temp_dir().join(format!("orgb-install-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("plugins")).unwrap();
    let calls = Arc::new(Calls::default());
    let host = Host::new(Box::new(Fake {
        dir: dir.clone(),
        plugins: plugins.to_owned(),
        fits,
        calls: calls.clone(),
    }));
    Setup {
        host,
        calls,
        dir: Scratch(dir),
    }
}

impl Setup {
    fn plugin_files(&self) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(self.dir.0.join("plugins"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

type Expected = fn(&Error) -> bool;

struct Net {
    latest: String,
    files: HashMap<String, Vec<u8>>,
}

impl Fetch for Net {
    fn redirect(&self, url: &str) -> Result<String, Error> {
        assert!(url.ends_with("/releases/latest"));
        Ok(self.latest.clone())
    }
    fn get(&self, url: &str, _: u64) -> Result<Vec<u8>, Error> {
        self.files
            .get(url)
            .cloned()
            .ok_or_else(|| Error::Download(format!("HTTP 404 {url}")))
    }
}

fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn release(archive: Vec<u8>) -> Net {
    let sums = format!(
        "{}  openrgb_hass_plugin-windows-x64.zip\n",
        hex(&Sha256::digest(&archive))
    );
    let base = format!("{BASE}/download/v1.2.3");
    Net {
        latest: format!("{BASE}/tag/v1.2.3"),
        files: HashMap::from([
            (format!("{base}/SHA256SUMS"), sums.into_bytes()),
            (
                format!("{base}/openrgb_hass_plugin-windows-x64.zip"),
                archive,
            ),
        ]),
    }
}

#[test]
fn installs_exactly_the_library() {
    let s = setup("ok", true, "[]");
    let net = release(zipped(&[
        ("../evil.dll", b"x"),
        ("other.dll", b"y"),
        (DLL, b"library"),
    ]));
    let done = install_with(&s.host, HASS, &net).unwrap();
    assert_eq!(done.version, "v1.2.3");
    assert!(!done.will_be_enabled, "the last plugin in the list is off");
    assert!(done.to_string().contains("restart OpenRGB, then enable"));
    assert_eq!(s.plugin_files(), [DLL]);
    assert_eq!(
        std::fs::read(s.dir.0.join("plugins").join(DLL)).unwrap(),
        b"library"
    );
    let checked = s.calls.checked.lock().unwrap();
    assert!(!checked[0].starts_with(&s.dir.0), "checked outside");
    assert!(!checked[0].parent().unwrap().exists(), "cleaned up");
    assert!(!s.dir.0.join("evil.dll").exists());
}

#[test]
fn never_replaces_a_file() {
    let s = setup("exists", true, "[]");
    let path = s.dir.0.join("plugins").join(DLL);
    std::fs::write(&path, b"mine").unwrap();
    let net = release(zipped(&[(DLL, b"new")]));
    assert!(matches!(
        install_with(&s.host, HASS, &net),
        Err(Error::AlreadyInstalled(_))
    ));
    // Also when it appears after the first look. What a cut off installation left is cleaned up.
    std::fs::write(path.with_extension("dll.part"), b"half").unwrap();
    assert!(matches!(
        place(&s.dir.0.join("plugins"), DLL, b"new"),
        Err(Error::AlreadyInstalled(_))
    ));
    assert_eq!(s.plugin_files(), [DLL]);
    assert_eq!(std::fs::read(&path).unwrap(), b"mine");
}

#[test]
fn refuses_what_does_not_check_out() {
    let good = || zipped(&[(DLL, b"library")]);
    let mut wrong_sum = release(good());
    for (url, data) in &mut wrong_sum.files {
        if url.contains("windows-x64") {
            data.push(0);
        }
    }
    let mut no_sum = release(good());
    for (url, data) in &mut no_sum.files {
        if url.ends_with("SHA256SUMS") {
            *data = b"abc  openrgb_hass_plugin-windows-x64.zip".to_vec();
        }
    }
    let mut elsewhere = release(good());
    elsewhere.latest = "https://github.com/someone/else/releases/tag/v1".into();
    let mut odd_tag = release(good());
    odd_tag.latest = format!("{BASE}/tag/v1/../../x");
    let missing = release(zipped(&[("sub/openrgb_hass_plugin.dll", b"library")]));

    let cases: [(&str, Net, Expected); 5] = [
        ("sum", wrong_sum, |e| matches!(e, Error::Checksum)),
        ("nosum", no_sum, |e| matches!(e, Error::Release(_))),
        ("repo", elsewhere, |e| matches!(e, Error::Address(_))),
        ("tag", odd_tag, |e| matches!(e, Error::Address(_))),
        ("missing", missing, |e| matches!(e, Error::Release(_))),
    ];
    for (name, net, expected) in cases {
        let s = setup(name, true, "[]");
        let error = install_with(&s.host, HASS, &net).unwrap_err();
        assert!(expected(&error), "{name}: {error}");
        assert_eq!(s.plugin_files(), [""; 0], "{name}");
    }

    let s = setup("api", false, "[]");
    let error = install_with(&s.host, HASS, &release(good())).unwrap_err();
    assert!(matches!(error, Error::Incompatible(_)));
    assert_eq!(s.plugin_files(), [""; 0]);
}

#[test]
fn only_a_click_gives_consent() {
    use crate::{Choice, Prompt, State, state};
    let s = setup("prompt", true, "[]");
    assert_eq!(state(&s.host, HASS), State::Missing);
    let event = |id: &str, event: &str| -> Event {
        serde_json::from_value(serde_json::json!({"id": id, "event": event})).unwrap()
    };
    let open = || Prompt::open(&s.host, HASS, "Why.");

    let mut p = open();
    assert!(p.answer(&s.host, &event("other", "clicked")).is_none());
    assert!(
        p.answer(&s.host, &event("sdk.install.HassPlugin.auto", "changed"))
            .is_none()
    );
    assert!(matches!(
        p.answer(&s.host, &event("sdk.install.HassPlugin.auto", "clicked")),
        Some(Choice::Automatic(Consent(HASS)))
    ));
    assert!(
        p.answer(&s.host, &event("sdk.install.HassPlugin", "closed"))
            .is_none(),
        "closing after the answer is not a second one"
    );
    assert!(matches!(
        open().answer(&s.host, &event("sdk.install.HassPlugin", "closed")),
        Some(Choice::No)
    ));
    assert!(matches!(
        open().answer(&s.host, &event("sdk.install.HassPlugin.manual", "clicked")),
        Some(Choice::Manual)
    ));
    assert_eq!(*s.calls.opened.lock().unwrap(), [format!("{BASE}/latest")]);

    std::fs::write(
        s.dir.0.join("plugins").join(format!(
            "{}openrgb_hass_plugin{}",
            std::env::consts::DLL_PREFIX,
            std::env::consts::DLL_SUFFIX
        )),
        b"",
    )
    .unwrap();
    assert_eq!(state(&s.host, HASS), State::Inactive);
    let running = setup("running", true, r#"["HassPlugin"]"#);
    assert_eq!(state(&running.host, HASS), State::Running);
}

/// Downloads every real release into a temporary folder: `cargo test -- --ignored live_`.
#[cfg(all(windows, target_arch = "x86_64"))]
#[test]
#[ignore = "needs the internet"]
fn live_every_release_installs() {
    for plugin in KnownPlugin::ALL {
        let s = setup(&format!("live-{plugin:?}"), true, "[]");
        let done = install_with(
            &s.host,
            plugin,
            &crate::fetch::Https::new(&AtomicBool::new(false)),
        )
        .unwrap_or_else(|e| panic!("{plugin:?}: {e}"));
        println!("{done} {:?}", s.plugin_files());
        assert_eq!(s.plugin_files(), [format!("{}.dll", plugin.stem())]);
    }
}
