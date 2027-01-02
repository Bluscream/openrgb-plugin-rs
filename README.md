<p align="center"><img src="docs/banner.png" alt="openrgb-plugin-rs" width="100%"></p>

<p align="center">
  <a href="https://github.com/Bluscream/openrgb-plugin-rs/releases/latest"><img src="https://img.shields.io/github/v/release/Bluscream/openrgb-plugin-rs" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/Bluscream/openrgb-plugin-rs" alt="Licence"></a>
  <a href="https://github.com/Bluscream/openrgb-plugin-rs/commits/main"><img src="https://img.shields.io/github/last-commit/Bluscream/openrgb-plugin-rs" alt="Last commit"></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/Rust-2024_edition-CE422B?logo=rust" alt="Rust"></a>
  <a href="https://openrgb.org"><img src="https://img.shields.io/badge/OpenRGB_plugin_API-5-5B2C83" alt="OpenRGB plugin API 5"></a>
  <a href="#building"><img src="https://img.shields.io/badge/docs-cargo_doc-blue" alt="Docs: cargo doc"></a>
</p>

# openrgb-plugin-rs

Write [OpenRGB](https://openrgb.org) plugins in safe Rust.

OpenRGB loads plugins as **Qt plugins**: a `QObject` implementing a C++ interface, with Qt's
moc-generated metadata. Rust cannot produce that on its own, and there are no maintained Rust
bindings for it. This workspace solves it once:

- **`openrgb-plugin`**: what your plugin depends on. A [`Plugin`] trait, a `Host` handle (log,
  settings, virtual devices, settings tab, listing and painting every OpenRGB device with
  `controllers()` / `paint_controller()`) and `export_plugin!`.

Plugins built with it: [openrgb-hass-plugin-rs](https://github.com/Bluscream/openrgb-hass-plugin-rs)
(Home Assistant lights), [openrgb-esphome-plugin-rs](https://github.com/Bluscream/openrgb-esphome-plugin-rs)
(ESPHome RGB lights over the native API), [openrgb-mass-plugin-rs](https://github.com/Bluscream/openrgb-mass-plugin-rs)
(Music Assistant album-art colours), [openrgb-effects-plugin-rs](https://github.com/Bluscream/openrgb-effects-plugin-rs)
(the OpenRGB Effects plugin rebuilt in Rust), [openrgb-kitchen-sink-plugin-rs](https://github.com/Bluscream/openrgb-kitchen-sink-plugin-rs)
(every SDK feature), [openrgb-artnet-plugin-rs](https://github.com/Bluscream/openrgb-artnet-plugin-rs)
(DMX in and out over Art-Net and sACN); start your own from [openrgb-plugin-template-rs](https://github.com/Bluscream/openrgb-plugin-template-rs).
- **`openrgb-plugin-build`**: called from your `build.rs`. Generates the plugin metadata, runs
  Qt's `moc` and compiles a small, fixed C++ shim into your plugin. The shim implements OpenRGB's
  plugin interface and forwards everything to Rust over a small C ABI (`cpp/openrgb_rs.h`),
  with structured data as JSON.
- **`openrgb-plugin-core`**: the API without the C glue, so it can be unit-tested.
- **`openrgb-plugin-install`** (optional): offers the user to install a sister plugin.

You write no C++, no `unsafe` and no Qt code. The settings tab is described in Rust
(`ui::Form`) and drawn with Qt widgets by the shim.

What a plugin can do (C ABI 6):

- **Devices**: add virtual devices; list every OpenRGB controller with its zones, segments,
  matrix maps, modes and LED names; write single LEDs, update, switch modes, read colours back;
  get told when controllers are added, removed, hidden or changed.
- **UI**: a settings tab built from labels, buttons, inputs, checkboxes, sliders, float spin
  boxes, combos, colour buttons and colour lists, text areas with syntax highlighting, tab
  widgets (any side, widgets in tab headers), searchable menus, image canvases with mouse input,
  lists, toggles, tool buttons and range sliders; live "changed" events and updates by item id;
  extra windows; file dialogs, clipboard, URLs; item ids double as UI Automation ids.
- **OpenRGB integration**: plugin data in profiles (save / about-to-load / load hooks), SDK
  network commands, tray menu entries, settings keys and the config folder, settings-changed
  events.
- **Desktop notifications**: `host.notify(…)`, see [below](#notifications).

> [!NOTE]
> This project was written largely by AI coding agents (Anthropic's Claude) under the maintainer's direction and review. It has automated tests, but expect rough edges; issues and reports are welcome.

## Example

```rust
use openrgb_plugin::{export_plugin, Color, DeviceHandler, DeviceSpec, DeviceType, Host, LogLevel,
                     Plugin, PluginInfo, ZoneSpec};
use std::sync::{Arc, Mutex};

struct Printer(Host);
impl DeviceHandler for Printer {
    fn on_colors(&self, colors: &[Color]) {
        self.0.log(LogLevel::Debug, format!("strip now shows {colors:?}"));
    }
}

#[derive(Default)]
struct Hello(Mutex<Option<openrgb_plugin::Device>>);

impl Plugin for Hello {
    fn info(&self) -> PluginInfo {
        PluginInfo::new("HelloRustPlugin", "Hello (Rust)")
    }
    fn load(&self, host: Host) {
        let spec = DeviceSpec {
            name: "Rust strip".into(),
            serial: "rust-strip".into(),
            device_type: DeviceType::Ledstrip,
            zones: vec![ZoneSpec::linear("Strip", 8)],
            ..DeviceSpec::default()
        };
        if let Ok(device) = host.create_device(&spec, Arc::new(Printer(host.clone()))) {
            *self.0.lock().unwrap() = Some(device); // dropped device = removed from OpenRGB
        }
    }
    fn unload(&self) {
        self.0.lock().unwrap().take();
    }
}

export_plugin!(Hello::default());
```

```toml
# Cargo.toml
[lib]
crate-type = ["cdylib"]

[dependencies]
openrgb-plugin = { git = "https://github.com/Bluscream/openrgb-plugin-rs", tag = "v0.5.0" }

[build-dependencies]
openrgb-plugin-build = { git = "https://github.com/Bluscream/openrgb-plugin-rs", tag = "v0.5.0" }
```

The tag is the [latest release](https://github.com/Bluscream/openrgb-plugin-rs/releases/latest);
drop it to follow `main`.

```rust
// build.rs
fn main() -> Result<(), openrgb_plugin_build::Error> {
    openrgb_plugin_build::PluginBuild::new("org.example.hello-rust", "Hello (Rust)").build()
}
```

A complete plugin with a settings tab is in [`examples/hello-plugin`](examples/hello-plugin).

## Notifications

```rust
use openrgb_plugin::Notification;

let message = Notification::warning("My plugin", "The bridge is not reachable.");
if let Err(why) = host.notify(&message) {
    host.log(LogLevel::Info, format!("[My plugin] Not notified: {why}"));
}
```

Optional: nothing is sent unless the plugin asks for it. `Notification::info`, `warning` and
`error` choose the severity; an empty title becomes the plugin's name.

- Any thread may call it, and it returns at once. `Ok` means the notification was queued, not that
  the user saw it: the desktop may hide it ("do not disturb").
- It uses the tray icon OpenRGB already has. Without a visible one it is not shown, and OpenRGB's
  log says why.
- At most three are sent at once, then one every 20 seconds per plugin. More are refused with
  `NotifyError::TooMany` and one log line per series.
- Refused while the plugin is unloaded or OpenRGB quits, also from threads that are still running.
- Plain text; titles over 63 and texts over 255 UTF-16 units are shortened (the limits on Windows).
- On Windows an info notification shows the plugin's icon from `PluginInfo::icon_png`. Clicks are
  not reported, and the desktop names OpenRGB as the sender: say in the title which plugin it is.
- On Linux the tray icon also asks for attention for 10 seconds, info notifications have low
  urgency, and trays without markup support show `<`, `>` and `&` in the text as HTML entities.
- Users turn them off in the desktop's notification settings, for OpenRGB as a whole.

## Messages between plugins

Rust plugins in the same OpenRGB can talk to each other. They are named by their settings key:

```rust
if host.plugins().iter().any(|key| key == "HassPlugin") {
    let _ = host.send_message("HassPlugin", "battery", &serde_json::json!({"level": 42}));
}
```

The other side implements `Plugin::on_message(from, topic, data)`. `Plugin::on_plugins_changed` tells
when one is loaded or unloaded. Both plugins need SDK 0.5 or later; they may use different versions.
Check what you receive, as the sender may be older or newer.

## Installing a sister plugin

If your plugin works together with another one of ours, the optional crate `openrgb-plugin-install`
can offer to install it. Plugins that don't use the crate don't carry its download code.

- `state(host, KnownPlugin::HomeAssistant)` tells whether it is running, disabled, installed but not
  reachable, or missing.
- `Prompt::open` asks the user: install automatically, open the release page, or no.
- `install(host, consent, &cancel)` needs the `Consent` that only the click on "Install automatically" gives.
  It blocks, so call it on a thread of its own; `Plugin::unload` has to set `cancel` and join that thread.

What it does and does not do:

- Only the plugins listed in `KnownPlugin`, only from their GitHub release pages, only over https.
- The download has to match the release's `SHA256SUMS`. They come from the same page, so this catches
  broken downloads, not someone who can publish releases there.
- The library's metadata is read without loading it: it has to be an OpenRGB plugin for this
  OpenRGB's plugin API and Qt version.
- It never replaces a file, so it does not update plugins. OpenRGB has to be restarted afterwards.
- Windows x64 only, as there are no other builds; elsewhere it says so and the release page is left.

See the crate's documentation for a complete example.

## Building

- Rust 1.88+ (edition 2024).
- **Qt 6 matching your OpenRGB build**, found via the `QMAKE` environment variable (or `qmake` on
  `PATH`). A plugin built against a different Qt version or compiler will not load. Official
  OpenRGB 1.1 for Windows uses Qt 6.8.3 with MSVC: install `win64_msvc2022_64` for 6.8.3 (e.g. with
  `aqtinstall`) and build with the MSVC Rust toolchain.
- A C++17 compiler (MSVC, GCC or Clang), found by the `cc` crate.

```sh
QMAKE=/path/to/Qt/6.8.3/<kit>/bin/qmake cargo build --release -p hello-plugin
```

Copy the resulting library (`openrgb_hello_rust.dll` / `libopenrgb_hello_rust.so`) into OpenRGB's
plugin folder (`%APPDATA%\OpenRGB\plugins` or `~/.config/OpenRGB/plugins`).

Gate: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --all-features`
(pedantic, warnings are findings), `cargo test --workspace`, `cargo doc --workspace --no-deps`.

## Testing

`cargo test --workspace` (needs Qt like a build) runs, besides the unit tests:

- **Shim tests** (`crates/openrgb-plugin-shim-tests`): a test plugin built like any plugin is
  loaded through `QPluginLoader`, as OpenRGB loads plugins, into a C++ harness with a fake OpenRGB
  (Qt's `offscreen` platform, no display). The fake models OpenRGB's device pages and its two
  teardown orders, disabling a plugin while running and quitting, and reports any device page that
  outlives its controller (the 0.2.4 crash on quit) and a missing settings-tab widget (the crash
  at load for plugins without a form). The fakes of OpenRGB's interfaces are generated from
  `vendor/openrgb` at build time. Notifications go through a real `QSystemTrayIcon` to a fake
  desktop tray that records them, which needs Qt's private headers (part of Qt's own and `aqt`
  installs; distributions package them separately).
- **End-to-end** (opt-in): the same plugin in a real OpenRGB, which must quit cleanly while the
  plugin has devices. It uses a temporary configuration, no hardware detection and its own SDK
  port, so a running OpenRGB is not affected; Unix only, needs a display (or `xvfb-run`):

  ```sh
  OPENRGB_BIN=/path/to/OpenRGB.AppImage cargo test -p openrgb-plugin-shim-tests --test openrgb_quit -- --ignored
  ```

## How it fits together

| Piece | Role |
|---|---|
| `cpp/RustPlugin.{h,cpp}` | The Qt plugin class OpenRGB loads; turns device descriptions into OpenRGB virtual devices (plugin API 5) and routes their colour callbacks to Rust |
| `cpp/RustMessages.cpp` | Lets Rust plugins find and call each other through Qt |
| `cpp/RustNotify.cpp` | Shows notifications through OpenRGB's tray icon |
| `cpp/FormWidget.{h,cpp}` | Draws the settings tab from JSON, sends input back as JSON events |
| `cpp/openrgb_rs.h` | The C ABI (version-checked at load) |
| `openrgb-plugin/src/ffi.rs` | The only `unsafe` code of the library crates: implements that ABI, catches panics so a bug in a plugin cannot take OpenRGB down, and re-exports the Qt entry points (a Rust `cdylib` would otherwise hide them on Linux) |
| `vendor/openrgb` | OpenRGB 1.1 plugin headers and nlohmann/json, so no OpenRGB checkout is needed |

Devices added by plugins are not served by OpenRGB's SDK server (an OpenRGB design decision), so SDK
clients do not see them; profiles and the Effects plugin do.

## Status

Tested on Windows with OpenRGB 1.1+ (Qt 6.8.3, MSVC): plugin loads, settings persist, a virtual
device appears, colour changes made in OpenRGB reach the Rust handler, and the tab updates from a
background thread. Linux (OpenRGB 1.1 AppImage, Qt 6.8.2, GCC) is tested too: the plugins built
with the SDK load, show their tabs and quit cleanly. The shim tests pass on Windows; on Linux they
passed up to 0.3.0. Notifications are new in 0.4.0 and not tried on Linux yet.

## Logos and trademarks

The banner (`docs/banner.png`, regenerated by `tools/banner/make-banner.ps1`) uses `docs/icon.png`, copied from [openrgb-plugin-template-rs](https://github.com/Bluscream/openrgb-plugin-template-rs), which combines:

- The OpenRGB logo (256 px image of `qt/OpenRGB.ico` from [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB), GPL-2.0), unmodified apart from scaling. It belongs to the OpenRGB project and is used here only to identify what the SDK is for.
- The [Rust logo](https://github.com/rust-lang/rust-artwork/tree/master/logo) by the Rust Foundation, licensed [CC-BY 4.0](https://creativecommons.org/licenses/by/4.0/); changed: recoloured to Rust orange (#CE422B), rotated and scaled. Rust and the Rust logo are trademarks of the Rust Foundation; this project is not official or endorsed by the Rust Project.

## License

The source in this repository is [0BSD](LICENSE) (use it for anything, no attribution needed), except the vendored third-party headers in `crates/openrgb-plugin-build/vendor/openrgb`, which keep their own licences ([list](crates/openrgb-plugin-build/vendor/openrgb/README.md)): OpenRGB's plugin interface headers (GPL-2.0-or-later) and nlohmann/json (MIT).

Built plugins are a different matter: the DLL / .so links OpenRGB's GPL-2.0-or-later plugin interface (vendored here) and Qt (LGPL-3.0), and is loaded into OpenRGB (GPL-2.0-or-later). Whoever distributes a built plugin should treat the binary as GPL-2.0-or-later and comply with the Qt licence. This is a summary, not legal advice.
