// SPDX-License-Identifier: GPL-2.0-or-later
#include "FormHelpers.h"

#include <QColorDialog>
#include <QCursor>
#include <QHBoxLayout>
#include <QMouseEvent>
#include <QPainter>
#include <QSpinBox>
#include <QToolTip>
#include <QVBoxLayout>

#include <algorithm>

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
        auto* b = new ColorButton(this);
        // New entries start as a copy of the last colour, so growing the list stays coherent.
        if(!buttons_.empty())
        {
            b->setColor(buttons_.back()->color());
        }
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
    : QWidget(parent)
    , low_(new ValueSlider(Qt::Horizontal, this))
    , high_(new ValueSlider(Qt::Horizontal, this))
{
    auto* layout = new QVBoxLayout(this);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->addWidget(low_);
    layout->addWidget(high_);
    low_->setRange(min, max);
    high_->setRange(min, max);
    high_->setValue(max);
    const auto changed = [this](bool low_moved) {
        if(quiet_)
        {
            return;
        }
        quiet_ = true;
        if(low_->value() > high_->value())
        {
            low_moved ? high_->setValue(low_->value()) : low_->setValue(high_->value());
        }
        quiet_ = false;
        if(onChanged)
        {
            onChanged();
        }
    };
    connect(low_, &QSlider::valueChanged, this, [changed] { changed(true); });
    connect(high_, &QSlider::valueChanged, this, [changed] { changed(false); });
}

int RangeWidget::low() const { return low_->value(); }
int RangeWidget::high() const { return high_->value(); }

void RangeWidget::setValues(int low, int high)
{
    quiet_ = true;
    low_->setValue(std::min(low, high));
    high_->setValue(std::max(low, high));
    quiet_ = false;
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
