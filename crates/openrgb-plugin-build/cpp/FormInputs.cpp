// SPDX-License-Identifier: 0BSD
//
// FormWidget: input kinds, their values and value updates.
#include "FormWidget.h"

#include "FormHelpers.h"

#include <QCheckBox>
#include <QComboBox>
#include <QDoubleSpinBox>
#include <QFontDatabase>
#include <QHeaderView>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QSpinBox>
#include <QTableWidget>
#include <QToolButton>

#include <algorithm>
#include <limits>

using namespace orgb_form;

namespace
{
QString qs(const nlohmann::json& j, const char* key)
{
    return QString::fromStdString(j.value(key, std::string()));
}

// Text inputs get a usable width even in a compact column (URLs, tokens).
constexpr int MIN_TEXT_WIDTH = 260;

int clampInt(const nlohmann::json& j, const char* key, int fallback)
{
    const auto v = j.value(key, static_cast<int64_t>(fallback));
    return static_cast<int>(std::clamp<int64_t>(v, std::numeric_limits<int>::min(), std::numeric_limits<int>::max()));
}

std::vector<QColor> colorsOf(const nlohmann::json& list)
{
    std::vector<QColor> out;
    if(list.is_array())
    {
        for(const auto& c : list)
        {
            out.push_back(colorFromHex(c.is_string() ? c.get<std::string>() : std::string()));
        }
    }
    return out;
}

nlohmann::json hexList(const std::vector<QColor>& colors)
{
    nlohmann::json out = nlohmann::json::array();
    for(const QColor& c : colors)
    {
        out.push_back(colorToHex(c).toStdString());
    }
    return out;
}

void fillList(QListWidget* list, const nlohmann::json& rows)
{
    list->clear();
    for(const auto& row : rows)
    {
        auto* entry = new QListWidgetItem(qs(row, "text"), list);
        entry->setData(Qt::UserRole, qs(row, "key"));
    }
}

void selectListKey(QListWidget* list, const std::string& key)
{
    list->setCurrentRow(-1);
    for(int i = 0; i < list->count(); i++)
    {
        if(list->item(i)->data(Qt::UserRole).toString().toStdString() == key)
        {
            list->setCurrentRow(i);
        }
    }
}
}

QWidget* FormWidget::buildLegacyInput(const nlohmann::json& item, const std::string& kind, QWidget* parent)
{
    const std::string id = item.value("id", std::string());
    if(kind == "text" || kind == "password")
    {
        auto* e = new QLineEdit(qs(item, "value"), parent);
        e->setPlaceholderText(qs(item, "placeholder"));
        if(kind == "password")
        {
            e->setEchoMode(QLineEdit::Password);
        }
        e->setMinimumWidth(MIN_TEXT_WIDTH);
        if(live_)
        {
            connect(e, &QLineEdit::textEdited, this, [this, id](const QString& t) { emitChanged(id, t.toStdString()); });
        }
        return e;
    }
    if(kind == "int")
    {
        auto* s = new QSpinBox(parent);
        s->setRange(clampInt(item, "min", 0), clampInt(item, "max", 100));
        s->setSingleStep(clampInt(item, "step", 1));
        s->setSuffix(qs(item, "suffix"));
        s->setValue(clampInt(item, "value", 0));
        // A number needs no full row; Fixed also keeps QFormLayout from growing it.
        s->setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Fixed);
        s->setMinimumWidth(s->sizeHint().width() + 24);
        if(live_)
        {
            connect(s, qOverload<int>(&QSpinBox::valueChanged), this, [this, id](int v) { emitChanged(id, v); });
        }
        return s;
    }
    if(kind == "check")
    {
        auto* c = new QCheckBox(qs(item, "label"), parent);
        c->setChecked(item.value("value", false));
        if(live_)
        {
            connect(c, &QCheckBox::toggled, this, [this, id](bool v) { emitChanged(id, v); });
        }
        return c;
    }
    auto* b = new QPushButton(qs(item, "label"), parent);
    connect(b, &QPushButton::clicked, this, [this, id] { emitEvent(id, "clicked"); });
    b->setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Fixed);
    b->setMinimumWidth(b->sizeHint().width() + 24);
    return b;
}

