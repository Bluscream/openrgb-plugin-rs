// SPDX-License-Identifier: 0BSD
//
// The desktop's tray for the notification tests: a Qt platform theme whose tray icons record
// what QSystemTrayIcon::showMessage asks the desktop to show. Nothing reaches a real desktop.
#pragma once

#include <string>
#include <vector>

// GUI thread only.
class FakeTray
{
public:
    static FakeTray& get();

    // OpenRGB's main window with its tray icon; replaces the one before and clears shown().
    void addIcon(bool visible);
    void removeIcon();

    // "severity|title|text" in the order shown; severity as QPlatformSystemTrayIcon::MessageIcon.
    const std::vector<std::string>& shown() const { return shown_; }

    bool                     supported = true;   // the desktop can show notifications
    std::vector<std::string> shown_;

private:
    FakeTray();
};
