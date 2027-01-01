// SPDX-License-Identifier: 0BSD
//
// RustPlugin: OpenRGB's devices, windows, dialogs and the other ABI 3 host functions.
#include "RustPlugin.h"

#include "FormWidget.h"

#include <QApplication>
#include <QClipboard>
#include <QDesktopServices>
#include <QLibraryInfo>
#include <QFileDialog>
#include <QJsonObject>
#include <QPluginLoader>
#include <QThread>
#include <QUrl>
#include <QVBoxLayout>
#include <QVersionNumber>

#include <algorithm>

namespace orgb_rs
{
const std::unordered_map<std::string, device_type>& deviceTypes();
}

namespace
{
const char* zoneTypeName(unsigned int type)
{
    switch(type)
    {
        case ZONE_TYPE_LINEAR:        return "linear";
        case ZONE_TYPE_MATRIX:        return "matrix";
        case ZONE_TYPE_LINEAR_LOOP:   return "linear_loop";
        case ZONE_TYPE_MATRIX_LOOP_X: return "matrix_loop_x";
        case ZONE_TYPE_MATRIX_LOOP_Y: return "matrix_loop_y";
        case ZONE_TYPE_SEGMENTED:     return "segmented";
        default:                      return "single";
    }
}

nlohmann::json matrixJson(unsigned int width, unsigned int height, const unsigned int* data)
{
    if(width == 0 || height == 0 || data == nullptr)
    {
        return nullptr;
    }
    return {{"width", width}, {"height", height}, {"map", std::vector<unsigned int>(data, data + width * height)}};
}

nlohmann::json zonesJson(RGBControllerInterface* c)
{
    nlohmann::json zones = nlohmann::json::array();
    for(unsigned int z = 0; z < c->GetZoneCount(); z++)
    {
        nlohmann::json zone = {
            {"name", c->GetZoneName(z)},
            {"type", zoneTypeName(c->GetZoneType(z))},
            {"start", c->GetZoneStartIndex(z)},
            {"leds", c->GetZoneLEDsCount(z)},
            {"matrix", matrixJson(c->GetZoneMatrixMapWidth(z), c->GetZoneMatrixMapHeight(z), c->GetZoneMatrixMapData(z))},
        };
        nlohmann::json segments = nlohmann::json::array();
        for(unsigned int s = 0; s < c->GetZoneSegmentCount(z); s++)
        {
            segments.push_back({
                {"name", c->GetZoneSegmentName(z, s)},
                {"type", zoneTypeName(c->GetZoneSegmentType(z, s))},
                {"start", c->GetZoneSegmentStartIndex(z, s)},
                {"leds", c->GetZoneSegmentLEDsCount(z, s)},
                {"matrix", matrixJson(c->GetZoneSegmentMatrixMapWidth(z, s), c->GetZoneSegmentMatrixMapHeight(z, s),
                                      c->GetZoneSegmentMatrixMapData(z, s))},
            });
        }
        zone["segments"] = segments;
        zones.push_back(zone);
    }
    return zones;
}
}

