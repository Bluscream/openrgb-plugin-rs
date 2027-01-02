// SPDX-License-Identifier: 0BSD
#include "RustPlugin.h"

#include "FormWidget.h"

#include <QLabel>
#include <QMenu>
#include <QMetaObject>
#include <QThread>

#include <algorithm>
#include <thread>
#include <utility>

namespace orgb_rs
{

namespace
{

void onDeviceChanged(void* self)
{
    auto* dev = static_cast<HostDevice*>(self);
    if(RustPlugin* owner = dev->owner.load())
    {
        owner->deviceChanged(dev->rust_id);
    }
}
void onZoneChanged(void* self, int) { onDeviceChanged(self); }
void onModeChanged(void* self)
{
    auto* dev = static_cast<HostDevice*>(self);
    if(RustPlugin* owner = dev->owner.load())
    {
        owner->deviceModeChanged(dev->rust_id);
    }
}

zone_type zoneType(const std::string& name)
{
    if(name == "linear") return ZONE_TYPE_LINEAR;
    if(name == "matrix") return ZONE_TYPE_MATRIX;
    return ZONE_TYPE_SINGLE;
}

}

// Device type names shared with RustHost.cpp's controller list.
const std::unordered_map<std::string, device_type>& deviceTypes()
{
    static const std::unordered_map<std::string, device_type> types = {
        {"motherboard", DEVICE_TYPE_MOTHERBOARD}, {"dram", DEVICE_TYPE_DRAM},
        {"gpu", DEVICE_TYPE_GPU},                 {"cooler", DEVICE_TYPE_COOLER},
        {"ledstrip", DEVICE_TYPE_LEDSTRIP},       {"keyboard", DEVICE_TYPE_KEYBOARD},
        {"mouse", DEVICE_TYPE_MOUSE},             {"mousemat", DEVICE_TYPE_MOUSEMAT},
        {"headset", DEVICE_TYPE_HEADSET},         {"headset_stand", DEVICE_TYPE_HEADSET_STAND},
        {"gamepad", DEVICE_TYPE_GAMEPAD},         {"light", DEVICE_TYPE_LIGHT},
        {"speaker", DEVICE_TYPE_SPEAKER},         {"virtual", DEVICE_TYPE_VIRTUAL},
        {"storage", DEVICE_TYPE_STORAGE},         {"case", DEVICE_TYPE_CASE},
        {"microphone", DEVICE_TYPE_MICROPHONE},   {"accessory", DEVICE_TYPE_ACCESSORY},
        {"keypad", DEVICE_TYPE_KEYPAD},           {"laptop", DEVICE_TYPE_LAPTOP},
        {"monitor", DEVICE_TYPE_MONITOR},
    };
    return types;
}

namespace
{

// DeviceSpec JSON (see openrgb_plugin::DeviceSpec) -> RGBController_Setup.
void fillSetup(RGBController_Setup& setup, const nlohmann::json& spec, HostDevice* dev)
{
    const auto str = [&](const char* key) { return spec.value(key, std::string()); };
    setup.name        = str("name");
    setup.vendor      = str("vendor");
    setup.description = str("description");
    setup.version     = str("version");
    setup.serial      = str("serial");
    setup.location    = str("location");
    const auto type   = deviceTypes().find(str("device_type"));
    setup.type        = type == deviceTypes().end() ? DEVICE_TYPE_UNKNOWN : type->second;
    setup.flags       = CONTROLLER_FLAG_VIRTUAL;

    mode direct;
    direct.name       = "Direct";
    direct.flags      = MODE_FLAG_HAS_PER_LED_COLOR;
    direct.color_mode = MODE_COLORS_PER_LED;
    setup.modes       = {direct};
    for(const auto& name : spec.value("modes", std::vector<std::string>()))
    {
        mode extra;
        extra.name       = name;
        extra.flags      = 0;
        extra.color_mode = MODE_COLORS_NONE;
        setup.modes.push_back(extra);
    }
    const auto active = spec.value("active_mode", 0U);
    setup.active_mode = active < setup.modes.size() ? static_cast<int>(active) : 0;

    for(const auto& z : spec.value("zones", nlohmann::json::array()))
    {
        zone zn;
        zn.name       = z.value("name", std::string("Zone"));
        zn.type       = zoneType(z.value("kind", std::string("single")));
        zn.leds_count = z.value("leds", 1U);
        zn.leds_min   = zn.leds_count;
        zn.leds_max   = zn.leds_count;
        if(z.contains("matrix"))
        {
            const auto& m = z["matrix"];
            std::vector<unsigned int> map = m.value("map", std::vector<unsigned int>());
            zn.matrix_map.Set(m.value("height", 0U), m.value("width", 0U), map.data());
        }
        setup.zones.push_back(zn);

        const auto names = z.value("led_names", std::vector<std::string>());
        for(unsigned int i = 0; i < zn.leds_count; i++)
        {
            led l;
            l.name = i < names.size() ? names[i] : zn.name + " LED " + std::to_string(i + 1);
            setup.leds.push_back(l);
        }
    }

    setup.object_ptr            = dev;
    setup.DeviceUpdateLEDs      = &onDeviceChanged;
    setup.DeviceUpdateZoneLEDs  = &onZoneChanged;
    setup.DeviceUpdateSingleLED = &onZoneChanged;
    setup.DeviceUpdateMode      = &onModeChanged;
}

}
}

