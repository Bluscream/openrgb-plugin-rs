//! Draws a plugin's tab into a PNG, without OpenRGB and without a window:
//!
//! ```sh
//! cargo run -p openrgb-plugin-shim-tests --example render_tab -- plugin.dll demo.json tab.png [width height]
//! ```
//!
//! `demo.json`: `{"settings": {"<settings key>": {…}}, "devices": [{"name": "…", "location": "…",
//! "schema": {…}}]}`. The plugin really runs, so give it settings that reach nothing real. Needs
//! Qt's `bin` on `PATH` and, for the style OpenRGB has, `QT_PLUGIN_PATH` set to Qt's `plugins`.

use openrgb_shim_test_plugin as _; // links the C++ part
use std::ffi::{CString, c_char, c_int};

#[allow(unsafe_code)] // see the call
unsafe extern "C" {
    fn shim_render_tab(
        plugin: *const c_char,
        demo: *const c_char,
        png: *const c_char,
        width: c_int,
        height: c_int,
        wait_ms: c_int,
    ) -> c_int;
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [plugin, demo, png, size @ ..] = args.as_slice() else {
        return Err("usage: render_tab <plugin> <demo.json> <out.png> [width height]".into());
    };
    let size = |i: usize, default: c_int| size.get(i).map_or(Ok(default), |s| s.parse());
    let (width, height) = (size(0, 1360)?, size(1, 780)?);
    let plugin = CString::new(std::path::absolute(plugin)?.to_string_lossy().into_owned())?;
    let demo = CString::new(std::fs::read_to_string(demo)?)?;
    let png = CString::new(png.as_str())?;
    // SAFETY: NUL-terminated strings that outlive the call; it runs once, on the main thread.
    #[allow(unsafe_code)]
    let failed = unsafe {
        shim_render_tab(
            plugin.as_ptr(),
            demo.as_ptr(),
            png.as_ptr(),
            width,
            height,
            2500,
        )
    };
    if failed == 0 {
        Ok(())
    } else {
        Err("the tab could not be drawn".into())
    }
}
