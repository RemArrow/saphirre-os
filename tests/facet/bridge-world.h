// Everything around KWin's code between X and Wayland: windows, the seat and the desktop, as bridge-side.h moves them. Both
// sides include this, KWin's original one with another name for its namespace. See bridge.cpp.
#pragma once
#include "deeds.h"
#include "wayland/abstract_data_source.h"
#include "wayland/abstract_drop_handler.h"

#include <QtGui>
#include <xcb/randr.h>
#include <xcb/xcb.h>
#include <xcb/xfixes.h>

Q_DECLARE_LOGGING_CATEGORY(KWIN_XWL)
Q_DECLARE_LOGGING_CATEGORY(KWIN_CORE)

// The names of atoms. From 5000 on, there is one for each type of data.
struct Atoms
{
    xcb_atom_t clipboard = 1000, primary, xdnd_selection, wl_selection, incr, targets, multiple, timestamp, save_targets, delete_atom;
    xcb_atom_t utf8_string, text, uri_list, moz_url, netscape_url;
    xcb_atom_t xdnd_aware, xdnd_enter, xdnd_position, xdnd_status, xdnd_drop, xdnd_leave, xdnd_finished, xdnd_type_list;
    xcb_atom_t xdnd_action_copy, xdnd_action_move, xdnd_action_ask;
    Atoms()
    {
        xcb_atom_t next = 1001;
        for (xcb_atom_t *atom : {&primary, &xdnd_selection, &wl_selection, &incr, &targets, &multiple, &timestamp, &save_targets, &delete_atom, &utf8_string, &text, &uri_list, &moz_url, &netscape_url, &xdnd_aware, &xdnd_enter, &xdnd_position, &xdnd_status, &xdnd_drop, &xdnd_leave, &xdnd_finished, &xdnd_type_list, &xdnd_action_copy, &xdnd_action_move, &xdnd_action_ask}) {
            *atom = next++;
        }
    }
};
inline const Atoms theAtoms;
inline const Atoms *const atoms = &theAtoms;
inline const QStringList theTypes = {"text/plain;charset=utf-8", "text/plain", "text/uri-list", "text/x-uri", "text/x-moz-url", "_NETSCAPE_URL", "", "image/png", "text/html", "a/b"};

namespace KWin
{

class ClientConnection;

class SurfaceInterface
{
public:
    ClientConnection *of;
    ClientConnection *client() const { return of; }
};

class Window : public QObject
{
    Q_OBJECT
public:
    SurfaceInterface *its = nullptr;
    SurfaceInterface *surface() const { return its; }
    QMatrix4x4 inputTransformation() const { return {}; }
};
class X11Window : public Window
{
    Q_OBJECT
public:
    xcb_window_t id;
    xcb_window_t window() const { return id; }
};

class KeyboardInterface
{
public:
    SurfaceInterface *focus = nullptr;
    SurfaceInterface *focusedSurface() const { return focus; }
    template<typename State> void sendKey(quint32 key, State state, ClientConnection *client, quint32 serial) { did("key", key, int(state), client != nullptr, serial); }
    void sendModifiers(quint32 depressed, quint32 latched, quint32 locked, quint32 group, ClientConnection *client) { did("modifiers", depressed, latched, locked, group, client != nullptr); }
};
class PointerInterface
{
public:
    SurfaceInterface *focus = nullptr;
    SurfaceInterface *focusedSurface() const { return focus; }
    template<typename State> void sendButton(quint32 button, State state, ClientConnection *client) { did("button", button, int(state), client != nullptr); }
};

// Does with a selection what KWin's seat does.
class SeatInterface : public QObject
{
    Q_OBJECT
public:
    AbstractDataSource *selections[2] = {};
    QMetaObject::Connection cleanups[2];
    AbstractDataSource *drag = nullptr;
    bool pressed = true, pointerDrag = true;
    SurfaceInterface *focus = nullptr;
    QPointF place;
    AbstractDropHandler *handler = nullptr;
    KeyboardInterface theKeyboard;
    PointerInterface thePointer;

