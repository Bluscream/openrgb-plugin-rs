// SPDX-License-Identifier: 0BSD
//
// Renders a Rust plugin's settings tab (or a window) from JSON (openrgb_plugin::ui::Form) and
// reports user input back as JSON events, so Rust plugins need no Qt bindings for their UI.
//
// FormWidget.cpp: building, updates and values; FormInputs.cpp: input kinds;
// FormContainers.cpp: panels, tabs and menus; FormHelpers.{h,cpp}: custom widget classes.
#pragma once

#include <QPointer>
#include <QWidget>

#include <nlohmann/json.hpp>

#include <functional>
#include <map>
#include <string>

class QImage;
class QLayout;
class QTableWidget;
class QTabWidget;

// Layout property marking a grid-like (fill_fields) panel.
inline constexpr const char* FILL_FIELDS = "orgb_fill_fields";
// Widget property marking a panel whose labels are elided (Panel.elide).
inline constexpr const char* ELIDE = "orgb_elide";

class FormWidget : public QWidget
{
public:
    using EventSink = std::function<void(const std::string& event_json)>;

    // live_events: legacy inputs (text, password, int, check) also report "changed".
    FormWidget(const nlohmann::json& form, EventSink sink, bool live_events, QWidget* parent = nullptr);

    // Partial update from Rust (see openrgb_plugin::ui::Update). GUI thread only. Returns
    // whether this form has an item with the update's id.
    bool apply(const nlohmann::json& update);

    // Shows an image in a canvas item. GUI thread only. Returns whether the canvas exists here.
    bool setImage(const std::string& id, const QImage& image);

    // Reports an event for an item of this form; extra fields are merged into the JSON.
    void emitEvent(const std::string& id, const std::string& event, nlohmann::json extra = {});

    // An input changed: reports "changed" with its new value unless Rust caused the change.
    void emitChanged(const std::string& id, nlohmann::json value);

private:
    struct Entry
    {
        QPointer<QWidget> widget;
        std::string       kind;
    };

    void           build(const nlohmann::json& items, QLayout* layout, QWidget* parent);
    QWidget*       buildItem(const nlohmann::json& item, QWidget* parent);
    QWidget*       buildContainer(const nlohmann::json& item, bool horizontal, QWidget* parent);
    QWidget*       buildLegacyInput(const nlohmann::json& item, const std::string& kind, QWidget* parent);
    QWidget*       buildInput(const nlohmann::json& item, const std::string& kind, QWidget* parent);
    QWidget*       buildPanel(const nlohmann::json& item, QWidget* parent);
    QWidget*       buildScroll(const nlohmann::json& item, QWidget* parent);
    QWidget*       buildSplit(const nlohmann::json& item, QWidget* parent);
    QWidget*       buildTabs(const nlohmann::json& item, QWidget* parent);
    QWidget*       buildMenu(const nlohmann::json& item, QWidget* parent);
    QWidget*       buildTable(const nlohmann::json& item, QWidget* parent);
    QWidget*       buildPage(const nlohmann::json& page, QWidget* parent);
    QWidget*       buildHeader(const nlohmann::json& page, QWidget* parent);
    void           fillTable(QTableWidget* table, const nlohmann::json& rows);
    void           markAlerts(QTableWidget* table, const nlohmann::json& alerts);
    void           replaceItems(QWidget* container, const nlohmann::json& items);
    void           updatePages(QTabWidget* tabs, const nlohmann::json& pages);
    void           setCurrentPage(QTabWidget* tabs, const std::string& key);
    void           applyValue(const Entry& entry, const nlohmann::json& value);
    void           applyOptions(const Entry& entry, const nlohmann::json& options);
    void           applyLabel(const Entry& entry, const std::string& label);
    nlohmann::json valueOf(const Entry& entry) const;
    nlohmann::json values() const;
    void           purge();

    EventSink                    sink_;
    bool                         live_;
    std::map<std::string, Entry> widgets_;
    int                          applying_ = 0;   // > 0 while Rust's updates are applied
};
