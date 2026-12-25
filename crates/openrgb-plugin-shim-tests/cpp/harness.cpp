// SPDX-License-Identifier: 0BSD
//
// Loads a Rust plugin through QPluginLoader, as OpenRGB does, and runs it against a fake
// OpenRGB that checks the contract the shim must keep: OpenRGB's device pages assume the
// controller of their device outlives them, in every teardown path.
//
// The fake creates a "device page" for every registered virtual device, like OpenRGB's main
// window. The fake starts out running and can be switched to quitting:
//   running: unregistering a device drops its page before the call returns (OpenRGB updates
//            the GUI synchronously, or blocks until the GUI thread has done it);
//   quit:    OpenRGB stops listening for device list updates before it unloads the plugins
//            (FakeApi::quit), so pages survive unregistration and are destroyed with the main
//            window, after the plugins are gone (FakeApi::destroyPages).
// It also checks that the plugin always hands OpenRGB a tab widget.
// A page destroyed after its controller was deleted is the use-after-free that crashed
// OpenRGB on quit. Controllers are never really freed here (only marked deleted), so such a
// bug shows up as a reported violation instead of memory corruption.
#include "OpenRGBPluginInterface.h"
#include "stubs.h"

#include <QApplication>
#include <QLibrary>
#include <QPluginLoader>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cstring>
#include <map>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

namespace
{

std::mutex                 g_mutex;   // guards everything below and all fake state
std::vector<std::string>   g_violations;

void violation(const std::string& what)
{
    g_violations.push_back(what);
}

class FakeController final : public ControllerStubs
{
public:
    explicit FakeController(std::string n) : name(std::move(n)) {}

    std::string GetName() override { return name; }
    void        RegisterUpdateCallback(RGBControllerCallback, void* arg) override { callbacks.push_back(arg); }
    void        UnregisterUpdateCallback(void* arg) override
    {
        // Called by page destructors with g_mutex held.
        if(deleted)
        {
            violation("device page of '" + name + "' destroyed after its controller was deleted"
                      " (use-after-free in OpenRGB)");
        }
        callbacks.erase(std::remove(callbacks.begin(), callbacks.end(), arg), callbacks.end());
    }
    void        ClearCallbacks() override { callbacks.clear(); }

    std::string        name;
    std::vector<void*> callbacks;
    bool               registered = false;
    bool               deleted    = false;
};

// OpenRGB's per-device page: registers for updates, unregisters in its destructor.
struct FakePage
{
    explicit FakePage(FakeController* c) : controller(c) { controller->RegisterUpdateCallback(nullptr, this); }
    ~FakePage() { controller->UnregisterUpdateCallback(this); }
    FakePage(const FakePage&)            = delete;
    FakePage& operator=(const FakePage&) = delete;

    FakeController* controller;
};

class FakeApi final : public PluginApiStubs
{
public:
    // OpenRGB's closeEvent: stop listening for device list updates, just before the plugins
    // are unloaded at quit.
    void quit()
    {
        const std::lock_guard lock(g_mutex);
        running = false;
    }

    void LogEntry(const char*, int, unsigned int, const char*, ...) override {}

    RGBControllerInterface* CreateVirtualRGBController(RGBController_Setup* setup) override
    {
        const std::lock_guard lock(g_mutex);
        auto* c = new FakeController(setup->name);   // never freed, see the file comment
        created.push_back(c);
        return c;
    }
    void RegisterVirtualRGBController(RGBControllerInterface* c) override { registerDevice(c); }
    void RegisterVirtualRGBControllerInThread(RGBControllerInterface* c) override { registerDevice(c); }
    void UnregisterVirtualRGBController(RGBControllerInterface* c) override { unregisterDevice(c); }
    void UnregisterVirtualRGBControllerInThread(RGBControllerInterface* c) override { unregisterDevice(c); }
    void DeleteVirtualRGBController(RGBControllerInterface* rgb) override
    {
        const std::lock_guard lock(g_mutex);
        auto* c = static_cast<FakeController*>(rgb);
        if(c->deleted)
        {
            violation("controller '" + c->name + "' deleted twice");
        }
        if(c->registered)
        {
            violation("controller '" + c->name + "' deleted while still registered");
        }
        c->deleted = true;
    }

    nlohmann::json GetSettings(std::string key) override
    {
        const std::lock_guard lock(g_mutex);
        return settings[key];
    }
    void SetSettings(std::string key, nlohmann::json value) override
    {
        const std::lock_guard lock(g_mutex);
        settings[key] = std::move(value);
    }

    // The main window going away at quit: every page left is destroyed.
    void destroyPages()
    {
        const std::lock_guard lock(g_mutex);
        for(auto& [c, page] : pages)
        {
            delete page;
        }
        pages.clear();
    }

    std::vector<FakeController*> controllers()
    {
        const std::lock_guard lock(g_mutex);
        return created;
    }
    // With g_mutex held by the caller.
    const std::vector<FakeController*>& controllersUnlocked() const { return created; }

private:
    void registerDevice(RGBControllerInterface* rgb)
    {
        const std::lock_guard lock(g_mutex);
        auto* c       = static_cast<FakeController*>(rgb);
        c->registered = true;
        pages[c]      = new FakePage(c);
    }
    void unregisterDevice(RGBControllerInterface* rgb)
    {
        const std::lock_guard lock(g_mutex);
        auto* c = static_cast<FakeController*>(rgb);
        if(!c->registered)
        {
            violation("controller '" + c->name + "' unregistered twice or never registered");
        }
        c->registered = false;
        c->ClearCallbacks();
        const auto it = pages.find(c);
        if(running && it != pages.end())
        {
            delete it->second;
            pages.erase(it);
        }
    }

