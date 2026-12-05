// SPDX-License-Identifier: GPL-2.0-or-later
#include "FormWidget.h"

#include <QCheckBox>
#include <QFormLayout>
#include <QGroupBox>
#include <QHeaderView>
#include <QLabel>
#include <QLineEdit>
#include <QPushButton>
#include <QSpinBox>
#include <QTableWidget>
#include <QVBoxLayout>

#include <algorithm>

namespace
{
QString qs(const nlohmann::json& j, const char* key)
{
    return QString::fromStdString(j.value(key, std::string()));
}

// Text inputs get a usable width even in a compact column (URLs, tokens).
constexpr int MIN_TEXT_WIDTH = 260;

bool stretches(const nlohmann::json& item)
{
    return item.value("stretch", false);
}

bool anyStretches(const nlohmann::json& items)
{
    return std::any_of(items.begin(), items.end(), stretches);
}
}

FormWidget::FormWidget(const nlohmann::json& form, EventSink sink, QWidget* parent)
    : QWidget(parent)
    , sink_(std::move(sink))
{
    auto* layout = new QVBoxLayout(this);
    const auto items = form.value("items", nlohmann::json::array());
    build(items, layout, this);

    // Keep items at the top unless one of them is meant to take the free space.
    if(!anyStretches(items))
    {
        layout->addStretch(1);
    }
}

void FormWidget::build(const nlohmann::json& items, QLayout* layout, QWidget* parent)
{
    auto* form = qobject_cast<QFormLayout*>(layout);
    auto* box  = qobject_cast<QBoxLayout*>(layout);

    for(const auto& item : items)
    {
        QWidget* w = buildItem(item, parent);
        if(w == nullptr)
        {
            continue;
        }
        const std::string kind  = item.value("kind", std::string());
        const QString     label = qs(item, "label");
        const bool        labelled = kind == "text" || kind == "password" || kind == "int";

        if(form != nullptr)
        {
            labelled ? form->addRow(label, w) : form->addRow(QString(), w);
        }
        else if(box != nullptr)
        {
            const bool       stretch    = stretches(item);
            const bool       horizontal = box->direction() == QBoxLayout::LeftToRight;
            Qt::Alignment    align;
            if(horizontal && !stretch)
            {
                align = Qt::AlignTop;   // compact column next to a taller one
            }
            else if(!horizontal && kind == "button")
            {
                align = Qt::AlignLeft;  // buttons keep their natural width
            }
            box->addWidget(w, stretch ? 1 : 0, align);
        }
    }
}

QWidget* FormWidget::buildContainer(const nlohmann::json& item, bool horizontal, QWidget* parent)
{
    auto* container = new QWidget(parent);
    auto* layout    = new QBoxLayout(horizontal ? QBoxLayout::LeftToRight : QBoxLayout::TopToBottom, container);
    layout->setContentsMargins(0, 0, 0, 0);
    const auto items = item.value("items", nlohmann::json::array());
    build(items, layout, container);
    if(!horizontal && !anyStretches(items))
    {
        layout->addStretch(1);
    }
    return container;
}

QWidget* FormWidget::buildItem(const nlohmann::json& item, QWidget* parent)
{
    const std::string kind = item.value("kind", std::string());
    const std::string id   = item.value("id", std::string());
    QWidget*          w    = nullptr;

    if(kind == "group")
    {
        auto* group = new QGroupBox(qs(item, "title"), parent);
        const bool asForm = item.value("form", false);
        QLayout* inner = asForm ? static_cast<QLayout*>(new QFormLayout(group)) : new QVBoxLayout(group);
        build(item.value("items", nlohmann::json::array()), inner, group);
        w = group;
    }
    else if(kind == "columns" || kind == "stack")
    {
        w = buildContainer(item, kind == "columns", parent);
    }
    else if(kind == "label")
    {
        auto* l = new QLabel(qs(item, "text"), parent);
        l->setWordWrap(true);
        w = l;
    }
    else if(kind == "text" || kind == "password")
    {
        auto* e = new QLineEdit(qs(item, "value"), parent);
        e->setPlaceholderText(qs(item, "placeholder"));
        if(kind == "password")
        {
            e->setEchoMode(QLineEdit::Password);
        }
        e->setMinimumWidth(MIN_TEXT_WIDTH);
        w = e;
    }
    else if(kind == "int")
    {
        auto* s = new QSpinBox(parent);
        s->setRange(item.value("min", 0), item.value("max", 100));
        s->setSingleStep(item.value("step", 1));
        s->setSuffix(qs(item, "suffix"));
        s->setValue(item.value("value", 0));
        // A number needs no full row; Fixed also keeps QFormLayout from growing it.
        s->setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Fixed);
        s->setMinimumWidth(s->sizeHint().width() + 24);
        w = s;
    }
    else if(kind == "check")
    {
        auto* c = new QCheckBox(qs(item, "label"), parent);
        c->setChecked(item.value("value", false));
        w = c;
    }
    else if(kind == "button")
    {
        auto* b = new QPushButton(qs(item, "label"), parent);
        connect(b, &QPushButton::clicked, this, [this, id] { emitEvent(id, "clicked"); });
        b->setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Fixed);
        b->setMinimumWidth(b->sizeHint().width() + 24);
        w = b;
    }
    else if(kind == "table")
    {
        auto* t = new QTableWidget(parent);
        QStringList headers;
        for(const auto& c : item.value("columns", nlohmann::json::array()))
        {
            headers << QString::fromStdString(c.get<std::string>());
        }
        t->setColumnCount(static_cast<int>(headers.size()));
        t->setHorizontalHeaderLabels(headers);
        t->horizontalHeader()->setSectionResizeMode(QHeaderView::ResizeToContents);
        if(headers.size() > 1)
        {
            t->horizontalHeader()->setSectionResizeMode(1, QHeaderView::Stretch);
        }
        t->verticalHeader()->hide();
        t->setSelectionMode(QAbstractItemView::NoSelection);
        t->setEditTriggers(QAbstractItemView::NoEditTriggers);
        fillTable(t, item.value("rows", nlohmann::json::array()));
        connect(t, &QTableWidget::cellChanged, this, [this, t, id](int row, int column) {
            const QTableWidgetItem* cell = t->item(row, column);
            if(filling_ || column != 0 || cell == nullptr)
            {
                return;
            }
            emitEvent(id, "toggled", {{"key", cell->data(Qt::UserRole).toString().toStdString()},
                                      {"checked", cell->checkState() == Qt::Checked}});
        });
        w = t;
    }

    if(w != nullptr)
    {
        w->setToolTip(qs(item, "tooltip"));
        if(!id.empty())
        {
            widgets_[id] = w;
        }
    }
    return w;
}

