// SPDX-License-Identifier: GPL-2.0-or-later
#include "FormHelpers.h"

#include <QColorDialog>
#include <QCursor>
#include <QFontDatabase>
#include <QHBoxLayout>
#include <QStyle>
#include <QStyleOptionSlider>
#include <QMouseEvent>
#include <QPainter>
#include <QSpinBox>
#include <QToolTip>
#include <QVBoxLayout>

#include <algorithm>
#include <map>

namespace orgb_form
{

QString colorToHex(const QColor& color)
{
    return color.name(QColor::HexRgb);
}

QColor colorFromHex(const std::string& hex)
{
    QColor c(QString::fromStdString(hex));
    return c.isValid() ? c : QColor(Qt::black);
}

ValueSlider::ValueSlider(Qt::Orientation orientation, QWidget* parent)
    : QSlider(orientation, parent)
{
    connect(this, &QSlider::valueChanged, this, [this](int value) {
        if(isSliderDown() || hasFocus())
        {
            QToolTip::showText(QCursor::pos(), QString::number(value), this);
        }
    });
}

ColorButton::ColorButton(QWidget* parent)
    : QPushButton(parent)
{
    setFixedSize(32, 24);
    setColor(Qt::black);
    connect(this, &QPushButton::clicked, this, [this] {
        const QColor picked = QColorDialog::getColor(color_, this);
        if(picked.isValid() && picked != color_)
        {
            setColor(picked);
            if(onChanged)
            {
                onChanged(picked);
            }
        }
    });
}

void ColorButton::setColor(const QColor& color)
{
    color_ = color;
    setStyleSheet(QString("QPushButton { background-color: %1; border: 1px solid palette(mid); }").arg(colorToHex(color)));
    setToolTip(colorToHex(color));
}

ColorListWidget::ColorListWidget(int min, int max, QWidget* parent)
    : QWidget(parent)
    , min_(std::max(0, min))
    , max_(std::max(std::max(0, min), max))
{
    auto* layout = new QHBoxLayout(this);
    layout->setContentsMargins(0, 0, 0, 0);
    if(min_ < max_)
    {
        count_ = new QSpinBox(this);
        count_->setRange(min_, max_);
        count_->setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Fixed);
        layout->addWidget(count_);
        connect(count_, qOverload<int>(&QSpinBox::valueChanged), this, [this](int n) {
            resize(n);
            if(onChanged)
            {
                onChanged();
            }
        });
    }
    row_ = new QHBoxLayout;
    row_->setContentsMargins(0, 0, 0, 0);
    layout->addLayout(row_);
    layout->addStretch(1);
}

std::vector<QColor> ColorListWidget::colors() const
{
    std::vector<QColor> out;
    for(const ColorButton* b : buttons_)
    {
        out.push_back(b->color());
    }
    return out;
}

void ColorListWidget::setColors(const std::vector<QColor>& colors)
{
    const int n = std::clamp(static_cast<int>(colors.size()), min_, std::max(min_, max_));
    if(count_ != nullptr)
    {
        const QSignalBlocker block(count_);
        count_->setValue(n);
    }
    resize(n);
    for(std::size_t i = 0; i < buttons_.size() && i < colors.size(); i++)
    {
        buttons_[i]->setColor(colors[i]);
    }
}

void ColorListWidget::resize(int count)
{
    while(static_cast<int>(buttons_.size()) > count)
    {
        delete buttons_.back();
        buttons_.pop_back();
    }
    while(static_cast<int>(buttons_.size()) < count)
    {
        auto* b = new ColorButton(this);   // new entries start black
        b->onChanged = [this](const QColor&) {
            if(onChanged)
            {
                onChanged();
            }
        };
        row_->addWidget(b);
        buttons_.push_back(b);
    }
}

RangeWidget::RangeWidget(int min, int max, QWidget* parent)
    : QSlider(Qt::Horizontal, parent)
{
    setRange(min, max);
    low_  = minimum();
    high_ = maximum();
}

void RangeWidget::setValues(int low, int high)
{
    low_  = std::clamp(std::min(low, high), minimum(), maximum());
    high_ = std::clamp(std::max(low, high), minimum(), maximum());
    update();
}

QRect RangeWidget::handleRect(int value) const
{
    QStyleOptionSlider opt;
    initStyleOption(&opt);
    opt.sliderPosition = value;
    opt.sliderValue    = value;
    return style()->subControlRect(QStyle::CC_Slider, &opt, QStyle::SC_SliderHandle, this);
}

