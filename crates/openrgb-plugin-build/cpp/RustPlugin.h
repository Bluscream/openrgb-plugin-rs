// SPDX-License-Identifier: 0BSD
//
// The OpenRGB-facing half of a Rust plugin: implements OpenRGBPluginInterface and forwards
// everything to the Rust side through openrgb_rs.h. Identical for every Rust plugin; the
// per-plugin metadata comes from the plugin.json that openrgb-plugin-build generates.
//
// RustPlugin.cpp: plugin interface, settings, virtual devices; RustHost.cpp: OpenRGB's devices,
// windows, dialogs and the other ABI 3 host functions; RustNotify.cpp: notifications;
// RustMessages.cpp: messages between plugins.
#pragma once

#include "OpenRGBPluginInterface.h"
#include "openrgb_rs.h"

#include <QDialog>
#include <QImage>
#include <QObject>
#include <QPointer>
#include <QScrollArea>
#include <QStringList>

#include <atomic>
#include <cstdint>
#include <functional>
#include <map>
#include <memory>
#include <mutex>
#include <set>
#include <string>
#include <unordered_map>
#include <vector>

class FormWidget;
class RustPlugin;

namespace orgb_rs
{
// One virtual device. object_ptr of its RGBController_Setup, so OpenRGB's callbacks find
// their way back to the plugin and the Rust-side id. owner is cleared when the plugin unloads.
struct HostDevice
{
    std::atomic<RustPlugin*> owner      = nullptr;
    uint64_t                 rust_id    = 0;
    RGBControllerInterface*  controller = nullptr;
};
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
    uint32_t    deviceGetMode(uint64_t device);
    void        deviceSetMode(uint64_t device, uint32_t mode);
    void        uiUpdate(const char* json);
    std::string controllersJson();
    void        controllerSetColors(uint64_t id, const uint32_t* colors, uint32_t count);
    void        controllerSetLeds(uint64_t id, uint32_t start, const uint32_t* colors, uint32_t count);
    void        controllerUpdate(uint64_t id);
    bool        controllerSetMode(uint64_t id, const char* name);
    uint32_t    controllerGetColors(uint64_t id, uint32_t* out, uint32_t capacity);
    std::string configDir();
    std::string settingsKey(const char* key);
    std::string profileList();
    bool        saveProfile(const char* name, const char* json);
    void        uiImage(const char* id, uint32_t width, uint32_t height, const uint8_t* rgba);
    void        windowOpen(const char* json);
    void        windowClose(const char* id);
    void        openUrl(const char* url);
    void        clipboardSet(const char* text);
    char*       fileDialog(const char* json);
    bool        notify(const char* json);
    std::string pluginsJson();
    std::string checkPluginFile(const char* path);
    std::string controllerConfigurationSchema(uint64_t id);
    bool        sendMessage(const char* to, const char* topic, const char* json);

    void        deviceChanged(uint64_t rust_id);   // from OpenRGB's device callbacks
    void        deviceModeChanged(uint64_t rust_id);
    void        controllersChanged();               // queued to the GUI thread

public slots:
    // Called by other plugins by name (RustMessages.cpp): part of the contract between SDK
    // versions, do not rename or change the parameters. GUI thread.
    void orgbRsPluginsChanged(const QStringList& keys);
    void orgbRsMessage(const QString& from, const QString& topic, const QByteArray& json);

private:
    void                    announce(bool present);
    RGBControllerInterface* controllerFor(uint64_t device);
    RGBControllerInterface* liveController(uint64_t id);
    nlohmann::json          infoJson();
    void                    sendEvent(const std::string& json);
    void                    watchControllers();
    void                    forgetControllers();
    void                    runOnGui(std::function<void()> fn, bool wait);
    void                    showNotification(const std::string& title, const std::string& text, const std::string& severity);
    void                    retireDevice(std::unique_ptr<orgb_rs::HostDevice> dev);

    static void             controllerCallback(void* self, unsigned int reason, void* controller);

    void*                                                              rust_ = nullptr;
    OrgbHost                                                           host_{};
    OpenRGBPluginAPIInterface*                                         api_  = nullptr;
    std::string                                                        settingsKey_;
    std::string                                                        pluginName_;
    std::mutex                                                         pluginsMutex_;
    /// Settings keys of the loaded Rust plugins, this one included
    std::vector<std::string>                                           plugins_;
    bool                                                               liveEvents_ = false;
    /// Between Load() and Unload()
    std::atomic<bool>                                                  loaded_     = false;
    std::mutex                                                         devicesMutex_;
    std::unordered_map<uint64_t, std::unique_ptr<orgb_rs::HostDevice>> devices_;
    /// Devices the Rust side dropped during Unload(); Unload() retires them on its own thread
    std::vector<std::unique_ptr<orgb_rs::HostDevice>>                  unloadedDevices_;
    std::atomic<bool>                                                  unloading_  = false;
    uint64_t                                                           nextDevice_ = 1;
    struct Window
    {
        QPointer<QDialog>    dialog;
        QPointer<FormWidget> form;
    };

    QPointer<FormWidget>                                               widget_;
    /// The tab OpenRGB shows: a scroll area around `widget_`
    QPointer<QScrollArea>                                              page_;
    std::map<std::string, Window>                                      windows_;   // GUI thread only
    std::mutex                                                         watchedMutex_;
    std::set<RGBControllerInterface*>                                  watched_;
};
