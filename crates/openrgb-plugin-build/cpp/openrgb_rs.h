// SPDX-License-Identifier: GPL-2.0-or-later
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

#define ORGB_RS_ABI_VERSION 2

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
    // JSON array of {"id", "name", "vendor", "location", "serial", "type", "leds", "own"}.
    // ids are only valid until the device list changes; stale ids are ignored.
    char*    (*controllers)(void* ctx);
    // Switches the device to its direct/custom mode and shows `colors` (one per LED).
    void     (*controller_set_colors)(void* ctx, uint64_t id, const uint32_t* colors, uint32_t count);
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
void     orgb_rs_device_changed(void* plugin, uint64_t rust_id);   // colours/mode changed, any thread

#ifdef __cplusplus
}
#endif
