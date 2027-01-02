// SPDX-License-Identifier: 0BSD
#include "FormWidget.h"

#include "FormHelpers.h"

#include <QBoxLayout>
#include <QCheckBox>
#include <QComboBox>
#include <QDoubleSpinBox>
#include <QFormLayout>
#include <QGroupBox>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QSpinBox>
#include <QTabWidget>
#include <QTableWidget>
#include <QToolButton>
#include <QVBoxLayout>

#include <algorithm>

using namespace orgb_form;

namespace
{
QString qs(const nlohmann::json& j, const char* key)
{
    return QString::fromStdString(j.value(key, std::string()));
}

bool stretches(const nlohmann::json& item)
{
    return item.value("stretch", false);
}

bool anyStretches(const nlohmann::json& items)
{
    return std::any_of(items.begin(), items.end(), stretches);
}

// Kinds that get a row label in form layouts.
bool labelled(const std::string& kind)
{
    static const char* kinds[] = {"text", "password", "int", "slider", "float", "combo",
                                  "color", "colors", "text_area", "range"};
    return std::any_of(std::begin(kinds), std::end(kinds), [&](const char* k) { return kind == k; });
}

// Kinds that keep their natural width in vertical stacks.
bool compact(const std::string& kind)
{
    return kind == "button" || kind == "menu" || kind == "toggle" || kind == "tool" || kind == "color";
}

// Kinds that fill their cell in grid-like (fill_fields) panels.
bool fills(const std::string& kind)
{
    static const char* kinds[] = {"text", "password", "int", "float", "combo", "button", "menu", "canvas"};
    return std::any_of(std::begin(kinds), std::end(kinds), [&](const char* k) { return kind == k; });
}
}

FormWidget::FormWidget(const nlohmann::json& form, EventSink sink, bool live_events, QWidget* parent)
    : QWidget(parent)
    , sink_(std::move(sink))
    , live_(live_events)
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
    auto*      form = qobject_cast<QFormLayout*>(layout);
    auto*      box  = qobject_cast<QBoxLayout*>(layout);
    const bool fill = layout->property(FILL_FIELDS).toBool();

    for(const auto& item : items)
    {
        QWidget* w = buildItem(item, parent);
        if(w == nullptr)
        {
            continue;
        }
        const std::string kind    = item.value("kind", std::string());
        const QString     label   = qs(item, "label");
        const bool        stretch = stretches(item);

        if(fill && fills(kind))
        {
            w->setSizePolicy(QSizePolicy::Expanding, w->sizePolicy().verticalPolicy());
        }
        else if(stretch && compact(kind) && box != nullptr && box->direction() == QBoxLayout::LeftToRight)
        {
            w->setSizePolicy(QSizePolicy::Expanding, w->sizePolicy().verticalPolicy());
        }

        if(form != nullptr)
        {
            const bool row_label = labelled(kind) || (kind == "panel" && !label.isEmpty());
            if(row_label)
            {
                form->addRow(label, w);
            }
            else
            {
                // Grid-like panels let unlabelled items span both columns.
                fill ? form->addRow(w) : form->addRow(QString(), w);
            }
        }
        else if(box != nullptr)
        {
            const bool    horizontal = box->direction() == QBoxLayout::LeftToRight;
            Qt::Alignment align;
            int           factor = stretch ? 1 : 0;
            if(fill && horizontal)
            {
                // A grid row: equal cells, the full height; fixed-width items sit centred
                // (vertical sliders) or at the start of their cell.
                factor = 1;
                if(kind == "slider" && item.value("vertical", false))
                {
                    align = Qt::AlignHCenter;
                }
                else if(!fills(kind) && (compact(kind) || kind == "check" || kind == "label"))
                {
                    align = Qt::AlignLeft;
                }
            }
            else if(horizontal && !stretch && !item.value("fill", false))
            {
                align = Qt::AlignTop;   // compact column next to a taller one
            }
            else if(!horizontal && compact(kind) && !fill)
            {
                align = Qt::AlignLeft;  // buttons keep their natural width
            }
            box->addWidget(w, factor, align);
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
        auto*      group  = new QGroupBox(qs(item, "title"), parent);
        const bool asForm = item.value("form", false);
        QLayout*   inner  = asForm ? static_cast<QLayout*>(new QFormLayout(group)) : new QVBoxLayout(group);
        build(item.value("items", nlohmann::json::array()), inner, group);
        w = group;
    }
    else if(kind == "columns" || kind == "stack")
    {
        w = buildContainer(item, kind == "columns", parent);
    }
    else if(kind == "label" && parent != nullptr && parent->property(ELIDE).toBool())
    {
        w = new ElideLabel(qs(item, "text"), parent);
    }
    else if(kind == "label")
    {
        auto* l = new QLabel(qs(item, "text"), parent);
        l->setWordWrap(true);
        l->setOpenExternalLinks(true);
        w = l;
    }
    else if(kind == "panel")
    {
        w = buildPanel(item, parent);
    }
    else if(kind == "scroll")
    {
        w = buildScroll(item, parent);
    }
    else if(kind == "split")
    {
        w = buildSplit(item, parent);
    }
    else if(kind == "tabs")
    {
        w = buildTabs(item, parent);
    }
    else if(kind == "menu")
    {
        w = buildMenu(item, parent);
    }
    else if(kind == "table")
    {
        w = buildTable(item, parent);
    }
    else if(kind == "text" || kind == "password" || kind == "int" || kind == "check" || kind == "button")
    {
        w = buildLegacyInput(item, kind, parent);
    }
    else
    {
        w = buildInput(item, kind, parent);
    }

    if(w != nullptr)
    {
        if(item.contains("tooltip"))
        {
            w->setToolTip(qs(item, "tooltip"));
            // Symbol-only buttons read their tooltip to screen readers and UI automation.
            if(!qs(item, "tooltip").isEmpty() && (kind == "tool" || kind == "toggle"))
            {
                w->setAccessibleName(qs(item, "tooltip"));
            }
        }
        if(!id.empty())
        {
            // Exposed as the UI Automation id, so tests and tools can address items by id.
            w->setObjectName(QString::fromStdString(id));
            widgets_[id] = Entry{w, kind};
        }
    }
    return w;
}

