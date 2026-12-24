// Compare the window layouts of Overview and Window View, including margins and the final fit.
// We stop when a zero search tolerance leaves no representable midpoint. The original can loop forever.
#define QT_NO_DEBUG
#include <QtCore>
#include <deque>
#include "compare.h"
#include "facet/effects.h"

using KWin::RectF;
namespace Original
{
#include "layers.inc"

namespace Original
{
struct ExpoCell
{
    int key;
    RectF frame, result;
    QMarginsF border;
    int persistentKey() const { return key; }
    double naturalWidth() const { return frame.width(); }
    double naturalHeight() const { return frame.height(); }
    RectF naturalRect() const { return frame; }
    QMarginsF margins() const { return border; }
    void setProperty(const char *, double) {}
    void setX(double x) { result.setX(x); }
    void setY(double y) { result.setY(y); }
    void setWidth(double w) { result.setWidth(w); }
    void setHeight(double h) { result.setHeight(h); }
};
struct ExpoLayout
{
    QList<ExpoCell *> m_cells;
    bool m_ready = false;
    void setReady() {}
    QSizeF area;
    double width() const { return area.width(); }
    double height() const { return area.height(); }
    enum PlacementMode { Rows, Columns } mode;
    PlacementMode placementMode() const { return mode; }
    void updatePolish();
#include "layout.inc"
};
#include "expo-old.inc"

int main(int argc, char **argv)
{
    using namespace KWin::Facet;
    const int rounds = argc > 1 ? atoi(argv[1]) : 10000;
    for (int i = 0; i < rounds; ++i) {
        Original::ExpoLayout old;
        old.area = QSizeF(roll(1., 4000.), roll(1., 3000.));
        old.mode = i % 2 ? Original::ExpoLayout::Rows : Original::ExpoLayout::Columns;
        if (i % 3 == 0) {
            old.m_relativeMarginLeft = roll(0., .1);
            old.m_relativeMarginBottom = roll(0., .1);
            old.m_idealWidthRatio = roll(.2, .99);
            old.m_searchTolerance = roll(.001, .5);
            old.m_maxScale = roll(.25, 2.);
            old.m_maxGapRatio = roll(0., 2.);
        }
        const Layout settings{old.width(), old.height(),
            {old.m_relativeMarginLeft, old.m_relativeMarginTop, old.m_relativeMarginRight, old.m_relativeMarginBottom},
            old.m_relativeMinLength, old.m_maxGapRatio, old.m_maxScale, old.m_idealWidthRatio, old.m_searchTolerance, !bool(i % 2)};
        QList<Original::ExpoCell> windows(i ? roll(60) : 32);
        QList<Cell> input;
        for (auto &window : windows) {
            window.key = input.size();
            window.frame = i % 6 == 1 ? RectF(-10, -10, 200, 100) : RectF(roll(-500., 1500.), roll(-300., 800.), roll(0., 3000.), roll(0., 2000.));
            if (i % 11 == 1) window.frame.setHeight(0);
            if (i % 13 == 1) window.frame.setWidth(0);
            const double bottom = roll(2) ? roll(0., 55.) : 0;
            window.border.setBottom(bottom);
            old.m_cells.append(&window);
            input.append({window.frame, {0, 0, 0, bottom}});
        }
        auto next = input;
        old.updatePolish();
        facet_expo(settings, next.data(), next.size());
        for (int j = 0; j < windows.size(); ++j) {
            const auto a = windows[j].result, b = next[j].frame;
            auto same = [](double x, double y) { return std::bit_cast<uint64_t>(x) == std::bit_cast<uint64_t>(y) || (std::isnan(x) && std::isnan(y)); };
            if (!(same(a.x(), b.x()) && same(a.y(), b.y()) && same(a.width(), b.width()) && same(a.height(), b.height())) && ++differences < 6) {
                printf("layout %d window %d differs: %a %a %a %a vs %a %a %a %a\n", i, j, a.x(), a.y(), a.width(), a.height(), b.x(), b.y(), b.width(), b.height());
            }
        }
        if (i == 0) {
            printTimesHeader();
            printTimes("pack 32 windows", nanoseconds([&] { old.updatePolish(); keep(windows); }),
                nanoseconds([&] { next = input; facet_expo(settings, next.data(), next.size()); keep(next); }));
        }
    }
    printf("%d layouts, %d differences\n", rounds, differences);
    return differences != 0;
}
