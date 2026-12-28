/*
    SPDX-FileCopyrightText: 2014 Martin Gräßlin <mgraesslin@kde.org>
    SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors

    SPDX-License-Identifier: LGPL-2.1-only OR LGPL-3.0-only OR LicenseRef-KDE-Accepted-LGPL
*/
#pragma once

// KWayland
#include "seat.h"
#include "facet/seat.h"
// Qt
#include <QHash>
#include <QList>
#include <QMap>
#include <QPointer>

#include <optional>

#include "qwayland-server-wayland.h"

namespace KWin
{

class AbstractDataSource;
class DataDeviceInterface;
class DataOfferInterface;
class DataSourceInterface;
class DataControlDeviceV1Interface;
class TextInputV2Interface;
class TextInputV3Interface;
class PrimarySelectionDeviceV1Interface;
class PrimarySelectionOfferV1Interface;
class PrimarySelectionSourceV1Interface;
class DragAndDropIcon;

class SeatInterfacePrivate : public QtWaylandServer::wl_seat
{
public:
    // exported for unit tests
    KWIN_EXPORT static SeatInterfacePrivate *get(SeatInterface *seat);
    SeatInterfacePrivate(SeatInterface *q, Display *display, const QString &name);

    // Whether there is this kind of input. False if that was known.
    bool has(uint32_t kind, bool has);
    QList<DataDeviceInterface *> dataDevicesForSurface(SurfaceInterface *surface) const;
    QList<PrimarySelectionDeviceV1Interface *> primarySelectionDevicesForSurface(SurfaceInterface *surface) const;
    void registerPrimarySelectionDevice(PrimarySelectionDeviceV1Interface *primarySelectionDevice);
    void registerDataDevice(DataDeviceInterface *dataDevice);
    void registerDataControlDevice(DataControlDeviceV1Interface *dataDevice);
    bool dragInhibitsPointer(SurfaceInterface *surface) const;

    void offerSelection(DataDeviceInterface *device);
    void offerSelection(DataControlDeviceV1Interface *device);
    void offerPrimarySelection(PrimarySelectionDeviceV1Interface *device);
    void offerPrimarySelection(DataControlDeviceV1Interface *device);

    SeatInterface *q;
    QPointer<Display> display;
    QString name;
    std::chrono::milliseconds timestamp = std::chrono::milliseconds::zero();
    quint32 capabilities = 0;
    std::unique_ptr<KeyboardInterface> keyboard;
    std::unique_ptr<PointerInterface> pointer;
    std::unique_ptr<TouchInterface> touch;
    std::map<qint32, std::unique_ptr<TouchPoint>> touchPoints;
    QList<DataDeviceInterface *> dataDevices;
    QList<PrimarySelectionDeviceV1Interface *> primarySelectionDevices;
    QList<DataControlDeviceV1Interface *> dataControlDevices;

    // TextInput v2
    QPointer<TextInputV2Interface> textInputV2;
    QPointer<TextInputV3Interface> textInputV3;

    SurfaceInterface *focusedTextInputSurface = nullptr;
    QMetaObject::Connection focusedSurfaceDestroyConnection;

    struct Selection
    {
        using Setter = void (SeatInterface::*)(AbstractDataSource *source, UInt32Serial serial);
        const Setter set;
        AbstractDataSource *source = nullptr;
        UInt32Serial serial = 0;
        QPointer<ClientConnection> owner; // of the last source that a program had
        QMetaObject::Connection gone; // tells when the source goes away
    };
    // The last thing copied into the clipboard, and the text that is marked.
    Selection clipboard{&SeatInterface::setSelection};
    Selection primary{&SeatInterface::setPrimarySelection};
    // A program wants its source to be the one, or a clipboard manager does.
    void ask(const Selection &selection, AbstractDataSource *source, UInt32Serial serial);
    void fill(const Selection &selection, AbstractDataSource *source);
    // False if it's the same one as before.
    template<typename Offer>
    bool replace(Selection &selection, QList<Offer *> &offers, AbstractDataSource *source, UInt32Serial serial);

    // Pointer related members
    struct Pointer
    {
        const std::unique_ptr<Facet::Buttons, Facet::FreeButtons> buttons{Facet::facet_buttons_new()};
        QPointF pos;
        struct Focus
        {
            SurfaceInterface *surface = nullptr;
            QPointer<SurfaceInterface> effectiveSurface;
            QMetaObject::Connection destroyConnection;
            QPointF offset = QPointF();
            QMatrix4x4 transformation;
            quint32 serial = 0;
        };
        Focus focus;
    };
    Pointer globalPointer;
    std::optional<QPointF> updatePointerPosition(const QPointF &pos);
    void updatePointerFocus();

    // Keyboard related members
    struct Keyboard
    {
        struct Focus
        {
            QPointer<SurfaceInterface> surface;
        };
        Focus focus;
    };
    Keyboard globalKeyboard;

    struct DataDevice
    {
        QPointer<ClientConnection> client;
        QList<DataDeviceInterface *> selections;
        QList<DataOfferInterface *> selectionOffers;
        QList<PrimarySelectionDeviceV1Interface *> primarySelections;
        QList<PrimarySelectionOfferV1Interface *> primarySelectionOffers;
    };
    DataDevice globalDataDevice;

    struct Drag
    {
        enum class Mode {
            None,
            Pointer,
            Touch,
            Tablet,
        };
        Mode mode = Mode::None;
        AbstractDataSource *source = nullptr;
        QPointer<SurfaceInterface> surface;
        QList<AbstractDropHandler *> targets;
        QPointer<DragAndDropIcon> dragIcon;
        QPointF position;
        QMatrix4x4 transformation;
        std::optional<quint32> dragImplicitGrabSerial;
        QMetaObject::Connection dragSourceDestroyConnection;
    };
    Drag drag;

    bool startDrag(Drag::Mode mode, AbstractDataSource *source, SurfaceInterface *sourceSurface, const QPointF &position, const QMatrix4x4 &inputTransformation, quint32 dragSerial, DragAndDropIcon *dragIcon);

protected:
    void seat_bind_resource(Resource *resource) override;
    void seat_get_pointer(Resource *resource, uint32_t id) override;
    void seat_get_keyboard(Resource *resource, uint32_t id) override;
    void seat_get_touch(Resource *resource, uint32_t id) override;
    void seat_release(Resource *resource) override;
};

} // namespace KWin