using namespace orgb_rs;

namespace
{
// OrgbHost trampolines: ctx is the RustPlugin.
RustPlugin* self(void* ctx) { return static_cast<RustPlugin*>(ctx); }

char* copyString(const std::string& s)
{
    char* out = new char[s.size() + 1];
    std::copy(s.begin(), s.end(), out);
    out[s.size()] = '\0';
    return out;
}
}

namespace
{
void discard(int) {}
void discard(char* s) { delete[] s; }

// An exception must not unwind into Rust: that would end OpenRGB. Returns the fallback instead.
template<typename T, typename Call>
T guarded(T fallback, Call call)
{
    try
    {
        T result = call();
        discard(fallback);
        return result;
    }
    catch(...)
    {
        return fallback;
    }
}
}

RustPlugin::RustPlugin()
{
    rust_ = orgb_rs_new();

    host_.abi_version       = ORGB_RS_ABI_VERSION;
    host_.ctx               = this;
    host_.log               = [](void* c, uint32_t level, const char* m) { self(c)->log(level, m); };
    host_.free_string       = [](char* s) { delete[] s; };
    host_.get_settings      = [](void* c) { return copyString(self(c)->settings()); };
    host_.set_settings      = [](void* c, const char* j) { self(c)->setSettings(j); };
    host_.device_create     = [](void* c, const char* s, uint64_t id) { return self(c)->deviceCreate(s, id); };
    host_.device_update     = [](void* c, uint64_t d, const char* s) { self(c)->deviceUpdate(d, s); };
    host_.device_remove     = [](void* c, uint64_t d) { self(c)->deviceRemove(d); };
    host_.device_get_colors = [](void* c, uint64_t d, uint32_t* o, uint32_t n) { return self(c)->deviceGetColors(d, o, n); };
    host_.device_set_colors = [](void* c, uint64_t d, const uint32_t* col, uint32_t n) { self(c)->deviceSetColors(d, col, n); };
    host_.ui_update         = [](void* c, const char* j) { self(c)->uiUpdate(j); };
    host_.controllers       = [](void* c) { return copyString(self(c)->controllersJson()); };
    host_.controller_set_colors = [](void* c, uint64_t id, const uint32_t* col, uint32_t n) {
        self(c)->controllerSetColors(id, col, n);
    };
    host_.controller_set_leds = [](void* c, uint64_t id, uint32_t start, const uint32_t* col, uint32_t n) {
        self(c)->controllerSetLeds(id, start, col, n);
    };
    host_.controller_update     = [](void* c, uint64_t id) { self(c)->controllerUpdate(id); };
    host_.controller_set_mode   = [](void* c, uint64_t id, const char* m) { return self(c)->controllerSetMode(id, m) ? 1 : 0; };
    host_.controller_get_colors = [](void* c, uint64_t id, uint32_t* o, uint32_t n) { return self(c)->controllerGetColors(id, o, n); };
    host_.config_dir            = [](void* c) { return copyString(self(c)->configDir()); };
    host_.get_settings_key      = [](void* c, const char* k) { return copyString(self(c)->settingsKey(k)); };
    host_.profile_list          = [](void* c) { return copyString(self(c)->profileList()); };
    host_.save_profile          = [](void* c, const char* n, const char* j) { return self(c)->saveProfile(n, j) ? 1 : 0; };
    host_.ui_image              = [](void* c, const char* id, uint32_t w, uint32_t h, const uint8_t* px) { self(c)->uiImage(id, w, h, px); };
    host_.window_open           = [](void* c, const char* j) { self(c)->windowOpen(j); };
    host_.window_close          = [](void* c, const char* id) { self(c)->windowClose(id); };
    host_.open_url              = [](void* c, const char* u) { self(c)->openUrl(u); };
    host_.clipboard_set         = [](void* c, const char* t) { self(c)->clipboardSet(t); };
    host_.file_dialog           = [](void* c, const char* j) { return self(c)->fileDialog(j); };
    host_.device_get_mode       = [](void* c, uint64_t d) { return self(c)->deviceGetMode(d); };
    host_.device_set_mode       = [](void* c, uint64_t d, uint32_t m) { self(c)->deviceSetMode(d, m); };
    host_.notify                = [](void* c, const char* j) { return self(c)->notify(j) ? 1 : 0; };
    host_.plugins               = [](void* c) {
        return guarded(copyString("[]"), [&] { return copyString(self(c)->pluginsJson()); });
    };
    host_.send_message          = [](void* c, const char* to, const char* t, const char* j) {
        return guarded(0, [&] { return self(c)->sendMessage(to, t, j) ? 1 : 0; });
    };
    host_.check_plugin_file     = [](void* c, const char* p) {
        return guarded(copyString("cannot be checked"), [&] { return copyString(self(c)->checkPluginFile(p)); });
    };
    host_.controller_configuration_schema = [](void* c, uint64_t id) {
        // Runs a device driver's code.
        return guarded(copyString("null"), [&] { return copyString(self(c)->controllerConfigurationSchema(id)); });
    };
}