    void select(int which, AbstractDataSource *source, quint32 serial)
    {
        if (selections[which] == source) {
            return;
        }
        did(which ? "primary selection" : "selection", serial, source != nullptr);
        if (source) {
            did("offers", source->mimeTypes().join(u'|'));
        }
        if (selections[which]) {
            selections[which]->cancel();
            disconnect(cleanups[which]);
        }
        if (source) {
            cleanups[which] = connect(source, &AbstractDataSource::aboutToBeDestroyed, this, [this, which, serial] { select(which, nullptr, serial); });
        }
        selections[which] = source;
        if (which) {
            Q_EMIT primarySelectionChanged(source);
        } else {
            Q_EMIT selectionChanged(source);
        }
    }
    AbstractDataSource *selection() const { return selections[0]; }
    AbstractDataSource *primarySelection() const { return selections[1]; }
    void setSelection(AbstractDataSource *source, quint32 serial) { select(0, source, serial); }
    void setPrimarySelection(AbstractDataSource *source, quint32 serial) { select(1, source, serial); }
    SurfaceInterface *focusedPointerSurface() const { return focus; }
    QMatrix4x4 focusedPointerSurfaceTransformation() const { return {}; }
    bool isPointerButtonPressed(Qt::MouseButton button) const { return pressed && button == Qt::LeftButton; }
    quint32 pointerButtonSerial(Qt::MouseButton button) const { return button; }
    QPointF pointerPos() const { return place; }
    bool isDragPointer() const { return pointerDrag; }
    AbstractDataSource *dragSource() const { return drag; }
    void startPointerDrag(AbstractDataSource *source, SurfaceInterface *, const QPointF &position, const QMatrix4x4 &, quint32 serial)
    {
        did("start drag", position.x(), position.y(), serial);
        drag = source;
        Q_EMIT dragStarted();
    }
    void notifyPointerMotion(const QPointF &to) { did("pointer", to.x(), to.y()), place = to; }
    void notifyDragMotion(const QPointF &to) { did("drag", to.x(), to.y()); }
    AbstractDropHandler *dropHandlerForSurface(SurfaceInterface *surface) const { return surface ? handler : nullptr; }
    void setDragTarget(AbstractDropHandler *to, SurfaceInterface *surface, const QPointF &position, const QMatrix4x4 &) { did("drag target", to != nullptr, surface != nullptr, position.x(), position.y()); }
    KeyboardInterface *keyboard() { return &theKeyboard; }
    PointerInterface *pointer() { return &thePointer; }
Q_SIGNALS:
    void selectionChanged(KWin::AbstractDataSource *source);
    void primarySelectionChanged(KWin::AbstractDataSource *source);
    void dragStarted();
    void dragEnded();
    void focusedKeyboardSurfaceAboutToChange(KWin::SurfaceInterface *surface);
};

class Workspace : public QObject
{
    Q_OBJECT
public:
    Window *active = nullptr;
    std::vector<X11Window *> clients;
    Window *activeWindow() const { return active; }
    X11Window *findClient(const std::function<bool(const X11Window *)> &fits) const
    {
        const auto it = std::ranges::find_if(clients, fits);
        return it == clients.end() ? nullptr : *it;
    }
    void addManualOverlay(xcb_window_t window) { did("add overlay", window); }
    void removeManualOverlay(xcb_window_t window) { did("remove overlay", window); }
    void updateStackingOrder(bool now) { did("stack", now); }
Q_SIGNALS:
    void windowActivated(KWin::Window *window);
};

struct Display
{
    quint32 serial = 0;
    quint32 nextSerial() { return ++serial; }
};
struct WaylandServer
{
    SeatInterface theSeat;
    Display theDisplay;
    bool runs = true; // Xwayland
    SeatInterface *seat() { return &theSeat; }
    Display *display() { return &theDisplay; }
    ClientConnection *xWaylandConnection() const { return runs ? reinterpret_cast<ClientConnection *>(8) : nullptr; }
};
struct Application
{
    xcb_connection_t *x11Connection() const { return nullptr; }
    xcb_window_t x11RootWindow() const { return 1; }
};
struct World
{
    Workspace workspace;
    WaylandServer server;
    Application application;
};
inline World *theWorld = nullptr;
inline Workspace *workspace() { return &theWorld->workspace; }
inline WaylandServer *waylandServer() { return &theWorld->server; }
inline Application *kwinApp() { return &theWorld->application; }

namespace Xcb
{
inline double scale = 1;
inline int toXNative(double value) { return std::round(value * scale); }
inline xcb_atom_t atomFor(const QString &type)
{
    const int number = theTypes.indexOf(type);
    if (number < 0) {
        return 7000 + qHash(type, 0) % 1000;
    }
    return number >= 7 ? 5000 + (number - 7 - 5000 % 3 + 3) % 3 : number == 6 ? XCB_ATOM_NONE : atoms->utf8_string + (number > 2 ? number - 1 : number);
}
// These two are cut out of xcbutils.cpp, and stand on the ones after them.
QStringList atomToMimeTypes(xcb_atom_t atom);
xcb_atom_t mimeTypeToAtom(const QString &type);
inline QString atomName(xcb_atom_t atom)
{
    did("name of", atom);
    return atom >= 5000 ? theTypes[7 + atom % 3] : QStringLiteral("other");
}
inline xcb_connection_t *connection() { return nullptr; }
struct Atom
{
    // The X server also has a number for no name at all
    Atom(const QByteArray &name, bool onlyIfThere, xcb_connection_t *) : atom(onlyIfThere || name.isEmpty() ? 1 : atomFor(QString::fromLatin1(name))) {}
    operator xcb_atom_t() const { return atom; }
    const xcb_atom_t atom;
};
struct Extensions
{
    static const Extensions *self()
    {
        static const Extensions it;
        return &it;
    }
    int fixesSelectionNotifyEvent() const { return 90; }
};
}

}
