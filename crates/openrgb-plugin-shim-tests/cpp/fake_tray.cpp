// SPDX-License-Identifier: 0BSD
#include "fake_tray.h"

#include <QIcon>
#include <QPixmap>
#include <QSystemTrayIcon>
#include <QWidget>

#include <private/qguiapplication_p.h>
#include <qpa/qplatformsystemtrayicon.h>
#include <qpa/qplatformtheme.h>

namespace
{

class RecordingIcon final : public QPlatformSystemTrayIcon
{
public:
    void  init() override {}
    void  cleanup() override {}
    void  updateIcon(const QIcon&) override {}
    void  updateToolTip(const QString&) override {}
    void  updateMenu(QPlatformMenu*) override {}
    QRect geometry() const override { return {}; }
    bool  isSystemTrayAvailable() const override { return true; }
    bool  supportsMessages() const override { return FakeTray::get().supported; }
    void  showMessage(const QString& title, const QString& text, const QIcon&, MessageIcon icon, int) override
    {
        FakeTray::get().shown_.push_back(std::to_string(static_cast<int>(icon)) + "|" + title.toStdString() + "|"
                                         + text.toStdString());
    }
};

class TrayTheme final : public QPlatformTheme
{
public:
    QPlatformSystemTrayIcon* createPlatformSystemTrayIcon() const override { return new RecordingIcon(); }
};

QWidget* g_window = nullptr;

}

FakeTray::FakeTray()
{
    // The offscreen platform has no tray. Its theme is replaced for the rest of the process.
    QGuiApplicationPrivate::platform_theme = new TrayTheme();
}

FakeTray& FakeTray::get()
{
    static FakeTray tray;
    return tray;
}

void FakeTray::removeIcon()
{
    delete g_window;
    g_window  = nullptr;
    supported = true;
    shown_.clear();
}

void FakeTray::addIcon(bool visible)
{
    removeIcon();
    g_window   = new QWidget();   // never shown, as with --startminimized
    auto* icon = new QSystemTrayIcon(g_window);
    QPixmap pixmap(16, 16);
    pixmap.fill(Qt::red);
    icon->setIcon(QIcon(pixmap));
    icon->setVisible(visible);
}
