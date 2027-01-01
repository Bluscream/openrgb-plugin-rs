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
#include "fake_tray.h"
#include "stubs.h"

#include <QApplication>
#include <QLibrary>
#include <QLibraryInfo>
#include <QPluginLoader>
#include <QPointer>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cstdarg>
#include <cstdio>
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
    nlohmann::json GetDeviceSpecificConfigurationSchema() override
    {
        // Text from a device need not be valid UTF-8.
        return {{"sleep", {{"battery_percent", 42}, {"title", "bad \xFF"}}}};
    }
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
    unsigned int GetModeCount() override { return static_cast<unsigned int>(setup.modes.size()); }
    int         GetActiveMode() override { return setup.active_mode; }
    // The real one calls back from the device's thread; the shim must not depend on which.
    void        SetActiveMode(int m) override
    {
        setup.active_mode = m;
        setup.DeviceUpdateMode(setup.object_ptr);
    }

    std::string         name;
    RGBController_Setup setup{};
    std::vector<void*>  callbacks;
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

    void LogEntry(const char*, int, unsigned int, const char* fmt, ...) override
    {
        char    line[1024];
        va_list args;
        va_start(args, fmt);
        std::vsnprintf(line, sizeof line, fmt, args);
        va_end(args);
        const std::lock_guard lock(g_mutex);
        log.emplace_back(line);
    }
    size_t logged(const std::string& text)
    {
        const std::lock_guard lock(g_mutex);
        return static_cast<size_t>(std::count_if(log.begin(), log.end(), [&](const std::string& l) {
            return l.find(text) != std::string::npos;
        }));
    }

    RGBControllerInterface* CreateVirtualRGBController(RGBController_Setup* setup) override
    {
        const std::lock_guard lock(g_mutex);
        auto* c = new FakeController(setup->name);   // never freed, see the file comment
        c->setup = *setup;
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

    std::vector<RGBControllerInterface*> GetRGBControllers() override
    {
        const std::lock_guard lock(g_mutex);
        std::vector<RGBControllerInterface*> list;
        std::copy_if(created.begin(), created.end(), std::back_inserter(list),
                     [](FakeController* c) { return c->registered; });
        return list;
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
    std::vector<std::string>              log;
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


// Modes of the first test device: "Direct" plus "Rainbow". Returns what is wrong, or "".
std::string checkModes(QLibrary& lib, FakeApi* api)
{
    auto* const last_mode = reinterpret_cast<int (*)()>(lib.resolve("shim_test_last_mode"));
    auto* const colors    = reinterpret_cast<int (*)()>(lib.resolve("shim_test_color_calls"));
    auto* const set_mode  = reinterpret_cast<void (*)(uint32_t)>(lib.resolve("shim_test_set_mode"));
    if(last_mode == nullptr || colors == nullptr || set_mode == nullptr)
    {
        return "mode test controls not exported";
    }
    FakeController* c = api->controllers().front();
    if(c->GetModeCount() != 2 || c->setup.modes[0].name != "Direct" || c->setup.modes[1].name != "Rainbow")
    {
        return "wrong mode list";
    }
    c->SetActiveMode(1);
    if(last_mode() != 1)
    {
        return "choosing a mode did not reach the plugin";
    }
    const int before = colors();
    c->setup.DeviceUpdateLEDs(c->setup.object_ptr);
    if(colors() != before)
    {
        return "colours were forwarded outside Direct mode";
    }
    set_mode(7);
    if(c->GetActiveMode() != 1)
    {
        return "an unknown mode was not ignored";
    }
    set_mode(0);
    if(c->GetActiveMode() != 0 || last_mode() != 0)
    {
        return "the plugin could not select Direct";
    }
    c->setup.DeviceUpdateLEDs(c->setup.object_ptr);
    return colors() == before + 1 ? "" : "colours were not forwarded in Direct mode";
}

using Notify = int (*)(int severity, const char* title, const char* text);
enum NotifyResult { SENT = 0, TOO_MANY = 1, UNLOADING = 2, EMPTY = 4 };
constexpr size_t BURST = 3;   // notification.rs

// Scenarios 5 to 8 while the plugin runs. Returns what is wrong, or "".
std::string checkNotifications(int scenario, Notify notify, FakeApi* api)
{
    FakeTray& tray = FakeTray::get();
    if(scenario == 5)
    {
        tray.removeIcon();
        if(notify(0, "a", "b") != SENT || !waitFor([&] { return api->logged("no tray icon") == 1; }, 1000))
        {
            return "a missing tray icon was not logged";
        }
        tray.addIcon(false);
        if(notify(0, "a", "b") != SENT || !waitFor([&] { return api->logged("is hidden") == 1; }, 1000))
        {
            return "a hidden tray icon was not logged";
        }
        tray.addIcon(true);
        tray.supported = false;
        if(notify(0, "a", "b") != SENT || !waitFor([&] { return api->logged("does not show") == 1; }, 1000))
        {
            return "a desktop without notifications was not logged";
        }
        return tray.shown().empty() ? "" : "a notification was shown";
    }

    tray.addIcon(true);
    if(scenario == 6)
    {
        if(notify(0, " ", "") != EMPTY)
        {
            return "an empty notification was not refused";
        }
        notify(0, "", "info <b>text</b> \xC3\xA4");
        if(!tray.shown().empty())
        {
            return "shown before the caller returned to the event loop";
        }
        int result = -1;
        std::thread([&] { result = notify(1, "Warning", "from a thread"); }).join();
        notify(2, "Error", "x");
        if(result != SENT || !waitFor([&] { return tray.shown().size() == 3; }, 1000))
        {
            return "expected 3 notifications, got " + std::to_string(tray.shown().size());
        }
#if defined(Q_OS_WIN) || defined(Q_OS_MACOS)
        const std::string body = "info <b>text</b> \xC3\xA4";
#else
        const std::string body = "info &lt;b&gt;text&lt;/b&gt; \xC3\xA4";
#endif
        #ifdef Q_OS_WIN
        const std::string info = "0";   // with the plugin's own icon
#else
        const std::string info = "1";
#endif
        const std::vector<std::string> expected = {info + "|Shim test|" + body, "2|Warning|from a thread", "3|Error|x"};
        return tray.shown() == expected ? "" : "wrong title, text, order or severity: " + tray.shown()[0];
    }
    if(scenario == 7)
    {
        size_t sent = 0;
        for(int i = 0; i < 1000; i++)
        {
            sent += notify(0, "loop", "x") == SENT ? 1 : 0;
        }
        settle();
        if(sent != BURST || tray.shown().size() != BURST)
        {
            return std::to_string(tray.shown().size()) + " of 1000 notifications shown";
        }
        return api->logged("Too many notifications") == 1 ? "" : "the limit was not logged exactly once";
    }
    // 8 and 10: left in the queue for the unload.
    return notify(0, "late", "x") == SENT ? "" : "not queued";
}

}

// Scenarios (see tests/shim.rs):
//   0 quit, the plugin drops its devices in unload
//   1 quit, the plugin keeps its devices; the shim must remove them
//   2 disabled while OpenRGB runs (pages drop on unregistration)
//   3 a device removed while the plugin runs, then quit
//   4 modes
//   5 to 10 notifications, with fake_tray.cpp as the desktop's tray
//   11 messages between plugins (the plugin writes to itself)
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
    auto notify   = reinterpret_cast<Notify>(lib.resolve("shim_test_notify"));
    auto refill   = reinterpret_cast<void (*)()>(lib.resolve("shim_test_refill_notifications"));
    if(set_keep == nullptr || drop_one == nullptr || notify == nullptr || refill == nullptr)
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

    if(scenario == 4)
    {
        const std::string problem = checkModes(lib, api);
        if(!problem.empty())
        {
            const std::lock_guard lock(g_mutex);
            violation(problem);
        }
    }

    if(scenario == 11)
    {
        const auto        send    = reinterpret_cast<bool (*)(bool)>(lib.resolve("shim_test_send_message"));
        const auto        take    = reinterpret_cast<int (*)()>(lib.resolve("shim_test_take_messages"));
        const std::string problem = [&]() -> std::string {
            const auto fits = reinterpret_cast<bool (*)(const char*)>(lib.resolve("shim_test_plugin_fits"));
            if(!fits(plugin_path))
            {
                return "the plugin's own library was refused";
            }
            if(!reinterpret_cast<bool (*)()>(lib.resolve("shim_test_reads_schema"))())
            {
                return "the configuration schema did not arrive";
            }
            const QByteArray qt = QLibraryInfo::path(QLibraryInfo::PluginsPath).toUtf8();
#ifdef Q_OS_WIN
            const QByteArray other = qt + "/platforms/qoffscreen.dll";
#else
            const QByteArray other = qt + "/platforms/libqoffscreen.so";
#endif
            if(fits(other.constData()) || fits("does-not-exist.dll"))
            {
                return "a library that is no OpenRGB plugin was accepted";
            }
            settle();
            if(take() % 100 != 1)
            {
                return "the plugin was not told once that it is listed";
            }
            if(send(false))
            {
                return "a message to a plugin that is not loaded was accepted";
            }
            bool sent = false;
            std::thread([&] { sent = send(true); }).join();
            settle();
            if(!sent || take() != 100)
            {
                return "the message did not arrive once and unchanged";
            }
            return send(true) ? "" : "the message for the unload was not queued";
        }();
        if(!problem.empty())
        {
            const std::lock_guard lock(g_mutex);
            violation(problem);
        }
    }

    std::atomic<bool>        stop = false;
    std::atomic<size_t>      sent = 0;
    std::vector<std::thread> senders;
    if((scenario >= 5 && scenario <= 8) || scenario == 10)
    {
        const std::string problem = checkNotifications(scenario, notify, api);
        if(!problem.empty())
        {
            const std::lock_guard lock(g_mutex);
            violation(problem);
        }
    }
    if(scenario == 9)
    {
        FakeTray::get().addIcon(true);
        for(int i = 0; i < 4; i++)
        {
            senders.emplace_back([&] {
                while(!stop)
                {
                    refill();   // without it the limit would keep calls from reaching the shim
                    sent += notify(0, "thread", "x") == SENT ? 1 : 0;
                }
            });
        }
        // Unload in the middle of it, not before the threads run.
        for(int i = 0; i < 2000 && sent < 200; i++)
        {
            std::this_thread::sleep_for(std::chrono::milliseconds(1));
        }
        if(sent < 200)
        {
            const std::lock_guard lock(g_mutex);
            violation("the sending threads did not reach the shim");
        }
    }

    const bool quitting = scenario != 2;
    if(quitting)
    {
        api->quit();
    }
    plugin->Unload();
    if(scenario >= 5 && notify(0, "after", "x") != UNLOADING)
    {
        const std::lock_guard lock(g_mutex);
        violation("a notification was accepted after the unload");
    }
    if(scenario == 11)
    {
        settle();
        const auto take = reinterpret_cast<int (*)()>(lib.resolve("shim_test_take_messages"));
        const auto send = reinterpret_cast<bool (*)(bool)>(lib.resolve("shim_test_send_message"));
        if(take() != 0 || send(true) || !qApp->property("openrgb_rs_plugins").toMap().isEmpty())
        {
            const std::lock_guard lock(g_mutex);
            violation("the plugin is still reachable after the unload");
        }
    }
    if(scenario == 10)
    {
        // As OpenRGB does: the loader deletes the plugin object and unloads the library while the
        // notification is still queued. Nothing of the plugin may be called from here on.
        const QPointer<QObject> object(loader.instance());
        lib.unload();
        loader.unload();
        if(!object.isNull())
        {
            const std::lock_guard lock(g_mutex);
            violation("the plugin object was not deleted");
        }
    }
    settle();
    stop = true;
    for(std::thread& t : senders)
    {
        t.join();
    }
    if(scenario >= 8 && !FakeTray::get().shown().empty())
    {
        const std::lock_guard lock(g_mutex);
        violation("a notification was shown after the unload");
    }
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
