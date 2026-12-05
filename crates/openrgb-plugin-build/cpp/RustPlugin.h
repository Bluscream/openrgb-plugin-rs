// SPDX-License-Identifier: GPL-2.0-or-later
//
// The OpenRGB-facing half of a Rust plugin: implements OpenRGBPluginInterface and forwards
// everything to the Rust side through openrgb_rs.h. Identical for every Rust plugin; the
// per-plugin metadata comes from the plugin.json that openrgb-plugin-build generates.
#pragma once

#include "OpenRGBPluginInterface.h"
#include "openrgb_rs.h"

#include <QObject>
#include <QPointer>

#include <cstdint>
#include <memory>
#include <mutex>
#include <string>
#include <unordered_map>

class FormWidget;

namespace orgb_rs
{
struct HostDevice;
}

class RustPlugin : public QObject, public OpenRGBPluginInterface
{
    Q_OBJECT
    Q_PLUGIN_METADATA(IID OpenRGBPluginInterface_IID FILE "plugin.json")
    Q_INTERFACES(OpenRGBPluginInterface)

public:
    RustPlugin();
    ~RustPlugin() override;

    RustPlugin(const RustPlugin&)            = delete;
    RustPlugin& operator=(const RustPlugin&) = delete;

    OpenRGBPluginInfo GetPluginInfo() override;
    unsigned int      GetPluginAPIVersion() override;
    void              Load(OpenRGBPluginAPIInterface* plugin_api_ptr) override;
    QWidget*          GetWidget() override;
    QMenu*            GetTrayMenu() override;
    void              Unload() override;
    void              OnProfileAboutToLoad() override;
    void              OnProfileLoad(nlohmann::json profile_data) override;
    nlohmann::json    OnProfileSave() override;
    unsigned char*    OnSDKCommand(unsigned int pkt_id, unsigned char* pkt_data, unsigned int* pkt_size) override;
    void              ProfileManagerUpdated(unsigned int update_reason) override;
    void              ResourceManagerUpdated(unsigned int update_reason) override;
    void              SettingsManagerUpdated(unsigned int update_reason) override;

    // Called by the OrgbHost trampolines (any thread).
    void        log(uint32_t level, const char* message);
    std::string settings();
    void        setSettings(const char* json);
    uint64_t    deviceCreate(const char* spec_json, uint64_t rust_id);
    void        deviceUpdate(uint64_t device, const char* spec_json);
    void        deviceRemove(uint64_t device);
    uint32_t    deviceGetColors(uint64_t device, uint32_t* out, uint32_t capacity);
    void        deviceSetColors(uint64_t device, const uint32_t* colors, uint32_t count);
    void        uiUpdate(const char* json);
    std::string controllersJson();
    void        controllerSetColors(uint64_t id, const uint32_t* colors, uint32_t count);

    void        deviceChanged(uint64_t rust_id);   // from OpenRGB's device callbacks

private:
    RGBControllerInterface* controllerFor(uint64_t device);
    RGBControllerInterface* liveController(uint64_t id);
    nlohmann::json          infoJson();

    void*                                                           rust_ = nullptr;
    OrgbHost                                                        host_{};
    OpenRGBPluginAPIInterface*                                      api_  = nullptr;
    std::string                                                     settingsKey_;
    std::mutex                                                      devicesMutex_;
    std::unordered_map<uint64_t, std::unique_ptr<orgb_rs::HostDevice>> devices_;
    uint64_t                                                        nextDevice_ = 1;
    QPointer<FormWidget>                                            widget_;
};