RustPlugin::~RustPlugin()
{
    orgb_rs_free(rust_);
}

nlohmann::json RustPlugin::infoJson()
{
    char*                info = orgb_rs_info(rust_);
    const nlohmann::json json = nlohmann::json::parse(info, nullptr, false);
    orgb_rs_free_string(info);
    return json.is_object() ? json : nlohmann::json::object();
}

OpenRGBPluginInfo RustPlugin::GetPluginInfo()
{
    const nlohmann::json j = infoJson();
    OpenRGBPluginInfo    info;
    info.Name            = j.value("name", std::string("Rust plugin"));
    info.Description     = j.value("description", std::string());
    info.Version         = j.value("version", std::string());
    info.Commit          = j.value("commit", std::string());
    info.URL             = j.value("url", std::string());
    info.Location        = OPENRGB_PLUGIN_LOCATION_TOP;
    info.Label           = j.value("tab_label", info.Name);
    info.ProtocolVersion = j.value("protocol_version", 0U);
    const auto png       = j.value("icon_png", std::vector<unsigned char>());
    if(!png.empty())
    {
        info.Icon.loadFromData(png.data(), static_cast<int>(png.size()), "PNG");
    }
    return info;
}

unsigned int RustPlugin::GetPluginAPIVersion()
{
    return OPENRGB_PLUGIN_API_VERSION;
}