void RustPlugin::runOnGui(std::function<void()> fn, bool wait)
{
    if(wait && QThread::currentThread() == thread())
    {
        fn();
        return;
    }
    // Not waiting: always queue, also from the GUI thread, so updates sent while the tab or a
    // window is being built apply once it exists, in order.
    QMetaObject::invokeMethod(this, std::move(fn), wait ? Qt::BlockingQueuedConnection : Qt::QueuedConnection);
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
        for(const auto& [name, value] : orgb_rs::deviceTypes())
        {
            if(value == c->GetDeviceType())
            {
                type = name;
            }
        }
        nlohmann::json modes = nlohmann::json::array();
        for(unsigned int m = 0; m < c->GetModeCount(); m++)
        {
            modes.push_back(c->GetModeName(m));
        }
        nlohmann::json led_names = nlohmann::json::array();
        for(unsigned int l = 0; l < c->GetLEDCount(); l++)
        {
            led_names.push_back(c->GetLEDName(l));
        }
        list.push_back({
            {"id", reinterpret_cast<uint64_t>(c)},
            {"name", c->GetName()},
            {"vendor", c->GetVendor()},
            {"description", c->GetDescription()},
            {"version", c->GetVersion()},
            {"location", c->GetLocation()},
            {"serial", c->GetSerial()},
            {"type", type},
            {"leds", c->GetLEDCount()},
            {"own", std::find(own.begin(), own.end(), c) != own.end()},
            {"hidden", c->GetHidden()},
            {"modes", modes},
            {"active_mode", c->GetActiveMode()},
            {"zones", zonesJson(c)},
            {"led_names", led_names},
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

void RustPlugin::controllerSetLeds(uint64_t id, uint32_t start, const uint32_t* colors, uint32_t count)
{
    RGBControllerInterface* c = liveController(id);
    if(c == nullptr)
    {
        return;
    }
    const unsigned int leds = c->GetLEDCount();
    for(uint32_t i = 0; i < count && start + i < leds; i++)
    {
        c->SetColor(start + i, colors[i]);
    }
}

void RustPlugin::controllerUpdate(uint64_t id)
{
    if(RGBControllerInterface* c = liveController(id))
    {
        c->UpdateLEDs();
    }
}

bool RustPlugin::controllerSetMode(uint64_t id, const char* name)
{
    RGBControllerInterface* c = liveController(id);
    if(c == nullptr || name == nullptr)
    {
        return false;
    }
    for(unsigned int m = 0; m < c->GetModeCount(); m++)
    {
        if(c->GetModeName(m) == name)
        {
            if(c->GetActiveMode() != static_cast<int>(m))
            {
                c->SetActiveMode(static_cast<int>(m));
            }
            return true;
        }
    }
    return false;
}

uint32_t RustPlugin::controllerGetColors(uint64_t id, uint32_t* out, uint32_t capacity)
{
    RGBControllerInterface* c = liveController(id);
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

std::string RustPlugin::controllerConfigurationSchema(uint64_t id)
{
    RGBControllerInterface* c = liveController(id);
    if(c == nullptr)
    {
        return "null";
    }
    // A driver may put text from a device into it: replace invalid UTF-8 instead of throwing.
    return c->GetDeviceSpecificConfigurationSchema().dump(-1, ' ', false, nlohmann::json::error_handler_t::replace);
}

void RustPlugin::controllerCallback(void* self, unsigned int reason, void*)
{
    switch(reason)
    {
        case RGBCONTROLLER_UPDATE_REASON_HIDDEN:
        case RGBCONTROLLER_UPDATE_REASON_UNHIDDEN:
        case RGBCONTROLLER_UPDATE_REASON_DEVICE_CHANGED:
        case RGBCONTROLLER_UPDATE_REASON_CONFIGUREZONE:
        case RGBCONTROLLER_UPDATE_REASON_CLEARSEGMENTS:
        case RGBCONTROLLER_UPDATE_REASON_ADDSEGMENT:
            // Runs inside the controller's SignalUpdate: post, never block, or a rescan that is
            // tearing the callbacks down deadlocks.
            static_cast<RustPlugin*>(self)->controllersChanged();
            break;
        default:
            break;
    }
}

void RustPlugin::watchControllers()
{
    if(api_ == nullptr)
    {
        return;
    }
    const std::lock_guard lock(watchedMutex_);
    watched_.clear();
    // Only controllers in the current list are touched; earlier ones may be gone.
    for(RGBControllerInterface* c : api_->GetRGBControllers())
    {
        c->UnregisterUpdateCallback(this);
        c->RegisterUpdateCallback(&RustPlugin::controllerCallback, this);
        watched_.insert(c);
    }
}

void RustPlugin::forgetControllers()
{
    if(api_ == nullptr)
    {
        return;
    }
    const std::lock_guard lock(watchedMutex_);
    for(RGBControllerInterface* c : api_->GetRGBControllers())
    {
        c->UnregisterUpdateCallback(this);
    }
    watched_.clear();
}

void RustPlugin::controllersChanged()
{
    QMetaObject::invokeMethod(this, [this] { orgb_rs_controllers_changed(rust_); }, Qt::QueuedConnection);
}

std::string RustPlugin::configDir()
{
    return api_ ? api_->GetConfigurationDirectory().u8string() : std::string();
}

std::string RustPlugin::settingsKey(const char* key)
{
    if(api_ == nullptr || key == nullptr)
    {
        return "{}";
    }
    const nlohmann::json s = api_->GetSettings(key);
    return s.is_null() ? "{}" : s.dump();
}

// Any thread. QPluginLoader::metaData() parses the file; only load() or instance() would run it.
std::string RustPlugin::checkPluginFile(const char* path)
{
    const QPluginLoader loader(QString::fromUtf8(path ? path : ""));
    const QJsonObject   meta = loader.metaData();
    if(meta.isEmpty())
    {
        const std::string why = loader.errorString().toStdString();
        return why.empty() ? "not a Qt plugin" : why;
    }
    if(meta.value("IID").toString() != QLatin1String(OpenRGBPluginInterface_IID))
    {
        return "not an OpenRGB plugin";
    }
    const int api = meta.value("MetaData").toObject().value("OpenRGBPluginAPIVersion").toInt(-1);
    if(api != OPENRGB_PLUGIN_API_VERSION)
    {
        return "it is for plugin API " + std::to_string(api) + ", OpenRGB has " + std::to_string(OPENRGB_PLUGIN_API_VERSION);
    }
    const int built   = meta.value("version").toInt(-1);   // QT_VERSION_CHECK(major, minor, 0)
    const int running = QT_VERSION_CHECK(QLibraryInfo::version().majorVersion(), QLibraryInfo::version().minorVersion(), 0);
    if(built < 0 || (built >> 16) != (running >> 16) || built > running)
    {
        return "it is for another Qt version";
    }
    return meta.value("debug").toBool() ? "it is a debug build" : "";
}

std::string RustPlugin::profileList()
{
    return api_ ? nlohmann::json(api_->GetProfileList()).dump() : "[]";
}

bool RustPlugin::saveProfile(const char* name, const char* json)
{
    const nlohmann::json data = nlohmann::json::parse(json ? json : "null", nullptr, false);
    if(api_ == nullptr || name == nullptr || data.is_discarded())
    {
        return false;
    }
    return api_->SaveProfileFromPlugin(name, GetPluginInfo().Name, data);
}

void RustPlugin::uiUpdate(const char* json)
{
    const nlohmann::json update = nlohmann::json::parse(json, nullptr, false);
    if(!update.is_object())
    {
        return;
    }
    runOnGui([this, update] {
        if(widget_ && widget_->apply(update))
        {
            return;
        }
        for(auto& [id, window] : windows_)
        {
            if(window.form && window.form->apply(update))
            {
                return;
            }
        }
    }, false);
}

void RustPlugin::uiImage(const char* id, uint32_t width, uint32_t height, const uint8_t* rgba)
{
    if(id == nullptr || rgba == nullptr || width == 0 || height == 0)
    {
        return;
    }
    const QImage image = QImage(rgba, static_cast<int>(width), static_cast<int>(height), static_cast<int>(width * 4),
                                QImage::Format_RGBA8888).copy();
    std::string key(id);
    runOnGui([this, key, image] {
        if(widget_ && widget_->setImage(key, image))
        {
            return;
        }
        for(auto& [wid, window] : windows_)
        {
            if(window.form && window.form->setImage(key, image))
            {
                return;
            }
        }
    }, false);
}

void RustPlugin::windowOpen(const char* json)
{
    const nlohmann::json spec = nlohmann::json::parse(json ? json : "", nullptr, false);
    if(!spec.is_object())
    {
        return;
    }
    runOnGui([this, spec] {
        const std::string id = spec.value("id", std::string());
        if(auto it = windows_.find(id); it != windows_.end() && it->second.dialog)
        {
            it->second.dialog->disconnect(this);   // replaced, not closed: no "closed" event
            it->second.dialog->deleteLater();
        }
        QWidget* owner  = widget_ ? widget_->window() : nullptr;
        auto*    dialog = new QDialog(owner);
        dialog->setAttribute(Qt::WA_DeleteOnClose);
        dialog->setWindowTitle(QString::fromStdString(spec.value("title", std::string())));
        dialog->setWindowFlags(dialog->windowFlags() | Qt::WindowMinMaxButtonsHint | Qt::WindowCloseButtonHint);
        dialog->setModal(spec.value("modal", false));
        auto* layout = new QVBoxLayout(dialog);
        auto* form   = new FormWidget(spec.value("form", nlohmann::json::object()),
                                      [this](const std::string& event) { sendEvent(event); }, liveEvents_, dialog);
        layout->addWidget(form);
        const int w = spec.value("width", 0);
        const int h = spec.value("height", 0);
        if(w > 0 && h > 0)
        {
            dialog->resize(w, h);
        }
        connect(dialog, &QDialog::finished, this, [this, id, dialog] {
            if(auto it = windows_.find(id); it != windows_.end() && it->second.dialog == dialog)
            {
                windows_.erase(it);
            }
            sendEvent(nlohmann::json{{"id", id}, {"event", "closed"}}.dump());
        });
        windows_[id] = Window{dialog, form};
        dialog->show();
    }, false);
}

void RustPlugin::windowClose(const char* id)
{
    const std::string key(id ? id : "");
    runOnGui([this, key] {
        if(auto it = windows_.find(key); it != windows_.end() && it->second.dialog)
        {
            it->second.dialog->close();
        }
    }, false);
}

void RustPlugin::openUrl(const char* url)
{
    const QString target = QString::fromUtf8(url ? url : "");
    runOnGui([target] {
        const QUrl parsed(target);
        QDesktopServices::openUrl(parsed.scheme().length() > 1 ? parsed : QUrl::fromLocalFile(target));
    }, false);
}

void RustPlugin::clipboardSet(const char* text)
{
    const QString value = QString::fromUtf8(text ? text : "");
    runOnGui([value] { QGuiApplication::clipboard()->setText(value); }, false);
}

char* RustPlugin::fileDialog(const char* json)
{
    const nlohmann::json spec = nlohmann::json::parse(json ? json : "", nullptr, false);
    if(!spec.is_object())
    {
        return nullptr;
    }
    QString chosen;
    runOnGui([this, &spec, &chosen] {
        const QString title  = QString::fromStdString(spec.value("title", std::string()));
        const QString filter = QString::fromStdString(spec.value("filter", std::string()));
        const QString dir    = QString::fromStdString(spec.value("directory", std::string()));
        QWidget*      owner  = widget_ ? widget_->window() : nullptr;
        chosen = spec.value("save", false) ? QFileDialog::getSaveFileName(owner, title, dir, filter)
                                           : QFileDialog::getOpenFileName(owner, title, dir, filter);
    }, true);
    if(chosen.isEmpty())
    {
        return nullptr;
    }
    const std::string utf8 = chosen.toStdString();
    char*             out  = new char[utf8.size() + 1];
    std::copy(utf8.begin(), utf8.end(), out);
    out[utf8.size()] = '\0';
    return out;
}