    bool                                  running = true;
    std::vector<FakeController*>          created;
    std::map<FakeController*, FakePage*>  pages;
    std::map<std::string, nlohmann::json> settings;
};

template<typename Pred>
bool waitFor(Pred pred, int ms)
{
    for(int waited = 0; waited < ms; waited += 10)
    {
        QCoreApplication::processEvents();
        if(pred())
        {
            return true;
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
    return pred();
}

// Lets detached threads (as the shim used for removal) and queued calls finish.
void settle()
{
    waitFor([] { return false; }, 300);
}

void report(char* out, size_t len, const std::string& text)
{
    if(out != nullptr && len > 0)
    {
        std::strncpy(out, text.c_str(), len - 1);
        out[len - 1] = '\0';
    }
}

}

// Scenarios (see tests/shim.rs):
//   0 quit, the plugin drops its devices in unload
//   1 quit, the plugin keeps its devices; the shim must remove them
//   2 disabled while OpenRGB runs (pages drop on unregistration)
//   3 a device removed while the plugin runs, then quit
// Returns 0 when the contract held, else 1 with a description in `out`.
extern "C" int shim_harness_run(const char* plugin_path, int scenario, size_t expected_devices,
                                char* out, size_t out_len)
{
    static int   argc   = 1;
    static char  name[] = "shim-tests";
    static char* argv[] = {name, nullptr};
    if(QCoreApplication::instance() == nullptr)
    {
        // Widgets need a QApplication; offscreen needs no display.
        if(qEnvironmentVariableIsEmpty("QT_QPA_PLATFORM"))
        {
            qputenv("QT_QPA_PLATFORM", "offscreen");
        }
        new QApplication(argc, argv);   // lives for the process
    }

    // One instance per process, as in OpenRGB: every scenario reloads the same plugin.
    static QPluginLoader loader(QString::fromUtf8(plugin_path));
    auto* plugin = qobject_cast<OpenRGBPluginInterface*>(loader.instance());
    if(plugin == nullptr)
    {
        report(out, out_len, "cannot load the plugin: " + loader.errorString().toStdString());
        return 1;
    }
    QLibrary lib(QString::fromUtf8(plugin_path));
    auto set_keep = reinterpret_cast<void (*)(bool)>(lib.resolve("shim_test_set_keep_devices"));
    auto drop_one = reinterpret_cast<bool (*)()>(lib.resolve("shim_test_drop_one_device"));
    if(set_keep == nullptr || drop_one == nullptr)
    {
        report(out, out_len, "test controls not exported: " + lib.errorString().toStdString());
        return 1;
    }
    if(plugin->GetPluginAPIVersion() != OPENRGB_PLUGIN_API_VERSION)
    {
        report(out, out_len, "wrong plugin API version");
        return 1;
    }

    {
        const std::lock_guard lock(g_mutex);
        g_violations.clear();
    }
    set_keep(scenario == 1);
    auto* api = new FakeApi();   // kept: a retired device may still point at it

    plugin->Load(api);
    if(!waitFor([&] { return api->controllers().size() == expected_devices; }, 2000))
    {
        report(out, out_len, "the plugin registered " + std::to_string(api->controllers().size())
                                 + " devices, expected " + std::to_string(expected_devices));
        plugin->Unload();
        return 1;
    }

    // OpenRGB adds the plugin's tab right after loading it and uses this widget unchecked.
    // The test plugin has no settings form, the case that returned null.
    if(plugin->GetWidget() == nullptr)
    {
        const std::lock_guard lock(g_mutex);
        violation("GetWidget() returned null; OpenRGB crashes adding the plugin's tab");
    }

    if(scenario == 3)
    {
        // Run-time removal still deletes the controller (no leak while OpenRGB runs).
        if(!drop_one())
        {
            report(out, out_len, "the plugin had no device to drop");
            return 1;
        }
        const bool deleted = waitFor([&] {
            const std::lock_guard lock(g_mutex);
            const auto& all = api->controllersUnlocked();
            return std::count_if(all.begin(), all.end(), [](FakeController* c) { return c->deleted; }) == 1;
        }, 2000);
        if(!deleted)
        {
            report(out, out_len, "a device removed while the plugin runs was not deleted");
            return 1;
        }
    }

    const bool quitting = scenario != 2;
    if(quitting)
    {
        api->quit();
    }
    plugin->Unload();
    settle();
    if(quitting)
    {
        api->destroyPages();   // the main window is destroyed after the plugins
    }
    settle();

    const std::lock_guard lock(g_mutex);
    for(FakeController* c : api->controllersUnlocked())
    {
        if(c->registered)
        {
            violation("controller '" + c->name + "' still registered after unload");
        }
    }
    if(g_violations.empty())
    {
        return 0;
    }
    std::string text;
    for(const auto& v : g_violations)
    {
        text += v + "\n";
    }
    report(out, out_len, text);
    return 1;
}
