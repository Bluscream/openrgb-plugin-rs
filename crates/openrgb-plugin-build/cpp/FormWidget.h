// SPDX-License-Identifier: GPL-2.0-or-later
//
// Renders a Rust plugin's settings tab from JSON (openrgb_plugin::ui::Form) and reports
// user input back as JSON events, so Rust plugins need no Qt bindings for their UI.
#pragma once

#include <QWidget>

#include <nlohmann/json.hpp>

#include <functional>
#include <map>
#include <string>

class QLayout;
class QTableWidget;

class FormWidget : public QWidget
{
public:
    using EventSink = std::function<void(const std::string& event_json)>;

    FormWidget(const nlohmann::json& form, EventSink sink, QWidget* parent = nullptr);

    // Partial update from Rust: {"id": ..., "text"|"value"|"rows"|"enabled": ...}. GUI thread only.
    void apply(const nlohmann::json& update);

private:
    void           build(const nlohmann::json& items, QLayout* layout, QWidget* parent);
    QWidget*       buildItem(const nlohmann::json& item, QWidget* parent);
    QWidget*       buildContainer(const nlohmann::json& item, bool horizontal, QWidget* parent);
    void           fillTable(QTableWidget* table, const nlohmann::json& rows);
    void           emitEvent(const std::string& id, const std::string& event, nlohmann::json extra = {});
    nlohmann::json values() const;

    EventSink                       sink_;
    std::map<std::string, QWidget*> widgets_;
    bool                            filling_ = false;
};
