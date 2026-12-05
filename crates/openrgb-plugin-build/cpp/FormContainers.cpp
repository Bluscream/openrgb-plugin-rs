// SPDX-License-Identifier: GPL-2.0-or-later
//
// FormWidget: panels, scroll areas, tabs and menus.
#include "FormWidget.h"

#include "FormHelpers.h"

#include <QBoxLayout>
#include <QFormLayout>
#include <QFrame>
#include <QGroupBox>
#include <QLineEdit>
#include <QMenu>
#include <QPushButton>
#include <QScrollArea>
#include <QSplitter>
#include <QTabBar>
#include <QTabWidget>
#include <QTimer>
#include <QWidgetAction>

#include <algorithm>
#include <map>

namespace
{
QString qs(const nlohmann::json& j, const char* key)
{
    return QString::fromStdString(j.value(key, std::string()));
}

const char* PAGE_KEY     = "orgb_page_key";
const char* HEADER_WIDTH = "orgb_header_width";

bool anyStretches(const nlohmann::json& items)
{
    return std::any_of(items.begin(), items.end(), [](const nlohmann::json& i) { return i.value("stretch", false); });
}

// Removes and deletes everything in a layout (widgets, nested layouts, spacers).
void clearLayout(QLayout* layout)
{
    while(QLayoutItem* child = layout->takeAt(0))
    {
        if(QWidget* w = child->widget())
        {
            delete w;
        }
        else if(QLayout* inner = child->layout())
        {
            clearLayout(inner);
        }
        delete child;
    }
}

std::string pageKey(QWidget* page)
{
    return page ? page->property(PAGE_KEY).toString().toStdString() : std::string();
}
}

QWidget* FormWidget::buildPanel(const nlohmann::json& item, QWidget* parent)
{
    const QString title  = qs(item, "title");
    const bool    framed = item.value("frame", false);
    QWidget*      panel  = nullptr;
    if(!title.isEmpty())
    {
        panel = new QGroupBox(title, parent);
    }
    else if(framed)
    {
        auto* frame = new QFrame(parent);
        frame->setFrameShape(QFrame::StyledPanel);
        frame->setFrameShadow(QFrame::Raised);
        panel = frame;
    }
    else
    {
        panel = new QWidget(parent);
    }
    QLayout* layout = nullptr;
    if(item.value("horizontal", false))
    {
        layout = new QHBoxLayout(panel);
    }
    else if(item.value("form", false))
    {
        layout = new QFormLayout(panel);
    }
    else
    {
        layout = new QVBoxLayout(panel);
    }
    if(title.isEmpty() && !framed)
    {
        layout->setContentsMargins(0, 0, 0, 0);
    }
    if(item.value("fill_fields", false))
    {
        layout->setProperty(FILL_FIELDS, true);
        if(auto* form = qobject_cast<QFormLayout*>(layout))
        {
            form->setFieldGrowthPolicy(QFormLayout::AllNonFixedFieldsGrow);
        }
    }
    panel->setProperty(ELIDE, item.value("elide", false));
    if(item.value("clickable", false))
    {
        const std::string id = item.value("id", std::string());
        new orgb_form::ClickFilter(panel, [this, id] { emitEvent(id, "clicked"); });
        orgb_form::setSelected(panel, item.value("selected", false));
    }
    if(const int width = item.value("width", 0); width > 0)
    {
        panel->setFixedWidth(width);
    }
    replaceItems(panel, item.value("items", nlohmann::json::array()));
    return panel;
}