void RustPlugin::Load(OpenRGBPluginAPIInterface* plugin_api_ptr)
{
    api_                    = plugin_api_ptr;
    const nlohmann::json j  = infoJson();
    settingsKey_            = j.value("settings_key", std::string("RustPlugin"));
    pluginName_             = j.value("name", std::string("Rust plugin"));
    liveEvents_             = j.value("live_events", false);
    loaded_                 = true;
    orgb_rs_load(rust_, &host_);
    announce(true);
    watchControllers();
}

void RustPlugin::sendEvent(const std::string& json)
{
    orgb_rs_ui_event(rust_, json.c_str());
}

QWidget* RustPlugin::GetWidget()
{
    if(!page_)
    {
        // The tab scrolls instead of growing: without the scroll area the form's minimum size
        // becomes the main window's, so content that grows (items replaced by an update) made
        // Qt enlarge OpenRGB's window.
        page_ = new QScrollArea();
        page_->setWidgetResizable(true);
        page_->setFrameShape(QFrame::NoFrame);
        char* form = orgb_rs_ui(rust_);
        if(form == nullptr)
        {
            // OpenRGB adds a tab for every plugin and uses this widget unchecked (a null one
            // crashed it at load), so a plugin without a form gets a tab saying so.
            auto* none = new QLabel(QStringLiteral("This plugin has no settings."));
            none->setAlignment(Qt::AlignCenter);
            page_->setWidget(none);
            return page_;
        }
        widget_ = new FormWidget(nlohmann::json::parse(form, nullptr, false),
                                 [this](const std::string& event) { sendEvent(event); }, liveEvents_);
        orgb_rs_free_string(form);
        page_->setWidget(widget_);
    }
    return page_;
}

QMenu* RustPlugin::GetTrayMenu()
{
    char* raw = orgb_rs_tray_menu(rust_);
    if(raw == nullptr)
    {
        return nullptr;
    }
    const nlohmann::json j = nlohmann::json::parse(raw, nullptr, false);
    orgb_rs_free_string(raw);
    if(!j.is_object())
    {
        return nullptr;
    }
    auto* menu = new QMenu(QString::fromStdString(j.value("title", std::string())), widget_);
    for(const auto& e : j.value("entries", nlohmann::json::array()))
    {
        const std::string id    = e.value("id", std::string());
        const QString     label = QString::fromStdString(e.value("label", std::string()));
        if(label.isEmpty())
        {
            menu->addSeparator();
            continue;
        }
        QAction* action = menu->addAction(label);
        connect(action, &QAction::triggered, this, [this, id] {
            sendEvent(nlohmann::json{{"id", id}, {"event", "clicked"}}.dump());
        });
    }
    return menu;
}

void RustPlugin::Unload()
{
    loaded_ = false;
    announce(false);
    forgetControllers();
    for(auto& [id, window] : windows_)
    {
        if(window.dialog)
        {
            window.dialog->disconnect(this);
            window.dialog->deleteLater();
        }
    }
    windows_.clear();

    // Devices the Rust side drops while it unloads (possibly on its own threads, which
    // orgb_rs_unload may join) are collected by deviceRemove and retired here, on this thread.
    unloading_ = true;
    orgb_rs_unload(rust_);
    std::vector<std::unique_ptr<HostDevice>> devices;
    {
        const std::lock_guard lock(devicesMutex_);
        devices = std::move(unloadedDevices_);
        unloadedDevices_.clear();
        for(auto& entry : devices_)
        {
            devices.push_back(std::move(entry.second));
        }
        devices_.clear();
    }
    for(auto& dev : devices)
    {
        retireDevice(std::move(dev));
    }
    unloading_ = false;
}

