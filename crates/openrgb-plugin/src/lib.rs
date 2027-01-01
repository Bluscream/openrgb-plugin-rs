//! Write [OpenRGB](https://openrgb.org) plugins in safe Rust.
//!
//! OpenRGB loads plugins as Qt plugins, which Rust cannot produce on its own. This crate pairs
//! with `openrgb-plugin-build`, which compiles a small, fixed C++ shim into your plugin from
//! your `build.rs`. The shim implements OpenRGB's plugin interface and forwards everything to
//! your [`Plugin`] implementation over a C ABI; you write no C++ and no `unsafe`.
//!
//! What a plugin can do:
//! - add virtual devices to OpenRGB and hear about colour changes ([`Host::create_device`]),
//! - store settings in OpenRGB's settings file ([`Host::settings`]),
//! - log to OpenRGB's log ([`Host::log`]),
//! - show a settings tab described declaratively ([`ui::Form`]),
//! - show desktop notifications ([`Host::notify`]).
//!
//! ```ignore
//! use openrgb_plugin::{export_plugin, Host, LogLevel, Plugin, PluginInfo};
//!
//! #[derive(Default)]
//! struct Hello;
//!
//! impl Plugin for Hello {
//!     fn info(&self) -> PluginInfo {
//!         PluginInfo::new("HelloPlugin", "Hello")
//!     }
//!     fn load(&self, host: Host) {
//!         host.log(LogLevel::Info, "hello from Rust");
//!     }
//! }
//!
//! export_plugin!(Hello::default());
//! ```
//!
//! The plugin crate is a `cdylib`, depends on this crate and calls
//! `openrgb_plugin_build::PluginBuild` from its `build.rs`. This crate's C exports need that
//! shim to link, so it has no test target of its own; the API is tested in
//! `openrgb-plugin-core`.

pub use openrgb_plugin_core::*;

#[doc(hidden)]
pub mod ffi;

/// Exports a [`Plugin`] from a `cdylib` crate: `export_plugin!(MyPlugin::new());`
///
/// The expression is evaluated once, when OpenRGB instantiates the plugin.
#[macro_export]
macro_rules! export_plugin {
    ($ctor:expr) => {
        // The C ABI glue looks this symbol up by name; no unsafe code runs here.
        #[allow(unsafe_code)]
        #[unsafe(no_mangle)]
        fn __openrgb_plugin_create() -> ::std::boxed::Box<dyn $crate::Plugin> {
            ::std::boxed::Box::new($ctor)
        }
    };
}
