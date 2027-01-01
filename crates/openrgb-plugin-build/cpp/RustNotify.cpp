// SPDX-License-Identifier: 0BSD
//
// RustPlugin: desktop notifications. They go through the tray icon OpenRGB already has; the
// plugin never adds one of its own.
#include "RustPlugin.h"

#include <QApplication>
#include <QIcon>
#include <QPixmap>
#include <QSystemTrayIcon>

namespace
{
// OpenRGB's tray icon is a child of its main window (OpenRGBDialog). GUI thread only.
QSystemTrayIcon* hostTrayIcon()
{
    QSystemTrayIcon* other = nullptr;
    for(QWidget* window : QApplication::topLevelWidgets())
    {
        auto* icon = window->findChild<QSystemTrayIcon*>(QString(), Qt::FindDirectChildrenOnly);
        if(icon != nullptr && window->inherits("OpenRGBDialog"))
        {
            return icon;
        }
        other = other != nullptr ? other : icon;
    }
    return other;   // a build that renamed the window
}

QSystemTrayIcon::MessageIcon messageIcon(const std::string& severity)
{
    if(severity == "error") return QSystemTrayIcon::Critical;
    if(severity == "warning") return QSystemTrayIcon::Warning;
    return QSystemTrayIcon::Information;
}
}

// Any thread. Only queues the notification: true does not mean that it was shown; if it cannot
// be, showNotification logs why.
bool RustPlugin::notify(const char* json)
{
    try
    {
        const nlohmann::json spec = nlohmann::json::parse(json ? json : "", nullptr, false);
        if(!loaded_ || !spec.is_object() || qobject_cast<QApplication*>(QCoreApplication::instance()) == nullptr)
        {
            return false;
        }
        const std::string title    = spec.value("title", std::string());
        const std::string text     = spec.value("text", std::string());
        const std::string severity = spec.value("severity", std::string());
        // Dropped by Qt if this object is destroyed first.
        runOnGui([this, title, text, severity] {
            try
            {
                showNotification(title, text, severity);
            }
            catch(...)
            {
                // Out of memory: lose the notification, not OpenRGB (Qt's event loop would end it).
            }
        }, false);
        return true;
    }
    catch(...)
    {
        return false;   // must not cross into Rust
    }
}

void RustPlugin::showNotification(const std::string& title, const std::string& text, const std::string& severity)
{
    if(!loaded_)
    {
        return;   // queued before the plugin was unloaded
    }
    QSystemTrayIcon* tray    = hostTrayIcon();
    const char*      problem = nullptr;
    if(tray == nullptr)
    {
        problem = "OpenRGB has no tray icon";
    }
    else if(!tray->isVisible())
    {
        problem = "OpenRGB's tray icon is hidden";
    }
    else if(!QSystemTrayIcon::isSystemTrayAvailable())
    {
        problem = "the desktop has no system tray";
    }
    else if(!QSystemTrayIcon::supportsMessages())
    {
        problem = "the desktop does not show notifications from tray icons";
    }
    if(problem != nullptr)
    {
        constexpr uint32_t WARNING = 2;   // openrgb_plugin::LogLevel
        log(WARNING, ("[" + pluginName_ + "] Notification not shown: " + problem).c_str());
        return;
    }

    const QString heading = QString::fromStdString(title.empty() ? pluginName_ : title);
    QString       body    = QString::fromStdString(text);
#ifdef Q_OS_WIN
    // The plugin's icon tells the user who is talking; warnings and errors keep the system's.
    if(severity == "info")
    {
        const QImage own = GetPluginInfo().Icon;
        if(!own.isNull())
        {
            tray->showMessage(heading, body, QIcon(QPixmap::fromImage(own)));
            return;
        }
    }
#elif !defined(Q_OS_MACOS)
    // freedesktop notification servers read the body as markup; the API promises plain text.
    body = body.toHtmlEscaped();
#endif
    tray->showMessage(heading, body, messageIcon(severity));
}
