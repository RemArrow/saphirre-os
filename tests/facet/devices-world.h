// Everything around KWin's code for input devices: screens and the desktop as `world` says. Both sides include this, KWin's
// original one with another name for its namespace. See devices.cpp.
#pragma once
#include "deeds.h"

#include <QtCore>
#include <QtGui>
#include <libinput.h>

#include "core/rect.h"

struct ScreenFacts
{
    QString name, uuid;
    bool internal, used; // built in, and part of the desktop
    QSize millimeters, mode;
    int turned;
    QPoint offset;
    double scale;
    QRectF place;
};
struct World
{
    std::vector<ScreenFacts> screens;
    int active;
    QRect desktop;
    bool there; // the desktop. When KWin starts, the devices are there first
};
inline World world;

namespace KWin
{

struct OutputTransform
{
    enum Kind { Normal, Rotate90, Rotate180, Rotate270, FlipX, FlipX90, FlipX180, FlipX270 };
    Kind m_kind;
    OutputTransform(Kind kind) : m_kind(kind) {}
    Kind kind() const { return m_kind; }
    OutputTransform inverted() const;
    QPointF map(const QPointF &point, const QSizeF &bounds) const;
};
#include "turn.inc"
struct BackendOutput : QObject
{
    const ScreenFacts facts;
    BackendOutput(const ScreenFacts &facts) : facts(facts) {}
    QString name() const { return facts.name; }
    QString uuid() const { return facts.uuid; }
    bool isInternal() const { return facts.internal; }
    QSize physicalSize() const { return facts.millimeters; }
    QSize modeSize() const { return facts.mode; }
    OutputTransform transform() const { return OutputTransform::Kind(facts.turned); }
    QPoint deviceOffset() const { return facts.offset; }
    double scale() const { return facts.scale; }
};
struct LogicalOutput
{
    BackendOutput *own;
    BackendOutput *backendOutput() const { return own; }
    RectF geometryF() const { return own->facts.place; }
};
struct Workspace
{
    mutable std::vector<std::pair<std::unique_ptr<BackendOutput>, LogicalOutput>> all;
    LogicalOutput *findOutput(const BackendOutput *output) const
    {
        const auto it = std::ranges::find(all, output, [](const auto &one) { return one.first.get(); });
        return it != all.end() && output->facts.used ? &it->second : nullptr;
    }
    LogicalOutput *activeOutput() const { return &all[world.active].second; }
    Rect geometry() const { return world.desktop; }
    QList<BackendOutput *> outputs() const
    {
        QList<BackendOutput *> list;
        for (const auto &one : all) {
            list << one.first.get();
        }
        return list;
    }
    void plug()
    {
        all.clear();
        for (const ScreenFacts &facts : world.screens) {
            all.emplace_back(std::make_unique<BackendOutput>(facts), LogicalOutput{});
            all.back().second.own = all.back().first.get();
        }
    }
};
inline Workspace theWorkspace;
inline Workspace *workspace() { return world.there ? &theWorkspace : nullptr; }
struct Application
{
    Workspace *outputBackend() const { return &theWorkspace; }
};
inline Application theApplication;
inline Application *kwinApp() { return &theApplication; }

inline void gainRealTime() {}
class Udev
{
public:
    bool isValid() const { return true; }
};
class FileDescriptor
{
};

}
