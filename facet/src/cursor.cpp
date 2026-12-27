/*
    KWin - the KDE window manager
    This file is part of the KDE project.

    SPDX-FileCopyrightText: 2013 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: GPL-3.0-or-later
*/

#include "cursor.h"
// kwin
#include "core/output.h"
#include "cursorsource.h"
#include "facet/cursornames.h"
#include "main.h"

// KDE
#include <KConfig>
#include <KConfigGroup>
// Qt
#include <QDBusConnection>
// std
#include <array>

namespace KWin
{

Cursors *Cursors::s_self = nullptr;
Cursors *Cursors::self()
{
    if (!s_self) {
        s_self = new Cursors;
    }
    return s_self;
}

Cursors::Cursors()
    : m_mouse(std::make_unique<Cursor>())
{
    addCursor(m_mouse.get());
    setCurrentCursor(m_mouse.get());
}

void Cursors::addCursor(Cursor *cursor)
{
    Q_ASSERT(!m_cursors.contains(cursor));
    m_cursors += cursor;

    connect(cursor, &Cursor::destroyed, this, [this, cursor]() {
        m_cursors.removeOne(cursor);
        if (m_currentCursor == cursor) {
            if (m_cursors.isEmpty()) {
                m_currentCursor = nullptr;
            } else {
                setCurrentCursor(m_cursors.constFirst());
            }
        }
    });

    connect(cursor, &Cursor::posChanged, this, [this, cursor](const QPointF &pos) {
        setCurrentCursor(cursor);
        Q_EMIT positionChanged(cursor, pos);
    });
}

void Cursors::hideCursor()
{
    m_cursorHideCounter++;
    if (m_cursorHideCounter == 1) {
        Q_EMIT hiddenChanged();
    }
}

void Cursors::showCursor()
{
    m_cursorHideCounter--;
    if (m_cursorHideCounter == 0) {
        Q_EMIT hiddenChanged();
    }
}

bool Cursors::isCursorHidden() const
{
    return m_cursorHideCounter > 0;
}

void Cursors::setCurrentCursor(Cursor *cursor)
{
    if (m_currentCursor == cursor) {
        return;
    }

    Q_ASSERT(m_cursors.contains(cursor) || !cursor);

    if (m_currentCursor) {
        disconnect(m_currentCursor, &Cursor::cursorChanged, this, &Cursors::emitCurrentCursorChanged);
    }
    m_currentCursor = cursor;
    connect(m_currentCursor, &Cursor::cursorChanged, this, &Cursors::emitCurrentCursorChanged);

    Q_EMIT currentCursorChanged(m_currentCursor);
}

void Cursors::emitCurrentCursorChanged()
{
    Q_EMIT currentCursorChanged(m_currentCursor);
}

Cursor::Cursor()
    : m_themeName(defaultThemeName())
    , m_themeSize(defaultThemeSize())
{
    loadThemeSettings();
    QDBusConnection::sessionBus().connect(QString(), QStringLiteral("/KGlobalSettings"), QStringLiteral("org.kde.KGlobalSettings"),
                                          QStringLiteral("notifyChange"), this, SLOT(slotKGlobalSettingsNotifyChange(int, int)));
}

void Cursor::loadThemeSettings()
{
    QString themeName = QString::fromUtf8(qgetenv("XCURSOR_THEME"));
    bool ok = false;
    // XCURSOR_SIZE might not be set (e.g. by startkde)
    const uint themeSize = qEnvironmentVariableIntValue("XCURSOR_SIZE", &ok);
    if (!themeName.isEmpty() && ok) {
        updateTheme(themeName, themeSize);
        return;
    }
    // didn't get from environment variables, read from config file
    loadThemeFromKConfig();
}

void Cursor::loadThemeFromKConfig()
{
    KConfigGroup mousecfg(kwinApp()->inputConfig(), QStringLiteral("Mouse"));
    const QString themeName = mousecfg.readEntry("cursorTheme", defaultThemeName());
    const uint themeSize = mousecfg.readEntry("cursorSize", defaultThemeSize());
    updateTheme(themeName, themeSize);
}

void Cursor::updateTheme(const QString &name, int size)
{
    if (m_themeName != name || m_themeSize != size) {
        m_themeName = name;
        m_themeSize = size;
        Q_EMIT themeChanged();
    }
}

void Cursor::slotKGlobalSettingsNotifyChange(int type, int arg)
{
    if (type == 5 /*CursorChanged*/) {
        kwinApp()->inputConfig()->reparseConfiguration();
        loadThemeFromKConfig();
    }
}

bool Cursor::isOnOutput(LogicalOutput *output) const
{
    if (Cursors::self()->isCursorHidden()) {
        return false;
    }
    return geometry().intersects(output->geometry());
}

QPointF Cursor::hotspot() const
{
    if (Q_UNLIKELY(!m_source)) {
        return QPointF();
    }
    return m_source->hotspot();
}

RectF Cursor::geometry() const
{
    return rect().translated(m_pos - hotspot());
}

RectF Cursor::rect() const
{
    if (Q_UNLIKELY(!m_source)) {
        return RectF();
    } else {
        return RectF(QPointF(0, 0), m_source->size());
    }
}

QPointF Cursor::pos()
{
    return m_pos;
}

void Cursor::setPos(const QPointF &pos)
{
    if (m_pos == pos) {
        return;
    }
    m_pos = pos;
    Q_EMIT posChanged(m_pos);
}

QString Cursor::defaultThemeName()
{
    return QStringLiteral("default");
}

int Cursor::defaultThemeSize()
{
    return 24;
}

QString Cursor::fallbackThemeName()
{
    return QStringLiteral("breeze_cursors");
}

QList<QByteArray> CursorShape::alternatives(const QByteArray &name)
{
    std::array<Facet::CursorName, 32> names;
    const size_t count = Facet::facet_cursor_alternatives(name.constData(), name.size(), names.data(), names.size());
    QList<QByteArray> result;
    result.reserve(count);
    for (size_t i = 0; i < count; ++i) {
        result.append(QByteArray(names[i].data, names[i].size));
    }
    return result;
}

QByteArray CursorShape::name() const
{
    const auto name = Facet::facet_cursor_name(m_shape);
    return name.size ? QByteArray(name.data, name.size) : QByteArray();
}

CursorSource *Cursor::source() const
{
    return m_source;
}

void Cursor::setSource(CursorSource *source)
{
    if (m_source == source) {
        return;
    }
    if (m_source) {
        disconnect(m_source, &CursorSource::changed, this, &Cursor::cursorChanged);
    }
    m_source = source;
    if (m_source) {
        connect(m_source, &CursorSource::changed, this, &Cursor::cursorChanged);
    }
    Q_EMIT cursorChanged();
}

} // namespace

#include "moc_cursor.cpp"
