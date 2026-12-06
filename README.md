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
(every SDK feature); start your own from [openrgb-plugin-template-rs](https://github.com/Bluscream/openrgb-plugin-template-rs).
- **`openrgb-plugin-build`**: called from your `build.rs`. Generates the plugin metadata, runs
  Qt's `moc` and compiles a small, fixed C++ shim into your plugin. The shim implements OpenRGB's
  plugin interface and forwards everything to Rust over a small C ABI (`cpp/openrgb_rs.h`),
  with structured data as JSON.
- **`openrgb-plugin-core`**: the API without the C glue, so it can be unit-tested.

You write no C++, no `unsafe` and no Qt code. The settings tab is described in Rust
(`ui::Form`) and drawn with Qt widgets by the shim.

What a plugin can do (C ABI 3):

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
  notifications.

> [!NOTE]
> This project was written largely by AI coding agents (Anthropic's Claude) under the maintainer's direction and review. It is tested (see the test sections), but expect rough edges; issues and reports are welcome.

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
openrgb-plugin = { git = "https://github.com/Bluscream/openrgb-plugin-rs", tag = "v0.2.1" }

[build-dependencies]
openrgb-plugin-build = { git = "https://github.com/Bluscream/openrgb-plugin-rs", tag = "v0.2.1" }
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

## How it fits together

| Piece | Role |
|---|---|
| `cpp/RustPlugin.{h,cpp}` | The Qt plugin class OpenRGB loads; turns device descriptions into OpenRGB virtual devices (plugin API 5) and routes their colour callbacks to Rust |
| `cpp/FormWidget.{h,cpp}` | Draws the settings tab from JSON, sends input back as JSON events |
| `cpp/openrgb_rs.h` | The C ABI (version-checked at load) |
| `openrgb-plugin/src/ffi.rs` | The only `unsafe` code: implements that ABI, catches panics so a bug in a plugin cannot take OpenRGB down, and re-exports the Qt entry points (a Rust `cdylib` would otherwise hide them on Linux) |
| `vendor/openrgb` | OpenRGB 1.1 plugin headers and nlohmann/json, so no OpenRGB checkout is needed |

Devices added by plugins are not served by OpenRGB's SDK server (an OpenRGB design decision), so SDK
clients do not see them; profiles and the Effects plugin do.

## Status

Tested on Windows with OpenRGB 1.1+ (Qt 6.8.3, MSVC): plugin loads, settings persist, a virtual
device appears, colour changes made in OpenRGB reach the Rust handler, and the tab updates from a
background thread. Linux is designed for (symbol re-export, `-fPIC` via `cc`) but not tested yet.

## License

The source in this repository is [0BSD](LICENSE) (use it for anything, no attribution needed), except the vendored third-party headers in `crates/openrgb-plugin-build/vendor/openrgb`, which keep their own licences ([list](crates/openrgb-plugin-build/vendor/openrgb/README.md)): OpenRGB's plugin interface headers (GPL-2.0-or-later) and nlohmann/json (MIT).

Built plugins are a different matter: the DLL / .so links OpenRGB's GPL-2.0-or-later plugin interface (vendored here) and Qt (LGPL-3.0), and is loaded into OpenRGB (GPL-2.0-or-later). Whoever distributes a built plugin should treat the binary as GPL-2.0-or-later and comply with the Qt licence. This is a summary, not legal advice.
