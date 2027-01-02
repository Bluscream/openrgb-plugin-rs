// SPDX-License-Identifier: 0BSD
//
// RustPlugin: messages between Rust plugins. Every plugin is its own library with its own copy of
// this class, perhaps from another SDK version, so they meet in Qt only: loaded plugins are listed
// in a property of the application object (settings key -> QObject*), and are called through
// their slots by name.
#include "RustPlugin.h"

#include <QCoreApplication>
#include <QVariantMap>

#include <algorithm>

namespace
{
constexpr const char* REGISTRY = "openrgb_rs_plugins";

QVariantMap registry()
{
    QCoreApplication* app = QCoreApplication::instance();
    return app == nullptr ? QVariantMap() : app->property(REGISTRY).toMap();
}
}

// GUI thread, from Load() and Unload().
void RustPlugin::announce(bool present)
{
    QCoreApplication* app = QCoreApplication::instance();
    if(app == nullptr)
    {
        return;
    }
    const QString key     = QString::fromStdString(settingsKey_);
    QVariantMap   plugins = registry();
    if(present)
    {
        // A second copy of a plugin does not take over the address of the first.
        if(!plugins.contains(key))
        {
            plugins.insert(key, QVariant::fromValue<QObject*>(this));
        }
    }
    else if(plugins.value(key).value<QObject*>() == this)   // not a second copy of the plugin
    {
        plugins.remove(key);
    }
    app->setProperty(REGISTRY, plugins);
    const QStringList keys = plugins.keys();
    for(const QVariant& entry : plugins)
    {
        QMetaObject::invokeMethod(entry.value<QObject*>(), "orgbRsPluginsChanged", Qt::DirectConnection,
                                  Q_ARG(QStringList, keys));
    }
}

void RustPlugin::orgbRsPluginsChanged(const QStringList& keys)
{
    {
        const std::lock_guard lock(pluginsMutex_);
        plugins_.clear();
        for(const QString& key : keys)
        {
            plugins_.push_back(key.toStdString());
        }
    }
    // Queued: the plugin that is being loaded or unloaded finishes first.
    runOnGui([this] {
        if(loaded_)
        {
            orgb_rs_plugins_changed(rust_);
        }
    }, false);
}

void RustPlugin::orgbRsMessage(const QString& from, const QString& topic, const QByteArray& json)
{
    if(loaded_)
    {
        orgb_rs_message(rust_, from.toUtf8().constData(), topic.toUtf8().constData(), json.constData());
    }
}

std::string RustPlugin::pluginsJson()
{
    const std::lock_guard lock(pluginsMutex_);
    return nlohmann::json(plugins_).dump();
}

// Any thread. True when queued for a plugin that is loaded now.
bool RustPlugin::sendMessage(const char* to, const char* topic, const char* json)
{
    if(!loaded_ || to == nullptr || topic == nullptr || json == nullptr)
    {
        return false;
    }
    {
        const std::lock_guard lock(pluginsMutex_);
        if(std::find(plugins_.begin(), plugins_.end(), to) == plugins_.end())
        {
            return false;
        }
    }
    const QString    target = QString::fromUtf8(to);
    const QString    from   = QString::fromStdString(settingsKey_);
    const QString    name   = QString::fromUtf8(topic);
    const QByteArray data(json);
    runOnGui([target, from, name, data] {
        // Looked up again: the target may have been unloaded since.
        if(auto* plugin = registry().value(target).value<QObject*>())
        {
            QMetaObject::invokeMethod(plugin, "orgbRsMessage", Qt::DirectConnection, Q_ARG(QString, from),
                                      Q_ARG(QString, name), Q_ARG(QByteArray, data));
        }
    }, false);
    return true;
}
