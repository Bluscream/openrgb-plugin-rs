// SPDX-License-Identifier: 0BSD
//
// Draws a plugin's tab into a PNG: no OpenRGB, no window on the screen, no input. The plugin runs
// for real, against a fake OpenRGB with the settings and devices given.
#include "OpenRGBPluginInterface.h"
#include "stubs.h"

#include <QApplication>
#include <QElapsedTimer>
#include <QPluginLoader>
#include <QTabWidget>

#include <cstdarg>
#include <cstdio>
#include <mutex>

namespace
{
class DemoDevice final : public ControllerStubs
{
public:
    explicit DemoDevice(nlohmann::json description) : json(std::move(description)) {}

    std::string    GetName() override { return json.value("name", std::string()); }
    std::string    GetLocation() override { return json.value("location", std::string()); }
    nlohmann::json GetDeviceSpecificConfigurationSchema() override
    {
        return json.value("schema", nlohmann::json::object());
    }

    nlohmann::json json;
};

class DemoApi final : public PluginApiStubs
{
public:
    std::vector<RGBControllerInterface*> GetRGBControllers() override { return devices; }

    nlohmann::json GetSettings(std::string key) override
    {
        const std::lock_guard lock(mutex);
        return settings.value(key, nlohmann::json());
    }
    void SetSettings(std::string key, nlohmann::json value) override
    {
        const std::lock_guard lock(mutex);
        settings[key] = std::move(value);
    }
    filesystem::path GetConfigurationDirectory() override { return "no-such-folder"; }

    void LogEntry(const char*, int, unsigned int, const char* fmt, ...) override
    {
        va_list args;
        va_start(args, fmt);
        std::vprintf(fmt, args);
        va_end(args);
        std::printf("\n");
    }

    std::mutex                           mutex;
    nlohmann::json                       settings;
    std::vector<RGBControllerInterface*> devices;
};
}

// `demo`: {"settings": {key: {...}}, "devices": [{"name", "location", "schema"}]}. Returns 0 on
// success.
extern "C" int shim_render_tab(const char* plugin_path, const char* demo, const char* png, int width, int height,
                               int wait_ms)
{
    int          argc   = 1;
    char         name[] = "render-tab";
    char*        argv[] = {name, nullptr};
    QApplication app(argc, argv);

    const nlohmann::json data = nlohmann::json::parse(demo, nullptr, false);
    QPluginLoader        loader(QString::fromUtf8(plugin_path));
    auto*                plugin = qobject_cast<OpenRGBPluginInterface*>(loader.instance());
    if(!data.is_object() || plugin == nullptr)
    {
        std::printf("cannot load: %s\n", loader.errorString().toUtf8().constData());
        return 1;
    }
    auto* api     = new DemoApi();   // kept: the plugin may still use it while it unloads
    api->settings = data.value("settings", nlohmann::json::object());
    for(const auto& device : data.value("devices", nlohmann::json::array()))
    {
        api->devices.push_back(new DemoDevice(device));
    }

    plugin->Load(api);
    QTabWidget tabs;
    tabs.setAttribute(Qt::WA_DontShowOnScreen);
    tabs.addTab(plugin->GetWidget(), QString::fromStdString(plugin->GetPluginInfo().Label));
    tabs.resize(width, height);
    tabs.show();
    QElapsedTimer timer;
    timer.start();
    while(timer.elapsed() < wait_ms)
    {
        QCoreApplication::processEvents(QEventLoop::AllEvents, 20);
    }
    const bool saved = tabs.grab().save(QString::fromUtf8(png));
    plugin->Unload();
    return saved ? 0 : 1;
}