QWidget* FormWidget::buildInput(const nlohmann::json& item, const std::string& kind, QWidget* parent)
{
    const std::string id = item.value("id", std::string());
    if(kind == "slider")
    {
        auto* s = new ValueSlider(item.value("vertical", false) ? Qt::Vertical : Qt::Horizontal, parent);
        s->setRange(clampInt(item, "min", 0), clampInt(item, "max", 100));
        s->setSingleStep(clampInt(item, "step", 1));
        s->setPageStep(std::max(1, (s->maximum() - s->minimum()) / 10));
        s->setValue(clampInt(item, "value", 0));
        connect(s, &QSlider::valueChanged, this, [this, id](int v) { emitChanged(id, v); });
        return s;
    }
    if(kind == "float")
    {
        auto* s = new QDoubleSpinBox(parent);
        s->setDecimals(item.value("decimals", 2));
        s->setRange(item.value("min", 0.0), item.value("max", 99.99));
        s->setSingleStep(item.value("step", 0.01));
        s->setSuffix(qs(item, "suffix"));
        s->setValue(item.value("value", 0.0));
        s->setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Fixed);
        s->setMinimumWidth(s->sizeHint().width() + 24);
        connect(s, qOverload<double>(&QDoubleSpinBox::valueChanged), this, [this, id](double v) { emitChanged(id, v); });
        return s;
    }
    if(kind == "combo")
    {
        auto* c = new QComboBox(parent);
        for(const auto& o : item.value("options", nlohmann::json::array()))
        {
            c->addItem(QString::fromStdString(o.is_string() ? o.get<std::string>() : o.dump()));
        }
        c->setCurrentIndex(clampInt(item, "value", 0));
        connect(c, qOverload<int>(&QComboBox::currentIndexChanged), this, [this, id](int v) { emitChanged(id, v); });
        return c;
    }
    if(kind == "color")
    {
        auto* b = new ColorButton(parent);
        b->setColor(colorFromHex(item.value("value", std::string("#000000"))));
        b->onChanged = [this, id](const QColor& c) { emitChanged(id, colorToHex(c).toStdString()); };
        return b;
    }
    if(kind == "colors")
    {
        auto* l = new ColorListWidget(clampInt(item, "min", 1), clampInt(item, "max", 1), parent);
        l->setColors(colorsOf(item.value("value", nlohmann::json::array())));
        l->onChanged = [this, id, l] { emitChanged(id, hexList(l->colors())); };
        return l;
    }
    if(kind == "text_area")
    {
        auto* t = new QPlainTextEdit(parent);
        t->setPlainText(qs(item, "value"));
        t->setPlaceholderText(qs(item, "placeholder"));
        t->setReadOnly(item.value("read_only", false));
        if(item.value("monospace", false))
        {
            t->setFont(QFontDatabase::systemFont(QFontDatabase::FixedFont));
            t->setLineWrapMode(QPlainTextEdit::NoWrap);
            t->setTabStopDistance(4 * t->fontMetrics().horizontalAdvance(' '));
        }
        std::vector<RegexHighlighter::Rule> rules;
        for(const auto& h : item.value("highlight", nlohmann::json::array()))
        {
            QTextCharFormat format;
            format.setForeground(colorFromHex(h.value("color", std::string("#000000"))));
            if(h.value("bold", false))
            {
                format.setFontWeight(QFont::Bold);
            }
            rules.push_back({QRegularExpression(qs(h, "pattern")), format});
        }
        if(!rules.empty())
        {
            new RegexHighlighter(std::move(rules), t->document());
        }
        connect(t, &QPlainTextEdit::textChanged, this, [this, id, t] { emitChanged(id, t->toPlainText().toStdString()); });
        return t;
    }
    if(kind == "canvas")
    {
        auto* c = new CanvasWidget(item.value("scale", false), item.value("interactive", false), parent);
        c->setMinimumSize(clampInt(item, "width", 0), clampInt(item, "height", 0));
        c->setFill(item.value("fill", false));
        c->onMouse = [this, id](const char* phase, int x, int y) {
            emitEvent(id, "mouse", {{"key", phase}, {"value", {{"x", x}, {"y", y}}}});
        };
        return c;
    }
    if(kind == "list")
    {
        auto* l = new QListWidget(parent);
        fillList(l, item.value("rows", nlohmann::json::array()));
        selectListKey(l, item.value("value", std::string()));
        connect(l, &QListWidget::currentRowChanged, this, [this, id, l](int row) {
            const QListWidgetItem* entry = l->item(row);
            emitChanged(id, entry ? entry->data(Qt::UserRole).toString().toStdString() : std::string());
        });
        return l;
    }
    if(kind == "tool")
    {
        auto* t = new QToolButton(parent);
        t->setText(qs(item, "label"));
        t->setFont(namedFont(item.value("font", std::string()), t->font()));
        connect(t, &QToolButton::clicked, this, [this, id] { emitEvent(id, "clicked"); });
        return t;
    }
    if(kind == "toggle")
    {
        auto* t = new QToolButton(parent);
        t->setText(qs(item, "label"));
        t->setFont(namedFont(item.value("font", std::string()), t->font()));
        t->setCheckable(true);
        t->setChecked(item.value("value", false));
        connect(t, &QToolButton::toggled, this, [this, id](bool v) { emitChanged(id, v); });
        return t;
    }
    if(kind == "range")
    {
        auto* r = new RangeWidget(clampInt(item, "min", 0), clampInt(item, "max", 100), parent);
        r->setValues(clampInt(item, "low", 0), clampInt(item, "high", 100));
        r->onChanged = [this, id, r] { emitChanged(id, nlohmann::json::array({r->low(), r->high()})); };
        return r;
    }
    if(kind == "font")
    {
        const std::string data = item.value("data", std::string());
        registerFont(item.value("name", std::string()), QByteArray::fromBase64(QByteArray::fromStdString(data)),
                     clampInt(item, "size", 0));
    }
    return nullptr;
}