// Removes a device from OpenRGB when the plugin unloads, without deleting its controller.
// OpenRGB's device pages rely on the controller outliving them. When the plugin is disabled at
// run time, the unregistration below drops the page before it returns (OpenRGB updates the GUI
// synchronously). At quit OpenRGB stops listening for device list updates before it unloads
// the plugins, so the page lives on until the main window is destroyed, after the plugin, and
// its destructor still calls the controller: deleting it here crashed OpenRGB on every quit.
// The controller is therefore kept for the rest of the process (a few hundred bytes per device
// and unload); its device callbacks no longer forward to the plugin object.
void RustPlugin::retireDevice(std::unique_ptr<HostDevice> dev)
{
    dev->owner = nullptr;
    api_->UnregisterVirtualRGBController(dev->controller);
    // Intentionally leaked together with its controller, whose object_ptr it is.
    static_cast<void>(dev.release());
}

void RustPlugin::OnProfileAboutToLoad()
{
    orgb_rs_profile_about_to_load(rust_);
}

void RustPlugin::OnProfileLoad(nlohmann::json profile_data)
{
    orgb_rs_profile_load(rust_, profile_data.dump().c_str());
}

nlohmann::json RustPlugin::OnProfileSave()
{
    char*                raw  = orgb_rs_profile_save(rust_);
    const nlohmann::json json = nlohmann::json::parse(raw ? raw : "null", nullptr, false);
    orgb_rs_free_string(raw);
    return json.is_discarded() ? nlohmann::json() : json;
}

unsigned char* RustPlugin::OnSDKCommand(unsigned int pkt_id, unsigned char* pkt_data, unsigned int* pkt_size)
{
    uint32_t out_size = 0;
    uint8_t* reply    = orgb_rs_sdk_command(rust_, pkt_id, pkt_data, pkt_size ? *pkt_size : 0, &out_size);
    if(reply == nullptr)
    {
        return nullptr;
    }
    // OpenRGB owns the reply, as with C++ plugins that allocate it with new[].
    auto* out = new unsigned char[out_size];
    std::copy(reply, reply + out_size, out);
    orgb_rs_free_bytes(reply, out_size);
    if(pkt_size != nullptr)
    {
        *pkt_size = out_size;
    }
    return out;
}

void RustPlugin::ProfileManagerUpdated(unsigned int) {}

void RustPlugin::ResourceManagerUpdated(unsigned int update_reason)
{
    // RESOURCEMANAGER_UPDATE_REASON_DEVICE_LIST_UPDATED (ResourceManagerCallback.h, not vendored)
    constexpr unsigned int DEVICE_LIST_UPDATED = 5;
    if(update_reason == DEVICE_LIST_UPDATED)
    {
        watchControllers();
        controllersChanged();
    }
}

void RustPlugin::SettingsManagerUpdated(unsigned int)
{
    orgb_rs_settings_changed(rust_);
}

void RustPlugin::log(uint32_t level, const char* message)
{
    if(api_ != nullptr)
    {
        api_->LogEntry(__FILE__, __LINE__, level, "%s", message);
    }
}

std::string RustPlugin::settings()
{
    if(api_ == nullptr)
    {
        return "{}";
    }
    const nlohmann::json s = api_->GetSettings(settingsKey_);
    return s.is_object() ? s.dump() : "{}";
}

void RustPlugin::setSettings(const char* json)
{
    const nlohmann::json s = nlohmann::json::parse(json, nullptr, false);
    if(api_ != nullptr && s.is_object())
    {
        api_->SetSettings(settingsKey_, s);
        api_->SaveSettings();
    }
}