// Row: {"key": "...", "checked": bool (optional), "cells": ["...", ...], "tooltip": "..."}.
// A row with "checked" gets a checkbox in the first column.
void FormWidget::fillTable(QTableWidget* table, const nlohmann::json& rows)
{
    filling_ = true;
    table->setRowCount(static_cast<int>(rows.size()));
    int r = 0;
    for(const auto& row : rows)
    {
        const auto cells   = row.value("cells", std::vector<std::string>());
        const bool hasCheck = row.contains("checked");
        int        col     = 0;
        if(hasCheck)
        {
            auto* check = new QTableWidgetItem;
            check->setFlags(Qt::ItemIsUserCheckable | Qt::ItemIsEnabled);
            check->setCheckState(row.value("checked", false) ? Qt::Checked : Qt::Unchecked);
            check->setData(Qt::UserRole, qs(row, "key"));
            check->setToolTip(qs(row, "tooltip"));
            table->setItem(r, col++, check);
        }
        for(const auto& cell : cells)
        {
            table->setItem(r, col++, new QTableWidgetItem(QString::fromStdString(cell)));
        }
        r++;
    }
    filling_ = false;
}

void FormWidget::apply(const nlohmann::json& update)
{
    const auto it = widgets_.find(update.value("id", std::string()));
    if(it == widgets_.end())
    {
        return;
    }
    QWidget* w = it->second;

    if(update.contains("enabled"))
    {
        w->setEnabled(update.value("enabled", true));
    }
    if(auto* l = qobject_cast<QLabel*>(w); l != nullptr && update.contains("text"))
    {
        l->setText(qs(update, "text"));
    }
    else if(auto* e = qobject_cast<QLineEdit*>(w); e != nullptr && update.contains("value"))
    {
        e->setText(qs(update, "value"));
    }
    else if(auto* s = qobject_cast<QSpinBox*>(w); s != nullptr && update.contains("value"))
    {
        s->setValue(update.value("value", 0));
    }
    else if(auto* c = qobject_cast<QCheckBox*>(w); c != nullptr && update.contains("value"))
    {
        c->setChecked(update.value("value", false));
    }
    else if(auto* t = qobject_cast<QTableWidget*>(w); t != nullptr && update.contains("rows"))
    {
        fillTable(t, update["rows"]);
    }
}

nlohmann::json FormWidget::values() const
{
    nlohmann::json v = nlohmann::json::object();
    for(const auto& [id, w] : widgets_)
    {
        if(auto* e = qobject_cast<QLineEdit*>(w))
        {
            v[id] = e->text().toStdString();
        }
        else if(auto* s = qobject_cast<QSpinBox*>(w))
        {
            v[id] = s->value();
        }
        else if(auto* c = qobject_cast<QCheckBox*>(w))
        {
            v[id] = c->isChecked();
        }
    }
    return v;
}

void FormWidget::emitEvent(const std::string& id, const std::string& event, nlohmann::json extra)
{
    nlohmann::json e = extra.is_object() ? std::move(extra) : nlohmann::json::object();
    e["id"]          = id;
    e["event"]       = event;
    e["values"]      = values();
    sink_(e.dump());
}
