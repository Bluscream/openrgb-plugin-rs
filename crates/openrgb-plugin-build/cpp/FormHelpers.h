// SPDX-License-Identifier: GPL-2.0-or-later
//
// Widget classes used by FormWidget for the newer item kinds. None of them declares signals
// (the build runs moc on RustPlugin.h only); they report changes through std::function.
#pragma once

#include <QByteArray>
#include <QColor>
#include <QFont>
#include <QImage>
#include <QLabel>
#include <QPushButton>
#include <QRegularExpression>
#include <QSlider>
#include <QSyntaxHighlighter>
#include <QWidget>

#include <functional>
#include <vector>

class QHBoxLayout;
class QSpinBox;

namespace orgb_form
{

QString colorToHex(const QColor& color);
QColor  colorFromHex(const std::string& hex);

// Slider that shows its value as a tooltip while it changes (OpenRGB's QTooltipedSlider).
class ValueSlider : public QSlider
{
public:
    explicit ValueSlider(Qt::Orientation orientation, QWidget* parent = nullptr);
};

// Button filled with a colour; clicking opens a colour chooser.
class ColorButton : public QPushButton
{
public:
    explicit ColorButton(QWidget* parent = nullptr);

    QColor color() const { return color_; }
    void   setColor(const QColor& color);   // no callback

    std::function<void(const QColor&)> onChanged;

private:
    QColor color_;
};

// A row of colour buttons; with min < max a spin box sets how many.
class ColorListWidget : public QWidget
{
public:
    ColorListWidget(int min, int max, QWidget* parent = nullptr);

    std::vector<QColor> colors() const;
    void                setColors(const std::vector<QColor>& colors);   // no callback

    std::function<void()> onChanged;

private:
    void resize(int count);

    QSpinBox*                 count_   = nullptr;
    QHBoxLayout*              row_     = nullptr;
    std::vector<ColorButton*> buttons_;
    int                       min_;
    int                       max_;
};

// One horizontal slider with two handles (like ctkRangeSlider): low <= high. Drag a handle,
// or click the groove to move the nearer handle there.
class RangeWidget : public QSlider
{
public:
    RangeWidget(int min, int max, QWidget* parent = nullptr);

    int  low() const { return low_; }
    int  high() const { return high_; }
    void setValues(int low, int high);   // no callback

    std::function<void()> onChanged;

protected:
    void paintEvent(QPaintEvent* event) override;
    void mousePressEvent(QMouseEvent* event) override;
    void mouseMoveEvent(QMouseEvent* event) override;
    void mouseReleaseEvent(QMouseEvent* event) override;

private:
    QRect handleRect(int value) const;
    int   valueAt(int x) const;
    void  move(int value);

    int low_     = 0;
    int high_    = 0;
    int pressed_ = -1;   // 0: low handle, 1: high handle
};

// Paints a QImage, scaled with its aspect ratio kept or 1:1 (or stretched over the whole area
// with fill); optionally reports the mouse in image pixel coordinates.
class CanvasWidget : public QWidget
{
public:
    CanvasWidget(bool scale, bool interactive, QWidget* parent = nullptr);

    void setImage(const QImage& image);
    void setFill(bool fill) { fill_ = fill; }

    std::function<void(const char* phase, int x, int y)> onMouse;

protected:
    void paintEvent(QPaintEvent* event) override;
    void mousePressEvent(QMouseEvent* event) override;
    void mouseMoveEvent(QMouseEvent* event) override;
    void mouseReleaseEvent(QMouseEvent* event) override;

private:
    QRect target() const;
    void  report(const char* phase, QMouseEvent* event);

    QImage image_;
    bool   scale_;
    bool   interactive_;
    bool   fill_ = false;
};

// One-line label that cuts its (plain) text with "…" to the width it gets; QLabel's text()
// and setText() keep the full text, so updates work as for any label.
class ElideLabel : public QLabel
{
public:
    ElideLabel(const QString& text, QWidget* parent = nullptr);
    QSize minimumSizeHint() const override;

protected:
    void paintEvent(QPaintEvent* event) override;
};

// Reports left clicks released inside the watched widget (clickable panels).
class ClickFilter : public QObject
{
public:
    ClickFilter(QWidget* watched, std::function<void()> onClick);

protected:
    bool eventFilter(QObject* object, QEvent* event) override;

private:
    std::function<void()> onClick_;
};

// Marks a clickable panel selected (a raised background, like a current tab) or not.
void setSelected(QWidget* panel, bool selected);

// Application fonts registered by "font" items: name -> font (process-wide).
void  registerFont(const std::string& name, const QByteArray& data, int point_size);
QFont namedFont(const std::string& name, const QFont& fallback);

// Applies regex rules: every match is drawn in the rule's colour.
class RegexHighlighter : public QSyntaxHighlighter
{
public:
    struct Rule
    {
        QRegularExpression pattern;
        QTextCharFormat    format;
    };

    RegexHighlighter(std::vector<Rule> rules, QTextDocument* document);

protected:
    void highlightBlock(const QString& text) override;

private:
    std::vector<Rule> rules_;
};

}
