// The made-up parts of Qt and KWin that views.cpp needs before any header of Facet, with effects that are on, off or in between.
#pragma once
#include "opengl.h"
#include "things.h"

#include <QKeySequence>

namespace KWin
{

struct QAction : Thing
{
    using Thing::Thing;
    void setText(const QString &) { }
    void setAutoRepeat(bool) { }
    void triggered() { tell(&QAction::triggered); }
};

struct LogicalOutput;
enum ElectricBorder { ElectricTop, ElectricTopRight, ElectricRight, ElectricBottomRight, ElectricBottom, ElectricBottomLeft, ElectricLeft, ElectricTopLeft, ELECTRIC_COUNT, ElectricNone };
enum class SwipeDirection { Invalid, Down, Left, Up, Right };

// The same for both sides. effectviews.cpp compares the real one.
class EffectTogglableState : public Thing
{
public:
    enum class Status { Inactive, Activating, Deactivating, Active, Stopped };
    Status m_status = Status::Inactive;
    bool m_inProgress = false;
    double m_factor = 0;
    QAction m_toggle;

    explicit EffectTogglableState(Thing *) { connect(&m_toggle, &QAction::triggered, this, &EffectTogglableState::toggle); }
    void statusChanged(Status status) { tell(&EffectTogglableState::statusChanged, status); }
    void inProgressChanged() { tell(&EffectTogglableState::inProgressChanged); }
    void partialActivationFactorChanged() { tell(&EffectTogglableState::partialActivationFactorChanged); }

    Status status() const { return m_status; }
    bool inProgress() const { return m_inProgress; }
    double partialActivationFactor() const { return m_factor; }
    QAction *toggleAction() { return &m_toggle; }
    void setThreshold(double threshold) { told("threshold", threshold); }
    void set(Status status, double factor, bool inProgress)
    {
        if (std::exchange(m_inProgress, inProgress) != inProgress) {
            inProgressChanged();
        }
        if (std::exchange(m_factor, factor) != factor) {
            partialActivationFactorChanged();
        }
        if (std::exchange(m_status, status) != status) {
            statusChanged(status);
        }
    }
    void activate() { set(Status::Active, 1, false); }
    void deactivate() { set(Status::Inactive, 0, false); }
    void stop() { set(Status::Stopped, 0, false); }
    void toggle() { m_status == Status::Active ? deactivate() : activate(); }
    // What fingers do
    void hold(double factor, bool opens)
    {
        const bool can = opens ? m_status == Status::Inactive || m_status == Status::Activating : m_status == Status::Active || m_status == Status::Deactivating;
        if (can) {
            set(opens ? Status::Activating : Status::Deactivating, factor, true);
        }
    }
};

}