int RangeWidget::valueAt(int x) const
{
    QStyleOptionSlider opt;
    initStyleOption(&opt);
    const QRect groove = style()->subControlRect(QStyle::CC_Slider, &opt, QStyle::SC_SliderGroove, this);
    const int   handle = handleRect(minimum()).width();
    const int   span   = std::max(1, groove.width() - handle);
    return QStyle::sliderValueFromPosition(minimum(), maximum(), x - groove.x() - handle / 2, span);
}

void RangeWidget::paintEvent(QPaintEvent*)
{
    QPainter           painter(this);
    QStyleOptionSlider opt;
    initStyleOption(&opt);

    // Groove only, then the selected span, then both handles.
    opt.subControls = QStyle::SC_SliderGroove;
    style()->drawComplexControl(QStyle::CC_Slider, &opt, &painter, this);

    const QRect groove = style()->subControlRect(QStyle::CC_Slider, &opt, QStyle::SC_SliderGroove, this);
    const QRect a      = handleRect(low_);
    const QRect b      = handleRect(high_);
    const int   thick  = std::max(2, groove.height() / 3);
    QRect       span(QPoint(a.center().x(), groove.center().y() - thick / 2), QPoint(b.center().x(), groove.center().y() + thick / 2));
    painter.fillRect(span, palette().color(isEnabled() ? QPalette::Highlight : QPalette::Mid));

    for(int value : {low_, high_})
    {
        QStyleOptionSlider h;
        initStyleOption(&h);
        h.subControls    = QStyle::SC_SliderHandle;
        h.sliderPosition = value;
        h.sliderValue    = value;
        style()->drawComplexControl(QStyle::CC_Slider, &h, &painter, this);
    }
}

void RangeWidget::mousePressEvent(QMouseEvent* event)
{
    if(event->button() != Qt::LeftButton)
    {
        event->ignore();
        return;
    }
    const QPoint p = event->position().toPoint();
    if(handleRect(high_).contains(p) && !handleRect(low_).contains(p))
    {
        pressed_ = 1;
    }
    else if(handleRect(low_).contains(p))
    {
        // Both handles at the top end: only the low one can move away.
        pressed_ = (low_ == high_ && low_ == minimum()) ? 1 : 0;
    }
    else
    {
        const int v = valueAt(p.x());
        pressed_    = std::abs(v - low_) <= std::abs(v - high_) ? 0 : 1;
        move(v);
    }
    event->accept();
}

void RangeWidget::mouseMoveEvent(QMouseEvent* event)
{
    if(pressed_ < 0)
    {
        event->ignore();
        return;
    }
    move(valueAt(event->position().toPoint().x()));
    QToolTip::showText(QCursor::pos(), QString("%1 - %2").arg(low_).arg(high_), this);
    event->accept();
}

void RangeWidget::mouseReleaseEvent(QMouseEvent* event)
{
    pressed_ = -1;
    event->accept();
}

void RangeWidget::move(int value)
{
    const int old_low = low_, old_high = high_;
    if(pressed_ == 0)
    {
        low_ = std::clamp(value, minimum(), high_);
    }
    else if(pressed_ == 1)
    {
        high_ = std::clamp(value, low_, maximum());
    }
    if(low_ != old_low || high_ != old_high)
    {
        update();
        if(onChanged)
        {
            onChanged();
        }
    }
}

CanvasWidget::CanvasWidget(bool scale, bool interactive, QWidget* parent)
    : QWidget(parent)
    , scale_(scale)
    , interactive_(interactive)
{
    setMouseTracking(false);
    if(interactive_)
    {
        setCursor(Qt::CrossCursor);
    }
}

void CanvasWidget::setImage(const QImage& image)
{
    image_ = image;
    update();
}

QRect CanvasWidget::target() const
{
    if(image_.isNull())
    {
        return {};
    }
    if(!scale_)
    {
        return QRect(QPoint(0, 0), image_.size());
    }
    if(fill_)
    {
        return rect();
    }
    QSize size = image_.size().scaled(this->size(), Qt::KeepAspectRatio);
    return QRect(QPoint((width() - size.width()) / 2, (height() - size.height()) / 2), size);
}