QWidget* FormWidget::buildSplit(const nlohmann::json& item, QWidget* parent)
{
    const std::string id       = item.value("id", std::string());
    auto*             splitter = new QSplitter(item.value("vertical", false) ? Qt::Vertical : Qt::Horizontal, parent);
    splitter->setChildrenCollapsible(false);
    const auto items = item.value("items", nlohmann::json::array());
    const auto mins  = item.value("min_sizes", nlohmann::json::array());
    const auto sizes = item.value("sizes", nlohmann::json::array());
    const bool vert  = splitter->orientation() == Qt::Vertical;
    int        index = 0;
    for(const auto& child : items)
    {
        QWidget* w = buildItem(child, splitter);
        if(w == nullptr)
        {
            continue;
        }
        splitter->addWidget(w);
        if(index < static_cast<int>(mins.size()) && mins[index].is_number() && mins[index].get<int>() > 0)
        {
            vert ? w->setMinimumHeight(mins[index].get<int>()) : w->setMinimumWidth(mins[index].get<int>());
        }
        // A fixed width from the item would defeat the handle: let the splitter size it.
        if(!vert && w->maximumWidth() == w->minimumWidth() && w->minimumWidth() > 0)
        {
            w->setMaximumWidth(QWIDGETSIZE_MAX);
        }
        splitter->setStretchFactor(index, child.value("stretch", false) ? 1 : 0);
        index++;
    }
    QList<int> initial;
    bool       any = false;
    for(int i = 0; i < splitter->count(); i++)
    {
        const int v = i < static_cast<int>(sizes.size()) && sizes[i].is_number() ? sizes[i].get<int>() : 0;
        initial << std::max(v, 0);
        any = any || v > 0;
    }
    if(any)
    {
        // Unset entries take what the others leave (QSplitter scales the list to fit).
        for(int& v : initial)
        {
            v = v > 0 ? v : 10000;
        }
        splitter->setSizes(initial);
    }
    // Report once the handle has rested, not on every pixel.
    auto* settle = new QTimer(splitter);
    settle->setSingleShot(true);
    settle->setInterval(300);
    connect(splitter, &QSplitter::splitterMoved, settle, [settle] { settle->start(); });
    connect(settle, &QTimer::timeout, this, [this, id, splitter] {
        nlohmann::json value = nlohmann::json::array();
        for(int s : splitter->sizes())
        {
            value.push_back(s);
        }
        emitEvent(id, "resized", {{"value", value}});
    });
    return splitter;
}

QWidget* FormWidget::buildScroll(const nlohmann::json& item, QWidget* parent)
{
    auto* area  = new QScrollArea(parent);
    auto* inner = new QWidget(area);
    new QVBoxLayout(inner);
    area->setWidget(inner);
    area->setWidgetResizable(true);
    area->setFrameShape(QFrame::NoFrame);
    replaceItems(area, item.value("items", nlohmann::json::array()));
    return area;
}

void FormWidget::replaceItems(QWidget* container, const nlohmann::json& items)
{
    if(auto* area = qobject_cast<QScrollArea*>(container))
    {
        container = area->widget();
    }
    QLayout* layout = container ? container->layout() : nullptr;
    if(layout == nullptr || !items.is_array())
    {
        return;
    }
    clearLayout(layout);
    build(items, layout, container);
    // Keep children packed at the start unless one of them takes the spare room.
    if(auto* box = qobject_cast<QBoxLayout*>(layout);
       box != nullptr && !anyStretches(items) && !layout->property(FILL_FIELDS).toBool())
    {
        box->addStretch(1);
    }
}

QWidget* FormWidget::buildPage(const nlohmann::json& page, QWidget* parent)
{
    auto*      w      = new QWidget(parent);
    auto*      layout = new QVBoxLayout(w);
    const auto items  = page.value("items", nlohmann::json::array());
    build(items, layout, w);
    if(!anyStretches(items))
    {
        layout->addStretch(1);
    }
    w->setProperty(PAGE_KEY, qs(page, "key"));
    return w;
}

QWidget* FormWidget::buildHeader(const nlohmann::json& page, QWidget* parent)
{
    const auto header = page.value("header", nlohmann::json::array());
    if(header.empty())
    {
        return nullptr;
    }
    auto* w      = new QWidget(parent);
    auto* layout = new QHBoxLayout(w);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(2);
    build(header, layout, w);
    return w;
}

QWidget* FormWidget::buildTabs(const nlohmann::json& item, QWidget* parent)
{
    const std::string id   = item.value("id", std::string());
    auto*             tabs = new QTabWidget(parent);
    const std::string position = item.value("position", std::string());
    if(position == "west")
    {
        tabs->setTabPosition(QTabWidget::West);
    }
    else if(position == "east")
    {
        tabs->setTabPosition(QTabWidget::East);
    }
    else if(position == "south")
    {
        tabs->setTabPosition(QTabWidget::South);
    }
    tabs->setProperty(HEADER_WIDTH, item.value("header_width", 0));
    if(item.value("hide_bar", false))
    {
        tabs->tabBar()->hide();
    }
    updatePages(tabs, item.value("pages", nlohmann::json::array()));
    setCurrentPage(tabs, item.value("current", std::string()));
    connect(tabs, &QTabWidget::currentChanged, this, [this, tabs, id](int index) {
        if(applying_ == 0)
        {
            emitEvent(id, "current", {{"key", pageKey(tabs->widget(index))}});
        }
    });
    return tabs;
}

