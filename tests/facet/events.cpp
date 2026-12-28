// Which window an event of the X server is about, what a window does with it, and on which activities it says it is, with
// KWin's original code and with ours. All of it is cut out of events.cpp and x11window.cpp. An event tells of one property,
// or of several that belong to the same hint, and only then the order counts. See tests/facet/compare.sh.
#include <QtCore>
#include <KF6/KWindowSystem/netwm_def.h>
#include <xcb/shape.h>
#include <xcb/xproto.h>

#include "compare.h"
#include "effect/globals.h"
#include "facet/x11.h"

using namespace KWin;
using namespace KWin::Facet::X11;

#define KWIN_BUILD_ACTIVITIES 1

// What a window does, in order.
static QStringList theLog;
static void note(const char *what, double number = 0) { theLog << QStringLiteral("%1 %2").arg(QLatin1StringView(what)).arg(number); }

namespace Xcb
{
struct Extensions
{
    int shape = 64;
    static Extensions *self()
    {
        static Extensions all;
        return &all;
    }
    int shapeNotifyEvent() const { return shape; }
};
// The text of a property.
struct StringProperty
{
    QByteArray text;
    operator QByteArray() const { return text; }
};
}
struct Activities
{
    static QString nullUuid() { return QStringLiteral("00000000-0000-0000-0000-000000000000"); }
};
struct Info
{
    NET::Properties first;
    NET::Properties2 second;
    void event(xcb_generic_event_t *, NET::Properties *one, NET::Properties2 *two) { *one = first, *two = second; }
    double opacityF() const { return 0.5; }
    uint32_t userTime() const { return 77; }
    const char *desktopFileName() const { return "file"; }
    int gtkFrameExtents() const { return 12; }
};
struct Facts
{
    bool unmanaged = false, activitiesDefined = false;
    Info *info = nullptr;
    QStringList m_activityList;
    bool isUnmanaged() const { return unmanaged; }
    void updateActivities(bool all) { note("everywhere", all); }
    void setOnActivities(const QStringList &list)
    {
        note(list.join(u'|').toUtf8().constData());
        m_activityList = list;
    }
#define X(name) void name() { note(#name); }
    X(fetchName) X(fetchIconicName) X(getIcons) X(startupIdChanged) X(windowRoleChanged) X(getResourceClass) X(checkGroup) X(updateAllowedActions) X(updateUrgency)
    X(getWmOpaqueRegion) X(destroyWindow) X(releaseWindow)
#undef X
    void updateUserTime(uint32_t time) { note("used", time); }
    void setOpacity(double opacity) { note("opacity", opacity); }
    void setDesktopFileName(const QString &name) { note("file", name.size()); }
    void setClientFrameExtents(int extents) { note("extents", extents); }
#define X(name, Type) void name(Type *event) { note(#name, event->pad0); }
    X(unmapNotifyEvent, xcb_unmap_notify_event_t) X(mapRequestEvent, xcb_map_request_event_t)
#undef X
    void configureNotifyEvent(xcb_configure_notify_event_t *event) { note("configured", event->x); }
    void configureRequestEvent(xcb_configure_request_event_t *event) { note("configure", event->x); }
    void propertyNotifyEvent(xcb_property_notify_event_t *event) { note("property", event->atom); }
    void clientMessageEvent(xcb_client_message_event_t *event) { note("message", event->type); }
    void shapeNotifyEvent(xcb_shape_notify_event_t *event) { note("shape", event->affected_window); }
    void focusInEvent(xcb_generic_event_t *event) { note("focus", event->pad[0]); }
};
#define WINDOW                                                    \
    struct X11Window : Facts                                      \
    {                                                             \
        bool windowEvent(xcb_generic_event_t *e);                 \
        void destroyNotifyEvent(xcb_destroy_notify_event_t *e);   \
        void readActivities(Xcb::StringProperty &property);       \
    };
namespace Before
{
WINDOW
#include "events-old.inc"
}
namespace After
{
WINDOW
#include "events-new.inc"
}

static void check(bool same, const char *what, int number)
{
    if (!same && ++differences <= 12) {
        printf("differs: %s %d\n", what, number);
    }
}

int main()
{
    long events = 0, used = 0;
    // One flag for each kind of property, and the ones that come together.
    std::vector<Info> news(2);
    news[1].second = NET::WM2GroupLeader | NET::WM2Urgency | NET::WM2Input | NET::WM2InitialMappingState | NET::WM2IconPixmap;
    for (int bit = 0; bit < 31; ++bit) {
        news.push_back({NET::Properties::fromInt(1 << bit), {}});
        news.push_back({{}, NET::Properties2::fromInt(1 << bit)});
    }
    for (const int shape : {0, 64, 90, 28, 200}) {
        Xcb::Extensions::self()->shape = shape;
        for (int kind = 0; kind < 256; ++kind) {
            xcb_generic_event_t event;
            for (uint8_t &byte : std::span(reinterpret_cast<uint8_t *>(&event), sizeof(event))) {
                byte = roll(256);
            }
            event.response_type = kind;
            check(Before::findEventWindow(&event) == After::findEventWindow(&event), "the window of event", kind);
            for (Info &info : news) {
                for (const bool unmanaged : {false, true}) {
                    Before::X11Window before{{unmanaged, false, &info}};
                    After::X11Window after{{unmanaged, false, &info}};
                    theLog.clear();
                    const bool eaten = before.windowEvent(&event);
                    const QStringList original = std::exchange(theLog, {});
                    check(eaten == after.windowEvent(&event) && original == theLog, "what it does with event", kind);
                    ++events;
                    used += !theLog.isEmpty();
                }
            }
        }
    }
    const QStringList names{QString(), Activities::nullUuid(), "a", "b", "a,b", "a,,b", ",", "ä,b"};
    for (const QString &from : names) {
        for (const QString &to : names) {
            Before::X11Window before;
            After::X11Window after;
            before.m_activityList = after.m_activityList = from.isEmpty() ? QStringList() : from.split(u',');
            Xcb::StringProperty property{to.toUtf8()};
            theLog.clear();
            before.readActivities(property);
            const QStringList original = std::exchange(theLog, {});
            after.readActivities(property);
            check(original == theLog && before.m_activityList == after.m_activityList && before.activitiesDefined == after.activitiesDefined, "activities", to.size());
        }
    }
    printf("%ld events, all kinds there are, something happens after %ld of them, %d differ\n\n", events, used, differences);
    differences += used < 10000;

    printTimesHeader();
    xcb_generic_event_t event{};
    event.response_type = XCB_MOTION_NOTIFY;
    printTimes("the window of an event", nanoseconds([&] { keep(Before::findEventWindow(&event)); }), nanoseconds([&] { keep(After::findEventWindow(&event)); }));
    Info info;
    Before::X11Window before{{false, false, &info}};
    After::X11Window after{{false, false, &info}};
    printTimes("an event without news", nanoseconds([&] { keep(before.windowEvent(&event)); }), nanoseconds([&] { keep(after.windowEvent(&event)); }));
    return differences != 0;
}