void CanvasWidget::paintEvent(QPaintEvent*)
{
    QPainter painter(this);
    painter.fillRect(rect(), Qt::black);
    if(!image_.isNull())
    {
        // Pixel art: LED images are tiny and must stay sharp when scaled up.
        painter.setRenderHint(QPainter::SmoothPixmapTransform, false);
        painter.drawImage(target(), image_);
    }
}

void CanvasWidget::report(const char* phase, QMouseEvent* event)
{
    const QRect t = target();
    if(!interactive_ || !onMouse || t.isEmpty())
    {
        return;
    }
    const QPointF p = event->position();
    const int     x = static_cast<int>((p.x() - t.x()) * image_.width() / t.width());
    const int     y = static_cast<int>((p.y() - t.y()) * image_.height() / t.height());
    onMouse(phase, std::clamp(x, 0, image_.width() - 1), std::clamp(y, 0, image_.height() - 1));
}

void CanvasWidget::mousePressEvent(QMouseEvent* event) { report("press", event); }
void CanvasWidget::mouseMoveEvent(QMouseEvent* event) { report("move", event); }
void CanvasWidget::mouseReleaseEvent(QMouseEvent* event) { report("release", event); }

namespace
{
std::map<std::string, QFont>& fonts()
{
    static std::map<std::string, QFont> registry;
    return registry;
}
}

void registerFont(const std::string& name, const QByteArray& data, int point_size)
{
    if(name.empty() || data.isEmpty() || fonts().count(name) > 0)
    {
        return;
    }
    const int id = QFontDatabase::addApplicationFontFromData(data);
    if(id < 0)
    {
        return;
    }
    const QStringList families = QFontDatabase::applicationFontFamilies(id);
    if(families.isEmpty())
    {
        return;
    }
    QFont font(families.at(0));
    if(point_size > 0)
    {
        font.setPointSize(point_size);
    }
    font.setStyleStrategy(QFont::PreferAntialias);
    fonts()[name] = font;
}

QFont namedFont(const std::string& name, const QFont& fallback)
{
    const auto it = fonts().find(name);
    return it == fonts().end() ? fallback : it->second;
}

ClickFilter::ClickFilter(QWidget* watched, std::function<void()> onClick)
    : QObject(watched)
    , onClick_(std::move(onClick))
{
    watched->installEventFilter(this);
    watched->setCursor(Qt::PointingHandCursor);
}

bool ClickFilter::eventFilter(QObject* object, QEvent* event)
{
    if(event->type() == QEvent::MouseButtonRelease)
    {
        auto* mouse = static_cast<QMouseEvent*>(event);
        auto* w     = qobject_cast<QWidget*>(object);
        if(mouse->button() == Qt::LeftButton && w != nullptr && w->rect().contains(mouse->position().toPoint()) && onClick_)
        {
            onClick_();
            return true;
        }
    }
    return QObject::eventFilter(object, event);
}

void setSelected(QWidget* panel, bool selected)
{
    panel->setAutoFillBackground(selected);
    panel->setBackgroundRole(selected ? QPalette::Midlight : QPalette::Window);
    panel->update();
}

ElideLabel::ElideLabel(const QString& text, QWidget* parent)
    : QLabel(text, parent)
{
    setTextFormat(Qt::PlainText);
    setWordWrap(false);
    setSizePolicy(QSizePolicy::Ignored, QSizePolicy::Preferred);
}

QSize ElideLabel::minimumSizeHint() const
{
    return {fontMetrics().horizontalAdvance(QStringLiteral("W…")), QLabel::minimumSizeHint().height()};
}

void ElideLabel::paintEvent(QPaintEvent*)
{
    QPainter     painter(this);
    const QRect  area = contentsRect();
    const QString shown = fontMetrics().elidedText(text(), Qt::ElideRight, area.width());
    painter.setPen(palette().color(isEnabled() ? QPalette::WindowText : QPalette::PlaceholderText));
    painter.drawText(area, Qt::AlignLeft | Qt::AlignVCenter, shown);
}

RegexHighlighter::RegexHighlighter(std::vector<Rule> rules, QTextDocument* document)
    : QSyntaxHighlighter(document)
    , rules_(std::move(rules))
{
}

void RegexHighlighter::highlightBlock(const QString& text)
{
    for(const Rule& rule : rules_)
    {
        auto it = rule.pattern.globalMatch(text);
        while(it.hasNext())
        {
            const auto match = it.next();
            setFormat(static_cast<int>(match.capturedStart()), static_cast<int>(match.capturedLength()), rule.format);
        }
    }
}

}