uint64_t RustPlugin::deviceCreate(const char* spec_json, uint64_t rust_id)
{
    const nlohmann::json spec = nlohmann::json::parse(spec_json, nullptr, false);
    if(api_ == nullptr || !spec.is_object())
    {
        return 0;
    }

    auto dev     = std::make_unique<HostDevice>();
    dev->owner   = this;
    dev->rust_id = rust_id;

    RGBController_Setup setup{};
    fillSetup(setup, spec, dev.get());
    dev->controller = api_->CreateVirtualRGBController(&setup);
    api_->RegisterVirtualRGBControllerInThread(dev->controller);

    const std::lock_guard lock(devicesMutex_);
    const uint64_t        id = nextDevice_++;
    devices_.emplace(id, std::move(dev));
    return id;
}

RGBControllerInterface* RustPlugin::controllerFor(uint64_t device)
{
    const std::lock_guard lock(devicesMutex_);
    const auto            it = devices_.find(device);
    return it == devices_.end() ? nullptr : it->second->controller;
}

void RustPlugin::deviceUpdate(uint64_t device, const char* spec_json)
{
    const nlohmann::json spec = nlohmann::json::parse(spec_json, nullptr, false);
    HostDevice*          dev  = nullptr;
    {
        const std::lock_guard lock(devicesMutex_);
        const auto            it = devices_.find(device);
        dev                      = it == devices_.end() ? nullptr : it->second.get();
    }
    if(dev != nullptr && spec.is_object())
    {
        RGBController_Setup setup{};
        fillSetup(setup, spec, dev);
        api_->UpdateVirtualRGBController(dev->controller, &setup);
    }
}

void RustPlugin::deviceRemove(uint64_t device)
{
    std::unique_ptr<HostDevice> dev;
    {
        const std::lock_guard lock(devicesMutex_);
        const auto            it = devices_.find(device);
        if(it == devices_.end())
        {
            return;
        }
        dev = std::move(it->second);
        devices_.erase(it);
        if(unloading_)
        {
            unloadedDevices_.push_back(std::move(dev));
            return;
        }
    }
    // While the plugin runs, OpenRGB's GUI drops the device page before Unregister returns, so
    // the controller can be deleted afterwards. Unregistering blocks until the GUI thread has
    // done that, hence off the UI thread; the thread owns the device until done.
    std::thread([api = api_, dev = std::move(dev)]() mutable {
        api->UnregisterVirtualRGBController(dev->controller);
        api->DeleteVirtualRGBController(dev->controller);
    }).detach();
}

uint32_t RustPlugin::deviceGetColors(uint64_t device, uint32_t* out, uint32_t capacity)
{
    RGBControllerInterface* c = controllerFor(device);
    if(c == nullptr)
    {
        return 0;
    }
    const unsigned int count = c->GetLEDCount();
    for(unsigned int i = 0; i < count && i < capacity; i++)
    {
        out[i] = c->GetColor(i);
    }
    return count;
}

void RustPlugin::deviceSetColors(uint64_t device, const uint32_t* colors, uint32_t count)
{
    RGBControllerInterface* c = controllerFor(device);
    if(c == nullptr)
    {
        return;
    }
    const unsigned int leds = c->GetLEDCount();
    for(unsigned int i = 0; i < count && i < leds; i++)
    {
        c->SetColor(i, colors[i]);   // display only: does not call back into the plugin
    }
}

uint32_t RustPlugin::deviceGetMode(uint64_t device)
{
    RGBControllerInterface* c    = controllerFor(device);
    const int               mode = c == nullptr ? 0 : c->GetActiveMode();
    return mode > 0 ? static_cast<uint32_t>(mode) : 0;
}

void RustPlugin::deviceSetMode(uint64_t device, uint32_t mode)
{
    RGBControllerInterface* c = controllerFor(device);
    if(c != nullptr && mode < c->GetModeCount() && deviceGetMode(device) != mode)
    {
        c->SetActiveMode(static_cast<int>(mode));
    }
}

void RustPlugin::deviceChanged(uint64_t rust_id)
{
    orgb_rs_device_changed(rust_, rust_id);
}

void RustPlugin::deviceModeChanged(uint64_t rust_id)
{
    orgb_rs_device_mode_changed(rust_, rust_id);
}