QWidget* FormWidget::buildTable(const nlohmann::json& item, QWidget* parent)
{
    const std::string id = item.value("id", std::string());
    auto*             t  = new QTableWidget(parent);
    QStringList       headers;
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
    t->setSelectionMode(QAbstractItemView::SingleSelection);
    t->setSelectionBehavior(QAbstractItemView::SelectRows);
    t->setEditTriggers(QAbstractItemView::NoEditTriggers);
    fillTable(t, item.value("rows", nlohmann::json::array()));
    // A click on a row (not on its checkbox column) reports the row's key.
    connect(t, &QTableWidget::cellClicked, this, [this, t, id](int row, int column) {
        const QTableWidgetItem* cell = t->item(row, column);
        const bool checkColumn = column == 0 && cell != nullptr && (cell->flags() & Qt::ItemIsUserCheckable);
        if(cell == nullptr || checkColumn)
        {
            return;
        }
        emitEvent(id, "clicked", {{"key", cell->data(Qt::UserRole).toString().toStdString()}});
    });
    connect(t, &QTableWidget::cellChanged, this, [this, t, id](int row, int column) {
        const QTableWidgetItem* cell = t->item(row, column);
        if(applying_ > 0 || column != 0 || cell == nullptr)
        {
            return;
        }
        emitEvent(id, "toggled", {{"key", cell->data(Qt::UserRole).toString().toStdString()},
                                  {"checked", cell->checkState() == Qt::Checked}});
    });
    return t;
}

// Row: {"key": "...", "checked": bool (optional), "cells": ["...", ...], "tooltip": "..."}.
// A row with "checked" gets a checkbox in the first column.
void FormWidget::fillTable(QTableWidget* table, const nlohmann::json& rows)
{
    applying_++;
    table->setRowCount(static_cast<int>(rows.size()));
    int r = 0;
    for(const auto& row : rows)
    {
        const auto cells    = row.value("cells", std::vector<std::string>());
        const bool hasCheck = row.contains("checked");
        int        col      = 0;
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
            auto* text = new QTableWidgetItem(QString::fromStdString(cell));
            text->setToolTip(qs(row, "tooltip"));
            text->setData(Qt::UserRole, qs(row, "key"));   // reported by "clicked"
            table->setItem(r, col++, text);
        }
        r++;
    }
    applying_--;
}

// Alert: {"key": row key, "cell": index into "cells"}.
void FormWidget::markAlerts(QTableWidget* table, const nlohmann::json& alerts)
{
    applying_++;
    // Readable on the dark and the light theme.
    const bool   dark = table->palette().color(QPalette::Base).lightness() < 128;
    const QBrush red(dark ? QColor(0xFF, 0x6B, 0x6B) : QColor(0xC6, 0x28, 0x28));
    for(int row = 0; row < table->rowCount(); row++)
    {
        int cell = 0;
        for(int column = 0; column < table->columnCount(); column++)
        {
            QTableWidgetItem* item = table->item(row, column);
            if(item == nullptr || item->flags().testFlag(Qt::ItemIsUserCheckable) && item->data(Qt::CheckStateRole).isValid())
            {
                continue;   // the checkbox is not one of the cells
            }
            const std::string key   = item->data(Qt::UserRole).toString().toStdString();
            const bool        alert = std::any_of(alerts.begin(), alerts.end(), [&](const nlohmann::json& a) {
                return a.value("key", std::string()) == key && a.value("cell", -1) == cell;
            });
            item->setForeground(alert ? red : QBrush());
            cell++;
        }
    }
    applying_--;
}

