/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2004 Lubos Lunak <l.lunak@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#pragma once

#include <QList>

#include <array>

#include "options.h"
#include "utils/common.h"

class QDebug;
class KConfig;

namespace KWin
{

class Window;
class LogicalOutput;
class Rules;
class RuleSettings;
class RuleBookSettings;
class VirtualDesktop;

enum class DecorationPolicy;

namespace Facet
{
struct RuleAsks;
struct RuleWindow;
}

#ifndef KCMRULES // only for kwin core

class WindowRules
{
public:
    explicit WindowRules(const QList<Rules *> &rules);
    WindowRules();
    void update(Window *, int selection);
    bool contains(const Rules *rule) const;
    void remove(Rules *rule);
    PlacementPolicy checkPlacement(PlacementPolicy placement) const;
    RectF checkGeometry(RectF rect, bool init = false) const;
    RectF checkGeometrySafe(RectF rect, bool init = false) const;
    std::optional<QPointF> checkPositionSafe(bool init = false) const;
    QPointF checkPosition(QPointF pos, bool init = false) const;
    QSizeF checkSize(QSizeF s, bool init = false) const;
    QSizeF checkMinSize(QSizeF s) const;
    QSizeF checkMaxSize(QSizeF s) const;
    qreal checkOpacityActive(qreal s) const;
    qreal checkOpacityInactive(qreal s) const;
    bool checkIgnoreGeometry(bool ignore, bool init = false) const;
    QList<VirtualDesktop *> checkDesktops(QList<VirtualDesktop *> desktops, bool init = false) const;
    LogicalOutput *checkOutput(LogicalOutput *output, bool init = false) const;
    QStringList checkActivity(QStringList activity, bool init = false) const;
    MaximizeMode checkMaximize(MaximizeMode mode, bool init = false) const;
    bool checkMinimize(bool minimized, bool init = false) const;
    bool checkSkipTaskbar(bool skip, bool init = false) const;
    bool checkSkipPager(bool skip, bool init = false) const;
    bool checkSkipSwitcher(bool skip, bool init = false) const;
    bool checkKeepAbove(bool above, bool init = false) const;
    bool checkKeepBelow(bool below, bool init = false) const;
    bool checkFullScreen(bool fs, bool init = false) const;
    DecorationPolicy checkDecorationPolicy(DecorationPolicy policy, bool init = false) const;
    QString checkDecoColor(QString schemeFile) const;
    FocusStealingPreventionLevel checkFSP(FocusStealingPreventionLevel fsp) const;
    FocusStealingPreventionLevel checkFPP(FocusStealingPreventionLevel fpp) const;
    bool checkAcceptFocus(bool focus) const;
    bool checkCloseable(bool closeable) const;
    QString checkShortcut(QString s, bool init = false) const;
    bool checkDisableGlobalShortcuts(bool disable) const;
    QString checkDesktopFile(QString desktopFile, bool init = false) const;
    Layer checkLayer(Layer layer) const;
    bool checkAdaptiveSync(bool adaptivesync) const;
    bool checkTearing(bool requestsTearing) const;
    bool checkExcludeFromCapture(bool exclude, bool init = false) const;

private:
    qreal checkOpacity(bool active, qreal s) const;
    QList<Rules *> rules;
};

#endif

class Rules
{
public:
    explicit Rules(const RuleSettings *);
    enum Type {
        Position = 1 << 0,
        Size = 1 << 1,
        Desktops = 1 << 2,
        MaximizeVert = 1 << 3,
        MaximizeHoriz = 1 << 4,
        Minimize = 1 << 5,
        SkipTaskbar = 1 << 7,
        SkipPager = 1 << 8,
        SkipSwitcher = 1 << 9,
        Above = 1 << 10,
        Below = 1 << 11,
        Fullscreen = 1 << 12,
        DecorationPolicy = 1 << 13,
        OpacityActive = 1 << 14,
        OpacityInactive = 1 << 15,
        Activity = 1 << 16,
        Screen = 1 << 17,
        DesktopFile = 1 << 18,
        Layer = 1 << 19,
        All = 0xffffffff,
    };
    Q_DECLARE_FLAGS(Types, Type)
    // All these values are saved to the cfg file, and are also used in kstart!
    enum {
        Unused = 0,
        DontAffect, // use the default value
        Force, // force the given value
        Apply, // apply only after initial mapping
        Remember, // like apply, and remember the value when the window is withdrawn
        ApplyNow, // apply immediately, then forget the setting
        ForceTemporarily, // apply and force until the window is withdrawn
    };
    enum BoolMatch : int {
        UnimportantBoolMatch,
        FirstBoolMatch = UnimportantBoolMatch,
        ExactBoolMatch,
        LastBoolMatch = ExactBoolMatch,
    };
    enum StringMatch : int {
        FirstStringMatch,
        UnimportantMatch = FirstStringMatch,
        ExactMatch,
        SubstringMatch,
        RegExpMatch,
        LastStringMatch = RegExpMatch,
    };
    // rulesettings.kcfg has its limits from these.
    enum SetRule {
        UnusedSetRule = Unused,
        SetRuleDummy = 256, // so that it's at least short int
    };
    enum ForceRule {
        UnusedForceRule = Unused,
        ForceRuleDummy = 256, // so that it's at least short int
    };
    // Everything that a rule can decide. The first ones can only be forced or left alone, the others can also be applied once
    // or remembered. rust/policy/src/rules.rs knows this order.
    enum class Subject {
        Placement,
        Minsize,
        Maxsize,
        Opacityactive,
        Opacityinactive,
        Decocolor,
        Fsplevel,
        Fpplevel,
        Acceptfocus,
        Closeable,
        Disableglobalshortcuts,
        Layer,
        Adaptivesync,
        Tearing,
        Position,
        Size,
        Ignoregeometry,
        Desktops,
        Screen,
        Activity,
        Maximizevert,
        Maximizehoriz,
        Minimize,
        Skiptaskbar,
        Skippager,
        Skipswitcher,
        Above,
        Below,
        Fullscreen,
        Decorationpolicy,
        Shortcut,
        Desktopfile,
        Excludefromcapture,
    };
    // How strongly the rule wants to decide that: one of the values from Unused to ForceTemporarily.
    int strength(Subject subject) const
    {
        return m_strengths[size_t(subject)];
    }
    void write(RuleSettings *) const;
    void writeRemembered(RuleSettings *) const;
    bool isEmpty() const;
    QString id() const;

#ifndef KCMRULES
    bool discardUsed(bool withdrawn);
    bool match(const Window *c) const;
    bool update(Window *, int selection);
#else
    // Whether the rule is for windows like this one, no matter if it is enabled and what it says about tags and parents.
    bool matchApplication(const Facet::RuleWindow &window) const;
#endif

private:
    friend class WindowRules;
    Facet::RuleAsks asks() const;
    std::array<int, size_t(Subject::Excludefromcapture) + 1> m_strengths;
    enum Layer layer;
    QString m_id;
    bool m_enabled = true;
    QString description;
    QString wmclass;
    StringMatch wmclassmatch;
    bool wmclasscomplete;
    QString windowrole;
    StringMatch windowrolematch;
    QString title;
    StringMatch titlematch;
    QString clientmachine;
    StringMatch clientmachinematch;
    QString tag;
    StringMatch tagmatch;
    bool hastransientparent;
    BoolMatch hastransientparentmatch;
    WindowTypes types; // types for matching
    PlacementPolicy placement;
    QPoint position;
    QSize size;
    QSize minsize;
    QSize maxsize;
    int opacityactive;
    int opacityinactive;
    bool ignoregeometry;
    QStringList desktops;
    int screen;
    QStringList activity;
    bool maximizevert;
    bool maximizehoriz;
    bool minimize;
    bool skiptaskbar;
    bool skippager;
    bool skipswitcher;
    bool above;
    bool below;
    bool fullscreen;
    KWin::DecorationPolicy decorationpolicy;
    QString decocolor;
    FocusStealingPreventionLevel fsplevel;
    FocusStealingPreventionLevel fpplevel;
    bool acceptfocus;
    bool closeable;
    QString shortcut;
    bool disableglobalshortcuts;
    QString desktopfile;
    bool adaptivesync;
    bool tearing;
    bool excludefromcapture;
    friend QDebug &operator<<(QDebug &stream, const Rules *);
};

#ifndef KCMRULES
class KWIN_EXPORT RuleBook : public QObject
{
    Q_OBJECT

public:
    explicit RuleBook();
    ~RuleBook() override;
    WindowRules find(const Window *window) const;
    void discardUsed(Window *c, bool withdraw);
    void setUpdatesDisabled(bool disable);
    bool areUpdatesDisabled() const;
    void load();
    void edit(Window *c, bool whole_app);
    void requestDiskStorage();
    void setConfig(const KSharedConfig::Ptr &config);

private Q_SLOTS:
    void save();

private:
    void deleteAll();
    QTimer *m_updateTimer;
    bool m_updatesDisabled;
    QList<Rules *> m_rules;
    std::unique_ptr<RuleBookSettings> m_book;
};

inline bool RuleBook::areUpdatesDisabled() const
{
    return m_updatesDisabled;
}

inline WindowRules::WindowRules(const QList<Rules *> &r)
    : rules(r)
{
}

inline WindowRules::WindowRules()
{
}

inline bool WindowRules::contains(const Rules *rule) const
{
    return rules.contains(rule);
}

inline void WindowRules::remove(Rules *rule)
{
    rules.removeOne(rule);
}

#endif

QDebug &operator<<(QDebug &stream, const Rules *);

} // namespace

Q_DECLARE_OPERATORS_FOR_FLAGS(KWin::Rules::Types)