void FormWidget::updatePages(QTabWidget* tabs, const nlohmann::json& pages)
{
    applying_++;
    const QSignalBlocker block(tabs);
    const std::string    current = pageKey(tabs->currentWidget());

    std::map<std::string, QWidget*> existing;
    while(tabs->count() > 0)
    {
        QWidget* page          = tabs->widget(0);
        existing[pageKey(page)] = page;
        tabs->removeTab(0);   // keeps the page; its header button is deleted by the tab bar
    }

    for(const auto& page : pages)
    {
        const std::string key = page.value("key", std::string());
        QWidget*          w   = nullptr;
        if(const auto it = existing.find(key); it != existing.end())
        {
            w = it->second;
            existing.erase(it);
        }
        else
        {
            w = buildPage(page, tabs);
        }
        const int index = tabs->addTab(w, qs(page, "title"));
        tabs->setTabEnabled(index, !page.value("disabled", false));
        if(QWidget* header = buildHeader(page, tabs->tabBar()))
        {
            header->setMinimumWidth(tabs->property(HEADER_WIDTH).toInt());
            tabs->tabBar()->setTabButton(index, QTabBar::RightSide, header);
        }
    }
    for(auto& [key, page] : existing)
    {
        delete page;
    }
    setCurrentPage(tabs, current);
    applying_--;
}

void FormWidget::setCurrentPage(QTabWidget* tabs, const std::string& key)
{
    const QSignalBlocker block(tabs);
    for(int i = 0; i < tabs->count(); i++)
    {
        if(pageKey(tabs->widget(i)) == key)
        {
            tabs->setCurrentIndex(i);
        }
    }
}

QWidget* FormWidget::buildMenu(const nlohmann::json& item, QWidget* parent)
{
    const std::string id     = item.value("id", std::string());
    auto*             button = new QPushButton(qs(item, "label"), parent);
    auto*             menu   = new QMenu(button);
    button->setMenu(menu);

    std::vector<QAction*> top;      // hidden while searching
    std::vector<QAction*> leaves;   // flat search results

    const std::function<void(QMenu*, const nlohmann::json&, bool)> fill =
        [&](QMenu* target, const nlohmann::json& entries, bool is_top) {
            for(const auto& e : entries)
            {
                const QString label = qs(e, "label");
                const auto    kids  = e.value("entries", nlohmann::json::array());
                QAction*      action;
                if(label.isEmpty())
                {
                    action = target->addSeparator();
                }
                else if(!kids.empty())
                {
                    QMenu* sub = target->addMenu(label);
                    fill(sub, kids, false);
                    action = sub->menuAction();
                }
                else
                {
                    const std::string key = e.value("id", std::string());
                    action                = target->addAction(label);
                    connect(action, &QAction::triggered, this, [this, id, key] { emitEvent(id, "clicked", {{"key", key}}); });
                    leaves.push_back(action);
                }
                if(is_top)
                {
                    top.push_back(action);
                }
            }
        };

    const auto entries = item.value("entries", nlohmann::json::array());
    if(!item.value("searchable", false))
    {
        fill(menu, entries, true);
        return button;
    }

    auto* search = new QLineEdit(menu);
    search->setPlaceholderText(QObject::tr("Search..."));
    search->setClearButtonEnabled(true);
    auto* search_action = new QWidgetAction(menu);
    search_action->setDefaultWidget(search);
    menu->addAction(search_action);
    fill(menu, entries, true);

    // Copies of every leaf at the top level, shown only while a filter is typed.
    std::vector<QAction*> results;
    menu->addSeparator();
    for(QAction* leaf : leaves)
    {
        QAction* copy = menu->addAction(leaf->text());
        connect(copy, &QAction::triggered, leaf, &QAction::trigger);
        copy->setVisible(false);
        results.push_back(copy);
    }
    QAction* none = menu->addAction(QObject::tr("No results"));
    none->setEnabled(false);
    none->setVisible(false);
    connect(search, &QLineEdit::textChanged, menu, [top, results, none](const QString& text) {
        const bool searching = !text.trimmed().isEmpty();
        bool       any       = false;
        for(QAction* a : top)
        {
            a->setVisible(!searching);
        }
        for(QAction* a : results)
        {
            const bool match = searching && a->text().contains(text.trimmed(), Qt::CaseInsensitive);
            a->setVisible(match);
            any = any || match;
        }
        none->setVisible(searching && !any);
    });
    connect(menu, &QMenu::aboutToShow, menu, [search] {
        search->clear();
        QTimer::singleShot(0, search, [search] { search->setFocus(); });
    });
    return button;
}