void FormWidget::applyValue(const Entry& entry, const nlohmann::json& value)
{
    QWidget* w = entry.widget;
    if(entry.kind == "panel" && value.is_boolean())
    {
        setSelected(w, value.get<bool>());   // clickable list rows
        return;
    }
    const QSignalBlocker block(w);   // programmatic changes are not user input
    if(auto* e = qobject_cast<QLineEdit*>(w); e && value.is_string())
    {
        e->setText(QString::fromStdString(value.get<std::string>()));
    }
    else if(auto* s = qobject_cast<QSpinBox*>(w); s && value.is_number())
    {
        s->setValue(value.get<int>());
    }
    else if(auto* d = qobject_cast<QDoubleSpinBox*>(w); d && value.is_number())
    {
        d->setValue(value.get<double>());
    }
    else if(auto* c = qobject_cast<QCheckBox*>(w); c && value.is_boolean())
    {
        c->setChecked(value.get<bool>());
    }
    else if(auto* t = qobject_cast<QToolButton*>(w); t && value.is_boolean())
    {
        t->setChecked(value.get<bool>());
    }
    else if(auto* sl = qobject_cast<QSlider*>(w); sl && value.is_number() && dynamic_cast<RangeWidget*>(w) == nullptr)
    {
        sl->setValue(value.get<int>());
    }
    else if(auto* cb = qobject_cast<QComboBox*>(w); cb && value.is_number())
    {
        cb->setCurrentIndex(value.get<int>());
    }
    else if(auto* pt = qobject_cast<QPlainTextEdit*>(w); pt && value.is_string())
    {
        pt->setPlainText(QString::fromStdString(value.get<std::string>()));
    }
    else if(auto* l = qobject_cast<QListWidget*>(w); l && value.is_string())
    {
        selectListKey(l, value.get<std::string>());
    }
    else if(auto* cl = dynamic_cast<ColorButton*>(w); cl && value.is_string())
    {
        cl->setColor(colorFromHex(value.get<std::string>()));
    }
    else if(auto* cs = dynamic_cast<ColorListWidget*>(w); cs && value.is_array())
    {
        cs->setColors(colorsOf(value));
    }
    else if(auto* r = dynamic_cast<RangeWidget*>(w); r && value.is_array() && value.size() == 2)
    {
        r->setValues(value[0].get<int>(), value[1].get<int>());
    }
}

void FormWidget::applyOptions(const Entry& entry, const nlohmann::json& options)
{
    if(auto* c = qobject_cast<QComboBox*>(entry.widget.data()))
    {
        const QSignalBlocker block(c);
        const int            current = c->currentIndex();
        c->clear();
        for(const auto& o : options)
        {
            c->addItem(QString::fromStdString(o.is_string() ? o.get<std::string>() : o.dump()));
        }
        c->setCurrentIndex(std::min(current, c->count() - 1));
    }
    else if(auto* l = qobject_cast<QListWidget*>(entry.widget.data()))
    {
        const QSignalBlocker block(l);
        fillList(l, options);
    }
}

void FormWidget::applyLabel(const Entry& entry, const std::string& label)
{
    const QString text = QString::fromStdString(label);
    if(auto* b = qobject_cast<QAbstractButton*>(entry.widget.data()))
    {
        b->setText(text);
    }
}

nlohmann::json FormWidget::valueOf(const Entry& entry) const
{
    QWidget* w = entry.widget;
    if(auto* e = qobject_cast<QLineEdit*>(w))
    {
        return e->text().toStdString();
    }
    if(auto* s = qobject_cast<QSpinBox*>(w))
    {
        return s->value();
    }
    if(auto* d = qobject_cast<QDoubleSpinBox*>(w))
    {
        return d->value();
    }
    if(auto* c = qobject_cast<QCheckBox*>(w))
    {
        return c->isChecked();
    }
    if(entry.kind == "toggle")
    {
        return static_cast<QToolButton*>(w)->isChecked();
    }
    if(entry.kind == "tool")
    {
        return nullptr;
    }
    if(auto* r = dynamic_cast<RangeWidget*>(w))   // a QSlider too: before the slider case
    {
        return nlohmann::json::array({r->low(), r->high()});
    }
    if(auto* sl = qobject_cast<QSlider*>(w))
    {
        return sl->value();
    }
    if(auto* cb = qobject_cast<QComboBox*>(w))
    {
        return cb->currentIndex();
    }
    if(auto* pt = qobject_cast<QPlainTextEdit*>(w))
    {
        return pt->toPlainText().toStdString();
    }
    if(auto* l = qobject_cast<QListWidget*>(w))
    {
        const QListWidgetItem* current = l->currentItem();
        return current ? current->data(Qt::UserRole).toString().toStdString() : std::string();
    }
    if(auto* cl = dynamic_cast<ColorButton*>(w))
    {
        return colorToHex(cl->color()).toStdString();
    }
    if(auto* cs = dynamic_cast<ColorListWidget*>(w))
    {
        return hexList(cs->colors());
    }
    return nullptr;
}
