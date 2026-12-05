//! Compiles the OpenRGB plugin shim (needs Qt; set QMAKE).

fn main() -> Result<(), openrgb_plugin_build::Error> {
    openrgb_plugin_build::PluginBuild::new("org.bluscream.openrgb-hello-rust", "Hello (Rust)")
        .url("https://github.com/Bluscream/openrgb-plugin-rs")
        .build()
}
