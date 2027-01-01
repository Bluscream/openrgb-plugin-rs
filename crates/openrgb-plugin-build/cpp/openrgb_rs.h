// SPDX-License-Identifier: 0BSD
//
// C ABI between the C++ OpenRGB plugin shim and the Rust plugin (openrgb-plugin crate,
// src/ffi.rs mirrors this file). Structured data crosses as UTF-8 JSON strings.
//
// Strings returned by Rust are freed with orgb_rs_free_string; strings returned by the host
// are freed with OrgbHost.free_string. Every host function may be called from any thread.
#pragma once

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define ORGB_RS_ABI_VERSION 6

typedef struct OrgbHost
{
    uint32_t abi_version;
    void*    ctx;

    void     (*log)(void* ctx, uint32_t level, const char* message);
    void     (*free_string)(char* s);

    // Settings: JSON object stored under the plugin's key in OpenRGB.json.
    char*    (*get_settings)(void* ctx);                     // "{}" when nothing is stored
    void     (*set_settings)(void* ctx, const char* json);   // replaces and saves

    // Virtual devices. spec_json: see openrgb_plugin::DeviceSpec. Returns 0 on failure.
    uint64_t (*device_create)(void* ctx, const char* spec_json, uint64_t rust_id);
    void     (*device_update)(void* ctx, uint64_t device, const char* spec_json);
    void     (*device_remove)(void* ctx, uint64_t device);   // unregisters and frees, async
    uint32_t (*device_get_colors)(void* ctx, uint64_t device, uint32_t* out, uint32_t capacity);
    void     (*device_set_colors)(void* ctx, uint64_t device, const uint32_t* colors, uint32_t count);

    // Settings tab: partial update, see openrgb_plugin::ui::Update. Applied on the GUI thread.
    void     (*ui_update)(void* ctx, const char* json);

    // --- ABI 2: every device in OpenRGB (hardware and plugin devices) ---
    // JSON array, see openrgb_plugin::Controller (ABI 3 adds zones, segments, matrix maps,
    // modes and LED names). ids are only valid until the device list changes; stale ids are
    // ignored by every controller_* function.
    char*    (*controllers)(void* ctx);
    // Switches the device to its direct/custom mode and shows `colors` (one per LED).
    void     (*controller_set_colors)(void* ctx, uint64_t id, const uint32_t* colors, uint32_t count);

    // --- ABI 3 ---
    // Sets LEDs start..start+count (device-wide LED indices) without touching the mode or the
    // hardware; controller_update sends the colours to the device.
    void     (*controller_set_leds)(void* ctx, uint64_t id, uint32_t start, const uint32_t* colors, uint32_t count);
    void     (*controller_update)(void* ctx, uint64_t id);
    // Activates the first mode with this name; returns 1 when found.
    int32_t  (*controller_set_mode)(void* ctx, uint64_t id, const char* mode_name);
    uint32_t (*controller_get_colors)(void* ctx, uint64_t id, uint32_t* out, uint32_t capacity);

    char*    (*config_dir)(void* ctx);                       // OpenRGB's configuration directory
    char*    (*get_settings_key)(void* ctx, const char* key);   // any settings key, "{}" if unset
    char*    (*profile_list)(void* ctx);                     // JSON array of profile names
    int32_t  (*save_profile)(void* ctx, const char* name, const char* plugin_json);

    // Shows an RGBA8 image (width*height*4 bytes) in a canvas item. Copied; any thread.
    void     (*ui_image)(void* ctx, const char* id, uint32_t width, uint32_t height, const uint8_t* rgba);
    // Non-blocking top-level window with a form, see openrgb_plugin::ui::Window. Its inputs
    // report events like the tab's; closing it reports {"id": window id, "event": "closed"}.
    void     (*window_open)(void* ctx, const char* json);
    void     (*window_close)(void* ctx, const char* id);
    void     (*open_url)(void* ctx, const char* url);
    void     (*clipboard_set)(void* ctx, const char* text);
    // Modal file chooser, see openrgb_plugin::ui::FileDialog; NULL when cancelled.
    char*    (*file_dialog)(void* ctx, const char* json);

    // --- ABI 4: modes of virtual devices (index 0 is "Direct", then DeviceSpec.modes) ---
    uint32_t (*device_get_mode)(void* ctx, uint64_t device);
    // Like choosing the mode in OpenRGB: orgb_rs_device_mode_changed follows, from another thread.
    void     (*device_set_mode)(void* ctx, uint64_t device, uint32_t mode);

    // --- ABI 5 ---
    // Desktop notification, see openrgb_plugin::Notification. Returns 1 when queued for the GUI
    // thread (why it could not be shown after all is logged), 0 when there is no GUI or the
    // plugin is not loaded. Never blocks.
    int32_t  (*notify)(void* ctx, const char* json);

    // --- ABI 6: other Rust plugins, named by their settings key ---
    char*    (*plugins)(void* ctx);                          // JSON array of the loaded ones
    // Returns 1 when queued, 0 when `to` is not loaded. orgb_rs_message follows over there.
    int32_t  (*send_message)(void* ctx, const char* to, const char* topic, const char* json);
    // Why OpenRGB would refuse this plugin library, "" if it fits. Does not load it.
    char*    (*check_plugin_file)(void* ctx, const char* path);

    // The device-specific settings a controller offers, as its driver describes them (JSON
    // object), "null" for stale ids.
    char*    (*controller_configuration_schema)(void* ctx, uint64_t id);
} OrgbHost;

// Implemented by the Rust plugin.
void*    orgb_rs_new(void);
void     orgb_rs_free(void* plugin);
void     orgb_rs_free_string(char* s);
char*    orgb_rs_info(void* plugin);                          // PluginInfo JSON
void     orgb_rs_load(void* plugin, const OrgbHost* host);    // host stays valid until orgb_rs_free
void     orgb_rs_unload(void* plugin);
char*    orgb_rs_ui(void* plugin);                            // ui::Form JSON, or NULL for no tab
void     orgb_rs_ui_event(void* plugin, const char* event_json);
void     orgb_rs_device_changed(void* plugin, uint64_t rust_id);   // colours changed, any thread

// --- ABI 3 ---
void     orgb_rs_controllers_changed(void* plugin);           // device list or a device changed
void     orgb_rs_profile_about_to_load(void* plugin);
void     orgb_rs_profile_load(void* plugin, const char* json);
char*    orgb_rs_profile_save(void* plugin);                  // JSON ("null" for nothing)
// SDK network command; returns NULL for no reply, else a buffer freed with orgb_rs_free_bytes.
uint8_t* orgb_rs_sdk_command(void* plugin, uint32_t pkt_id, const uint8_t* data, uint32_t size, uint32_t* out_size);
void     orgb_rs_free_bytes(uint8_t* data, uint32_t size);
char*    orgb_rs_tray_menu(void* plugin);                     // ui::TrayMenu JSON, or NULL
void     orgb_rs_settings_changed(void* plugin);              // OpenRGB's settings were saved

// --- ABI 4 ---
void     orgb_rs_device_mode_changed(void* plugin, uint64_t rust_id);   // any thread

// --- ABI 6, GUI thread ---
void     orgb_rs_plugins_changed(void* plugin);               // a Rust plugin was loaded or unloaded
void     orgb_rs_message(void* plugin, const char* from, const char* topic, const char* json);

#ifdef __cplusplus
}
#endif
