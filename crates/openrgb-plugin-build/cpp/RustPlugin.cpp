// SPDX-License-Identifier: GPL-2.0-or-later
#include "RustPlugin.h"

#include "FormWidget.h"

#include <QMetaObject>

#include <algorithm>
#include <thread>
#include <utility>

namespace orgb_rs
{

// One virtual device. object_ptr of its RGBController_Setup, so OpenRGB's callbacks find
// their way back to the plugin and the Rust-side id.
struct HostDevice
{
    RustPlugin*             owner      = nullptr;
    uint64_t                rust_id    = 0;
    RGBControllerInterface* controller = nullptr;
};

namespace
{

void onDeviceChanged(void* self)
{
    auto* dev = static_cast<HostDevice*>(self);
    dev->owner->deviceChanged(dev->rust_id);
}
void onZoneChanged(void* self, int) { onDeviceChanged(self); }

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

zone_type zoneType(const std::string& name)
{
    if(name == "linear") return ZONE_TYPE_LINEAR;
    if(name == "matrix") return ZONE_TYPE_MATRIX;
    return ZONE_TYPE_SINGLE;
}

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
    setup.active_mode = 0;

    mode direct;
    direct.name       = "Direct";
    direct.flags      = MODE_FLAG_HAS_PER_LED_COLOR;
    direct.color_mode = MODE_COLORS_PER_LED;
    setup.modes       = {direct};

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
    setup.DeviceUpdateMode      = &onDeviceChanged;
}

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
}

using namespace orgb_rs;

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
    info.ProtocolVersion = 0;
    return info;
}

unsigned int RustPlugin::GetPluginAPIVersion()
{
    return OPENRGB_PLUGIN_API_VERSION;
}

void RustPlugin::Load(OpenRGBPluginAPIInterface* plugin_api_ptr)
{
    api_         = plugin_api_ptr;
    settingsKey_ = infoJson().value("settings_key", std::string("RustPlugin"));
    orgb_rs_load(rust_, &host_);
}

QWidget* RustPlugin::GetWidget()
{
    if(!widget_)
    {
        char* form = orgb_rs_ui(rust_);
        if(form == nullptr)
        {
            return nullptr;
        }
        widget_ = new FormWidget(nlohmann::json::parse(form, nullptr, false), [this](const std::string& event) {
            orgb_rs_ui_event(rust_, event.c_str());
        });
        orgb_rs_free_string(form);
    }
    return widget_;
}

QMenu* RustPlugin::GetTrayMenu() { return nullptr; }

void RustPlugin::Unload()
{
    orgb_rs_unload(rust_);
    std::vector<uint64_t> ids;
    {
        const std::lock_guard lock(devicesMutex_);
        for(const auto& entry : devices_)
        {
            ids.push_back(entry.first);
        }
    }
    for(uint64_t id : ids)
    {
        deviceRemove(id);
    }
}

void RustPlugin::OnProfileAboutToLoad() {}
void RustPlugin::OnProfileLoad(nlohmann::json) {}
nlohmann::json RustPlugin::OnProfileSave() { return {}; }
unsigned char* RustPlugin::OnSDKCommand(unsigned int, unsigned char*, unsigned int*) { return nullptr; }
void RustPlugin::ProfileManagerUpdated(unsigned int) {}
void RustPlugin::ResourceManagerUpdated(unsigned int) {}
void RustPlugin::SettingsManagerUpdated(unsigned int) {}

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
    }
    // OpenRGB requires (un)registration off the UI thread; the thread owns the device until done.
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

void RustPlugin::uiUpdate(const char* json)
{
    const nlohmann::json update = nlohmann::json::parse(json, nullptr, false);
    if(!widget_ || !update.is_object())
    {
        return;
    }
    QMetaObject::invokeMethod(widget_, [w = widget_, update] {
        if(w)
        {
            w->apply(update);
        }
    }, Qt::QueuedConnection);
}

// ids are the controller pointers; only accepted while the controller is still in OpenRGB's list.
RGBControllerInterface* RustPlugin::liveController(uint64_t id)
{
    if(api_ == nullptr)
    {
        return nullptr;
    }
    for(RGBControllerInterface* c : api_->GetRGBControllers())
    {
        if(reinterpret_cast<uint64_t>(c) == id)
        {
            return c;
        }
    }
    return nullptr;
}

std::string RustPlugin::controllersJson()
{
    nlohmann::json list = nlohmann::json::array();
    if(api_ == nullptr)
    {
        return list.dump();
    }

    std::vector<RGBControllerInterface*> own;
    {
        const std::lock_guard lock(devicesMutex_);
        for(const auto& entry : devices_)
        {
            own.push_back(entry.second->controller);
        }
    }
    for(RGBControllerInterface* c : api_->GetRGBControllers())
    {
        std::string type = "unknown";
        for(const auto& [name, value] : deviceTypes())
        {
            if(value == c->GetDeviceType())
            {
                type = name;
            }
        }
        list.push_back({
            {"id", reinterpret_cast<uint64_t>(c)},
            {"name", c->GetName()},
            {"vendor", c->GetVendor()},
            {"location", c->GetLocation()},
            {"serial", c->GetSerial()},
            {"type", type},
            {"leds", c->GetLEDCount()},
            {"own", std::find(own.begin(), own.end(), c) != own.end()},
        });
    }
    return list.dump();
}

void RustPlugin::controllerSetColors(uint64_t id, const uint32_t* colors, uint32_t count)
{
    RGBControllerInterface* c = liveController(id);
    if(c == nullptr || count == 0)
    {
        return;
    }
    c->SetCustomMode();
    const unsigned int leds = c->GetLEDCount();
    for(unsigned int i = 0; i < leds; i++)
    {
        c->SetColor(i, colors[i < count ? i : count - 1]);   // fewer colours: repeat the last one
    }
    c->UpdateLEDs();
}

void RustPlugin::deviceChanged(uint64_t rust_id)
{
    orgb_rs_device_changed(rust_, rust_id);
}
