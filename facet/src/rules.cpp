/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2004 Lubos Lunak <l.lunak@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#include "rules.h"

#include <QDebug>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QRegularExpression>
#include <QTemporaryFile>
#include <QVarLengthArray>
#include <kconfig.h>

#ifndef KCMRULES
#include "client_machine.h"
#include "main.h"
#include "virtualdesktops.h"
#include "window.h"
#endif

#include "core/output.h"
#include "facet/rules.h"
#include "input.h"
#include "rulebooksettings.h"
#include "rulesettings.h"
#include "wayland_server.h"
#include "workspace.h"
#include "xdgactivationv1.h"

namespace KWin
{

static_assert(int(Rules::Subject::Decocolor) == 5 && int(Rules::Subject::Position) == 14 && int(Rules::Subject::Size) == 15 && int(Rules::Subject::Excludefromcapture) == 32,
              "rules.rs has the same order");
static_assert(Rules::ForceTemporarily == 6 && Rules::RegExpMatch == 3 && AppletPopupMask == 1 << int(WindowType::AppletPopup), "rules.rs has the same numbers");

// What a rule can ask of a window's texts, and everything that it can decide: the member, and the name in the settings' functions.
#define TEXTS(X) \
    X(wmclass, Wmclass) X(windowrole, Windowrole) X(title, Title) X(clientmachine, Clientmachine) X(tag, Tag)
#define SUBJECTS(X)                                                                                                 \
    X(placement, Placement) X(minsize, Minsize) X(maxsize, Maxsize) X(opacityactive, Opacityactive)                 \
    X(opacityinactive, Opacityinactive) X(decocolor, Decocolor) X(fsplevel, Fsplevel) X(fpplevel, Fpplevel)         \
    X(acceptfocus, Acceptfocus) X(closeable, Closeable) X(disableglobalshortcuts, Disableglobalshortcuts)           \
    X(layer, Layer) X(adaptivesync, Adaptivesync) X(tearing, Tearing) X(position, Position) X(size, Size)           \
    X(ignoregeometry, Ignoregeometry) X(desktops, Desktops) X(screen, Screen) X(activity, Activity)                 \
    X(maximizevert, Maximizevert) X(maximizehoriz, Maximizehoriz) X(minimize, Minimize) X(skiptaskbar, Skiptaskbar) \
    X(skippager, Skippager) X(skipswitcher, Skipswitcher) X(above, Above) X(below, Below) X(fullscreen, Fullscreen) \
    X(decorationpolicy, Decorationpolicy) X(shortcut, Shortcut) X(desktopfile, Desktopfile)                         \
    X(excludefromcapture, Excludefromcapture)

Rules::Rules(const RuleSettings *settings)
    : m_id(settings->currentGroup())
    , m_enabled(settings->enabled())
    , description(settings->description())
    , wmclasscomplete(settings->wmclasscomplete())
    , hastransientparent(settings->hastransientparent())
    , hastransientparentmatch(BoolMatch(settings->hastransientparentmatch()))
    , types(settings->types())
{
    if (description.isEmpty()) {
        description = settings->descriptionLegacy();
    }
#define READ_TEXT(var, Name) \
    var = settings->var();   \
    var##match = StringMatch(settings->var##match());
    TEXTS(READ_TEXT)
#undef READ_TEXT
    clientmachine = clientmachine.toLower();

#define READ(var, Name)                   \
    var = decltype(var)(settings->var()); \
    m_strengths[size_t(Subject::Name)] = settings->var##rule();
    SUBJECTS(READ)
#undef READ
    if (!minsize.isValid()) {
        minsize = QSize(1, 1);
    }
    if (maxsize.isEmpty()) {
        maxsize = QSize(32767, 32767);
    }
    if (!decocolor.isEmpty()) {
        // find the actual scheme file
        decocolor = QStandardPaths::locate(QStandardPaths::GenericDataLocation,
                                           QLatin1StringView("color-schemes/") + decocolor + QLatin1StringView(".colors"));
    }
    Facet::facet_rule_tidy(m_strengths.data(), decocolor.isEmpty(), size.isEmpty());
}

QString Rules::id() const
{
    return m_id;
}

// The settings have a number for this.
static int written(FocusStealingPreventionLevel level)
{
    return int(level);
}

static const auto &written(const auto &value)
{
    return value;
}

void Rules::write(RuleSettings *settings) const
{
    settings->setDefaults();

    settings->setEnabled(m_enabled);
    settings->setDescription(description);
#define WRITE_TEXT(var, Name)               \
    settings->set##Name##match(var##match); \
    if (!var.isEmpty()) {                   \
        settings->set##Name(var);           \
    }
    TEXTS(WRITE_TEXT)
#undef WRITE_TEXT
    // always write wmclass
    settings->setWmclass(wmclass);
    settings->setWmclasscomplete(wmclasscomplete);
    settings->setHastransientparentmatch(hastransientparentmatch);
    if (hastransientparentmatch != UnimportantBoolMatch) {
        settings->setHastransientparent(hastransientparent);
    }
    settings->setTypes(types);
#define WRITE(var, Name)                                \
    settings->set##Name##rule(strength(Subject::Name)); \
    if (strength(Subject::Name) != Unused) {            \
        settings->set##Name(written(var));              \
    }
    SUBJECTS(WRITE)
#undef WRITE
    if (strength(Subject::Decocolor) != Unused && decocolor.endsWith(QLatin1StringView(".colors"))) {
        settings->setDecocolor(QFileInfo(decocolor).baseName());
    }
}

// returns true if it doesn't affect anything
bool Rules::isEmpty() const
{
    return m_strengths == decltype(m_strengths){};
}

Facet::RuleAsks Rules::asks() const
{
    return {
        .enabled = m_enabled,
        .withName = wmclasscomplete,
        .parent = hastransientparentmatch == ExactBoolMatch ? (hastransientparent ? 1 : -1) : 0,
        .kinds = types,
        .windowClass = {wmclass, uint(wmclassmatch)},
        .role = {windowrole, uint(windowrolematch)},
        .machine = {clientmachine, uint(clientmachinematch)},
        .title = {title, uint(titlematch)},
        .tag = {tag, uint(tagmatch)},
    };
}

static bool finds(Facet::Utf16 expression, Facet::Utf16 text)
{
    const auto string = [](const Facet::Utf16 &letters) {
        return QString(reinterpret_cast<const QChar *>(letters.data), letters.len);
    };
    return QRegularExpression(string(expression)).match(string(text)).hasMatch();
}

#ifdef KCMRULES
bool Rules::matchApplication(const Facet::RuleWindow &window) const
{
    Facet::RuleAsks rule = asks();
    rule.enabled = true;
    rule.tag.how = UnimportantMatch;
    rule.parent = 0;
    return Facet::facet_rule_fits(rule, window, finds).fits;
}
#endif

#ifndef KCMRULES
bool Rules::match(const Window *c) const
{
    // All in one call, because the texts that the window gives away only last as long as that.
    const auto [fits, byTitle] = Facet::facet_rule_fits(asks(), {
        .kind = int(c->windowType()),
        .local = c->clientMachine()->isLocal(),
        .hasParent = c->transientFor() != nullptr,
        .name = c->resourceName(),
        .windowClass = c->resourceClass(),
        .role = c->windowRole(),
        .machine = c->clientMachine()->hostName(),
        .title = c->captionNormal(),
        .tag = c->tag(),
    }, finds);
    if (byTitle) { // track title changes to rematch rules
        QObject::connect(c, &Window::captionNormalChanged, c, &Window::evaluateWindowRules, Qt::UniqueConnection);
    }
    return fits;
}

bool Rules::update(Window *c, int selection)
{
    // TODO check this setting is for this client ?
    bool updated = false;
#define REMEMBER(type, var, Name, value)                             \
    if ((selection & type) && strength(Subject::Name) == Remember) { \
        if (const decltype(var) now = value; var != now) {           \
            var = now;                                               \
            updated = true;                                          \
        }                                                            \
    }
    const MaximizeMode maximized = c->maximizeMode();
    if (!c->isFullScreen()) {
        // don't use the position and the size in the direction which is maximized
        const auto unless = [maximized](MaximizeMode direction, int old, qreal now) {
            return maximized & direction ? old : int(now);
        };
        REMEMBER(Position, position, Position, QPoint(unless(MaximizeHorizontal, position.x(), c->pos().x()), unless(MaximizeVertical, position.y(), c->pos().y())))
        REMEMBER(Size, size, Size, QSize(unless(MaximizeHorizontal, size.width(), c->size().width()), unless(MaximizeVertical, size.height(), c->size().height())))
    }
    REMEMBER(Desktops, desktops, Desktops, c->desktopIds())
    REMEMBER(Screen, screen, Screen, workspace()->outputOrder().indexOf(c->output()))
    REMEMBER(Activity, activity, Activity, c->activities())
    REMEMBER(MaximizeVert, maximizevert, Maximizevert, maximized & MaximizeVertical)
    REMEMBER(MaximizeHoriz, maximizehoriz, Maximizehoriz, maximized & MaximizeHorizontal)
    REMEMBER(Minimize, minimize, Minimize, c->isMinimized())
    REMEMBER(SkipTaskbar, skiptaskbar, Skiptaskbar, c->skipTaskbar())
    REMEMBER(SkipPager, skippager, Skippager, c->skipPager())
    REMEMBER(SkipSwitcher, skipswitcher, Skipswitcher, c->skipSwitcher())
    REMEMBER(Above, above, Above, c->keepAbove())
    REMEMBER(Below, below, Below, c->keepBelow())
    REMEMBER(Fullscreen, fullscreen, Fullscreen, c->isFullScreen())
    REMEMBER(DecorationPolicy, decorationpolicy, Decorationpolicy, c->decorationPolicy())
    REMEMBER(DesktopFile, desktopfile, Desktopfile, c->desktopFileName())
#undef REMEMBER
    return updated;
}

void Rules::writeRemembered(RuleSettings *settings) const
{
#define WRITE(var, Name)                       \
    if (strength(Subject::Name) == Remember) { \
        settings->set##Name(written(var));     \
    }
    SUBJECTS(WRITE)
#undef WRITE
}

bool Rules::discardUsed(bool withdrawn)
{
    return Facet::facet_rule_spend(m_strengths.data(), m_strengths.size(), withdrawn);
}

#endif

QDebug &operator<<(QDebug &stream, const Rules *r)
{
    return stream << "[" << r->description << ":" << r->wmclass << "]";
}

#ifndef KCMRULES

void WindowRules::update(Window *c, int selection)
{
    bool updated = false;
    for (Rules *rule : std::as_const(rules)) {
        updated |= rule->update(c, selection);
    }
    if (updated) {
        workspace()->rulebook()->requestDiskStorage();
    }
}

// The rule that decides something, if one does. Most windows have no rules at all.
static const Rules *decisive(const QList<Rules *> &rules, Rules::Subject subject, bool init = false)
{
    if (rules.isEmpty()) {
        return nullptr;
    }
    QVarLengthArray<int, 16> strengths;
    for (const Rules *rule : rules) {
        strengths.append(rule->strength(subject));
    }
    return rules.value(Facet::facet_rules_decisive(strengths.constData(), strengths.size(), init));
}

#define CHECK_RULE(Function, type, Name, var)                            \
    type WindowRules::check##Function(type arg, bool init) const         \
    {                                                                    \
        const Rules *rule = decisive(rules, Rules::Subject::Name, init); \
        return rule ? rule->var : arg;                                   \
    }
#define CHECK_FORCE_RULE(Function, type, Name, var)                \
    type WindowRules::check##Function(type arg) const              \
    {                                                              \
        const Rules *rule = decisive(rules, Rules::Subject::Name); \
        return rule ? rule->var : arg;                             \
    }

CHECK_FORCE_RULE(Placement, PlacementPolicy, Placement, placement)
CHECK_FORCE_RULE(MinSize, QSizeF, Minsize, minsize)
CHECK_FORCE_RULE(MaxSize, QSizeF, Maxsize, maxsize)
CHECK_FORCE_RULE(DecoColor, QString, Decocolor, decocolor)
CHECK_FORCE_RULE(FSP, FocusStealingPreventionLevel, Fsplevel, fsplevel)
CHECK_FORCE_RULE(FPP, FocusStealingPreventionLevel, Fpplevel, fpplevel)
CHECK_FORCE_RULE(AcceptFocus, bool, Acceptfocus, acceptfocus)
CHECK_FORCE_RULE(Closeable, bool, Closeable, closeable)
CHECK_FORCE_RULE(DisableGlobalShortcuts, bool, Disableglobalshortcuts, disableglobalshortcuts)
CHECK_FORCE_RULE(Layer, Layer, Layer, layer)
CHECK_FORCE_RULE(AdaptiveSync, bool, Adaptivesync, adaptivesync)
CHECK_FORCE_RULE(Tearing, bool, Tearing, tearing)
CHECK_RULE(IgnoreGeometry, bool, Ignoregeometry, ignoregeometry)
CHECK_RULE(Activity, QStringList, Activity, activity)
CHECK_RULE(Minimize, bool, Minimize, minimize)
CHECK_RULE(SkipTaskbar, bool, Skiptaskbar, skiptaskbar)
CHECK_RULE(SkipPager, bool, Skippager, skippager)
CHECK_RULE(SkipSwitcher, bool, Skipswitcher, skipswitcher)
CHECK_RULE(KeepAbove, bool, Above, above)
CHECK_RULE(KeepBelow, bool, Below, below)
CHECK_RULE(FullScreen, bool, Fullscreen, fullscreen)
CHECK_RULE(DecorationPolicy, KWin::DecorationPolicy, Decorationpolicy, decorationpolicy)
CHECK_RULE(Shortcut, QString, Shortcut, shortcut)
CHECK_RULE(DesktopFile, QString, Desktopfile, desktopfile)
CHECK_RULE(ExcludeFromCapture, bool, Excludefromcapture, excludefromcapture)

#undef CHECK_RULE
#undef CHECK_FORCE_RULE

RectF WindowRules::checkGeometry(RectF rect, bool init) const
{
    return RectF(checkPosition(rect.topLeft(), init), checkSize(rect.size(), init));
}

RectF WindowRules::checkGeometrySafe(RectF rect, bool init) const
{
    const auto pos = checkPositionSafe(init);
    return RectF(pos.value_or(rect.topLeft()), checkSize(rect.size(), init));
}

std::optional<QPointF> WindowRules::checkPositionSafe(bool init) const
{
    const auto ret = checkPosition(invalidPoint, init);
    const auto outputs = workspace()->outputs();
    const bool inAnyOutput = ret != invalidPoint && std::ranges::any_of(outputs, [ret](const auto output) {
        return output->geometryF().contains(ret);
    });
    return inAnyOutput ? std::optional(ret) : std::nullopt;
}

QPointF WindowRules::checkPosition(QPointF pos, bool init) const
{
    const Rules *rule = decisive(rules, Rules::Subject::Position, init);
    return rule && rule->position != invalidPoint ? rule->position : pos;
}

QSizeF WindowRules::checkSize(QSizeF s, bool init) const
{
    const Rules *rule = decisive(rules, Rules::Subject::Size, init);
    return rule && rule->size.isValid() ? rule->size : s;
}

qreal WindowRules::checkOpacity(bool active, qreal s) const
{
    QVarLengthArray<Facet::RuleOpacity, 16> opacities;
    for (const Rules *rule : rules) {
        const int whenActive = rule->strength(Rules::Subject::Opacityactive), whenInactive = rule->strength(Rules::Subject::Opacityinactive);
        opacities.append(active ? Facet::RuleOpacity{whenActive, whenInactive, rule->opacityactive} : Facet::RuleOpacity{whenInactive, whenActive, rule->opacityinactive});
    }
    return Facet::facet_rules_opacity(opacities.constData(), opacities.size(), s);
}

qreal WindowRules::checkOpacityActive(qreal s) const
{
    return checkOpacity(true, s);
}

qreal WindowRules::checkOpacityInactive(qreal s) const
{
    return checkOpacity(false, s);
}

QList<VirtualDesktop *> WindowRules::checkDesktops(QList<VirtualDesktop *> desktops, bool init) const
{
    if (const Rules *rule = decisive(rules, Rules::Subject::Desktops, init)) {
        desktops.clear();
        for (const QString &id : rule->desktops) {
            if (auto desktop = VirtualDesktopManager::self()->desktopForId(id)) {
                desktops << desktop;
            }
        }
    }
    return desktops;
}

MaximizeMode WindowRules::checkMaximize(MaximizeMode mode, bool init) const
{
    const Rules *vertical = decisive(rules, Rules::Subject::Maximizevert, init);
    const Rules *horizontal = decisive(rules, Rules::Subject::Maximizehoriz, init);
    return MaximizeMode(((vertical ? vertical->maximizevert : mode & MaximizeVertical) ? MaximizeVertical : MaximizeRestore)
                        | ((horizontal ? horizontal->maximizehoriz : mode & MaximizeHorizontal) ? MaximizeHorizontal : MaximizeRestore));
}

LogicalOutput *WindowRules::checkOutput(LogicalOutput *output, bool init) const
{
    const Rules *rule = decisive(rules, Rules::Subject::Screen, init);
    LogicalOutput *ruleOutput = rule ? workspace()->outputOrder().value(rule->screen) : nullptr;
    return ruleOutput ? ruleOutput : output;
}

RuleBook::RuleBook()
    : m_updateTimer(new QTimer(this))
    , m_updatesDisabled(false)
{
    connect(m_updateTimer, &QTimer::timeout, this, &RuleBook::save);
    m_updateTimer->setInterval(1000);
    m_updateTimer->setSingleShot(true);
}

RuleBook::~RuleBook()
{
    save();
    deleteAll();
}

void RuleBook::deleteAll()
{
    qDeleteAll(m_rules);
    m_rules.clear();
}

WindowRules RuleBook::find(const Window *window) const
{
    QList<Rules *> ret;
    for (Rules *rule : m_rules) {
        if (rule->match(window)) {
            qCDebug(KWIN_CORE) << "Rule found:" << rule << ":" << window;
            ret.append(rule);
        }
    }
    return WindowRules(ret);
}

void RuleBook::edit(Window *c, bool whole_app)
{
    save();
    QStringList args;
    args << QStringLiteral("uuid=%1").arg(c->internalId().toString());
    if (whole_app) {
        args << QStringLiteral("whole-app");
    }
    QProcess *p = new QProcess(this);
    p->setArguments({"kcm_kwinrules", "--args", args.join(QLatin1Char(' '))});
    const QString token = waylandServer()->xdgActivationIntegration()->requestPrivilegedToken(nullptr, input()->lastInteractionSerial(), waylandServer()->seat(), "kcm_kwinrules");
    QProcessEnvironment env = kwinApp()->processStartupEnvironment();
    env.insert(QStringLiteral("XDG_ACTIVATION_TOKEN"), token);
    p->setProcessEnvironment(env);
    p->setProgram(QStandardPaths::findExecutable("kcmshell6"));
    p->setProcessChannelMode(QProcess::MergedChannels);
    connect(p, static_cast<void (QProcess::*)(int, QProcess::ExitStatus)>(&QProcess::finished), p, &QProcess::deleteLater);
    connect(p, &QProcess::errorOccurred, this, [p](QProcess::ProcessError e) {
        if (e == QProcess::FailedToStart) {
            qCDebug(KWIN_CORE) << "Failed to start" << p->program();
        }
    });
    p->start();
}

void RuleBook::setConfig(const KSharedConfig::Ptr &config)
{
    m_book = std::make_unique<RuleBookSettings>(config);
}

void RuleBook::load()
{
    deleteAll();
    if (!m_book) {
        m_book = std::make_unique<RuleBookSettings>();
    } else {
        m_book->sharedConfig()->reparseConfiguration();
    }
    m_book->load();
    m_rules = m_book->rules();
}

void RuleBook::save()
{
    m_updateTimer->stop();
    if (!m_book) {
        qCWarning(KWIN_CORE) << "RuleBook::save invoked without prior invocation of RuleBook::load";
        return;
    }
    // KWin forgets here what the rules that remember something have learned.
    for (const Rules *rule : std::as_const(m_rules)) {
        if (const auto index = m_book->indexForId(rule->id())) {
            rule->writeRemembered(m_book->ruleSettingsAt(*index));
        }
    }
    m_book->save();
}

void RuleBook::discardUsed(Window *c, bool withdrawn)
{
    const auto rules = m_rules;
    for (Rules *rule : rules) {
        if (!c->rules()->contains(rule)) {
            continue;
        }
        const auto index = m_book->indexForId(rule->id());
        if (rule->discardUsed(withdrawn) && index) {
            rule->write(m_book->ruleSettingsAt(*index));
        }
        if (rule->isEmpty()) {
            c->removeRule(rule);
            m_rules.removeOne(rule);
            delete rule;
            if (index) {
                m_book->removeRuleSettingsAt(*index);
            }
        }
    }
    if (m_book->usrIsSaveNeeded()) {
        requestDiskStorage();
    }
}

void RuleBook::requestDiskStorage()
{
    m_updateTimer->start();
}

void RuleBook::setUpdatesDisabled(bool disable)
{
    m_updatesDisabled = disable;
    if (!disable) {
        const auto windows = Workspace::self()->windows();
        for (Window *window : windows) {
            if (window->supportsWindowRules()) {
                window->updateWindowRules(Rules::All);
            }
        }
    }
}

#endif

} // namespace

#include "moc_rules.cpp"