void FormWidget::purge()
{
    for(auto it = widgets_.begin(); it != widgets_.end();)
    {
        it = it->second.widget.isNull() ? widgets_.erase(it) : std::next(it);
    }
}

bool FormWidget::apply(const nlohmann::json& update)
{
    const auto it = widgets_.find(update.value("id", std::string()));
    if(it == widgets_.end() || it->second.widget.isNull())
    {
        return false;
    }
    const Entry entry = it->second;
    QWidget*    w     = entry.widget;
    applying_++;

    if(update.contains("enabled"))
    {
        w->setEnabled(update.value("enabled", true));
    }
    if(update.contains("visible"))
    {
        w->setVisible(update.value("visible", true));
    }
    if(update.contains("tooltip"))
    {
        w->setToolTip(qs(update, "tooltip"));
    }
    if(update.contains("label"))
    {
        applyLabel(entry, update.value("label", std::string()));
    }
    if(update.contains("text"))
    {
        if(auto* l = qobject_cast<QLabel*>(w))
        {
            l->setText(qs(update, "text"));
        }
    }
    if(update.contains("options"))
    {
        applyOptions(entry, update["options"]);
    }
    if(update.contains("value"))
    {
        applyValue(entry, update["value"]);
    }
    if(update.contains("rows"))
    {
        if(auto* t = qobject_cast<QTableWidget*>(w))
        {
            fillTable(t, update["rows"]);
        }
    }
    if(update.contains("alerts"))
    {
        if(auto* t = qobject_cast<QTableWidget*>(w))
        {
            markAlerts(t, update["alerts"]);
        }
    }
    if(update.contains("items"))
    {
        replaceItems(w, update["items"]);
    }
    if(auto* tabs = qobject_cast<QTabWidget*>(w))
    {
        if(update.contains("pages"))
        {
            updatePages(tabs, update["pages"]);
        }
        if(update.contains("current"))
        {
            setCurrentPage(tabs, update.value("current", std::string()));
        }
    }

    applying_--;
    purge();
    return true;
}

bool FormWidget::setImage(const std::string& id, const QImage& image)
{
    const auto it = widgets_.find(id);
    if(it == widgets_.end() || it->second.widget.isNull())
    {
        return false;
    }
    if(auto* canvas = dynamic_cast<CanvasWidget*>(it->second.widget.data()))
    {
        canvas->setImage(image);
    }
    return true;
}

nlohmann::json FormWidget::values() const
{
    nlohmann::json v = nlohmann::json::object();
    for(const auto& [id, entry] : widgets_)
    {
        if(entry.widget.isNull())
        {
            continue;
        }
        nlohmann::json value = valueOf(entry);
        if(!value.is_null())
        {
            v[id] = std::move(value);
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

void FormWidget::emitChanged(const std::string& id, nlohmann::json value)
{
    if(applying_ == 0)
    {
        emitEvent(id, "changed", {{"value", std::move(value)}});
    }
}
