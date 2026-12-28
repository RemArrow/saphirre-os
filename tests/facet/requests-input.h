// Everything that comes from keys, mice, fingers and pens, for one side of the comparison of requests.
#pragma once

namespace KWin
{

struct Tablet : InputDevice
{
    explicit Tablet(int number) : number(number) { }
    int number;
    QString name() const override { return QStringLiteral("tablet %1").arg(number); }
    QString sysPath() const override { return QStringLiteral("/dev/%1").arg(number); }
    quint32 vendor() const override { return number; }
    quint32 product() const override { return 7; }
    int tabletPadButtonCount() const override { return 4; }
    QList<InputDeviceTabletPadModeGroup> modeGroups() const override { return {{.modeCount = 3, .buttons = {0, 1}, .rings = {0}, .strips = {0}, .dials = {0}}}; }
    bool isEnabled() const override { return true; }
    void setEnabled(bool) override { }
    bool isKeyboard() const override { return false; }
    bool isPointer() const override { return false; }
    bool isTouchpad() const override { return false; }
    bool isTouch() const override { return false; }
    bool isTabletTool() const override { return true; }
    bool isTabletPad() const override { return true; }
    bool isTabletModeSwitch() const override { return false; }
    bool isLidSwitch() const override { return false; }
};
struct TestPen : InputDeviceTabletTool
{
    int number = 0;
    quint64 serialId() const override { return 0x100000002 * number; }
    quint64 uniqueId() const override { return 0x300000004 * number; }
    Type type() const override { return number ? Eraser : Pen; }
    QList<Capability> capabilities() const override { return {Tilt, Pressure}; }
};

void World::makeInput()
{
    const auto parent = display.get();
    new RelativePointerManagerV1Interface(parent, parent);
    new PointerGesturesV1Interface(parent, parent);
    new CursorShapeManagerV1Interface(parent, parent);
    new PointerWarpV1(parent, parent);
    new IdleInhibitManagerV1Interface(parent, parent);
    inhibitors = new KeyboardShortcutsInhibitManagerV1Interface(parent, parent);
    tablets = (new TabletManagerV2Interface(parent, parent))->seat(seat);
    // Programs hear of them in the order of a hash of their addresses. It has to be the same on both sides.
    QHash<TestPen *, std::nullptr_t> order;
    for (int i = 0; i < 2; ++i) {
        pens.push_back(std::make_unique<TestPen>());
        order[pens.back().get()] = nullptr;
    }
    if (*order.keyBegin() != pens[0].get()) {
        std::swap(pens[0], pens[1]);
    }
    for (int i = 0; i < 2; ++i) {
        pens[i]->number = i;
        tablets->addTool(pens[i].get());
    }
    const auto drawn = [this](const char *who) {
        return [this, who](const auto &cursor) {
            if (quiet) {
                return;
            }
            told += std::string(who) + " looks like ";
            if (const auto name = std::get_if<QByteArray>(&cursor)) {
                told += name->toStdString() + "\n";
            } else {
                const auto it = std::get<0>(cursor);
                told += nameOf(it->surface()) + " at " + numberOf(it->hotspot().x()) + " " + numberOf(it->hotspot().y()) + "\n";
            }
        };
    };
    QObject::connect(seat->pointer(), &PointerInterface::cursorChanged, parent, drawn("the pointer"));
    QObject::connect(tablets->tool(pens[0].get()), &TabletToolV2Interface::cursorChanged, parent, drawn("the pen"));
}

bool World::input(Act what, const double (&n)[6])
{
    seat->setTimestamp(std::chrono::microseconds(moment += 7654));
    switch (what) {
    case Key: seat->notifyKeyboardKey(n[0], KeyboardKeyState(int(n[1])), display->nextSerial()); break;
    case Modify: seat->notifyKeyboardModifiers(n[0], n[1], n[2], n[3]); break;
    case Repeat: n[2] ? seat->keyboard()->setKeymap(QByteArray(int(n[2]), 'k')) : seat->keyboard()->setRepeatInfo(n[0], n[1]); break;
    case Move: n[2] ? seat->notifyPointerWarp(QPointF(n[0], n[1])) : seat->notifyPointerMotion(QPointF(n[0], n[1])); break;
    case Scroll: seat->notifyPointerAxis(n[0] ? Qt::Horizontal : Qt::Vertical, n[1], n[2], PointerAxisSource(int(n[3])), n[4]); break;
    case Frame: n[0] ? seat->notifyTouchFrame() : seat->notifyPointerFrame(); break;
    case Slip: seat->relativePointerMotion(QPointF(n[0], n[1]), QPointF(n[2], n[3]), std::chrono::microseconds(int64_t(n[4]))); break;
    case Gesture: {
        const QPointF delta(n[3], n[4]);
        switch (int(n[0]) * 4 + int(n[1])) {
        case 0: seat->startPointerSwipeGesture(n[2]); break;
        case 1: seat->updatePointerSwipeGesture(delta); break;
        case 2: seat->endPointerSwipeGesture(); break;
        case 3: seat->cancelPointerSwipeGesture(); break;
        case 4: seat->startPointerPinchGesture(n[2]); break;
        case 5: seat->updatePointerPinchGesture(delta, n[5], n[2]); break;
        case 6: seat->endPointerPinchGesture(); break;
        case 7: seat->cancelPointerPinchGesture(); break;
        case 8: seat->startPointerHoldGesture(n[2]); break;
        case 10: seat->endPointerHoldGesture(); break;
        case 11: seat->cancelPointerHoldGesture(); break;
        }
        break;
    }
    case Finger: {
        const QPointF place(n[2], n[3]);
        const auto &points = SeatInterfacePrivate::get(seat)->touchPoints;
        switch (int(n[0])) {
        case 0:
            if (!points.contains(n[1])) {
                seat->notifyTouchDown(surface(n[4], n[5]), QPointF(3, 4), n[1], place);
            }
            break;
        case 1: seat->notifyTouchMotion(n[1], place); break;
        case 2: seat->notifyTouchUp(n[1]); break;
        case 3: seat->notifyTouchCancel(); break;
        }
        break;
    }
    case Have: n[0] < 1 ? seat->setHasKeyboard(n[1]) : n[0] < 2 ? seat->setHasPointer(n[1]) : seat->setHasTouch(n[1]); break;
    case Plug: {
        auto &it = n[0] ? pad : tablet;
        if (it) {
            tablets->remove(it.get());
            it.reset();
        } else {
            it = std::make_unique<Tablet>(1 + int(n[0]));
            n[0] ? void(tablets->addPad(it.get())) : void(tablets->addTablet(it.get()));
        }
        break;
    }
    // Both as in input.cpp
    case Pen: {
        const auto tool = tablets->tool(pens[int(n[0])].get());
        const auto target = surface(n[4], n[5]);
        if (!target || !tablet) {
            break;
        }
        const auto [under, place] = target->mapToInputSurface(QPointF(n[2], n[3]));
        tool->setCurrentSurface(under);
        if (!tool->isClientSupported() || !tablets->tablet(tablet.get())->isSurfaceSupported(under)) {
            break;
        }
        switch (int(n[1])) {
        case 0: tool->sendProximityIn(tablets->tablet(tablet.get())), tool->sendMotion(place); break;
        case 1: tool->sendProximityOut(); break;
        case 2: tool->sendMotion(place), tool->sendDown(); break;
        case 3: tool->sendUp(); break;
        case 4: tool->sendMotion(place); break;
        case 5: tool->sendButton(BTN_STYLUS, n[2] > 40); break;
        }
        tool->sendPressure(n[2] / 100), tool->sendTilt(n[2], n[3]), tool->sendFrame(moment);
        break;
    }
    case Pad: {
        const auto target = surface(n[4], n[5]);
        if (!pad || !tablet || !target || !tablets->isClientSupported(target->client())) {
            break;
        }
        const auto it = tablets->pad(pad.get());
        it->setCurrentSurface(target, tablets->tablet(tablet.get()));
        const auto group = it->group(0);
        switch (int(n[1])) {
        case 0: group->setCurrentMode(n[0]), group->sendModeSwitch(moment); break;
        case 1: it->sendButton(std::chrono::microseconds(moment), n[0], n[2] > 40); break;
        case 2: group->ring(0)->sendSource(TabletPadRingV2Interface::SourceFinger), group->ring(0)->sendAngle(n[2]), group->ring(0)->sendFrame(moment); break;
        case 3: group->strip(0)->sendPosition(n[2] / 100), group->strip(0)->sendStop(), group->strip(0)->sendFrame(moment); break;
        case 4: group->dial(0)->sendDelta(n[0]), group->dial(0)->sendFrame(moment); break;
        }
        break;
    }
    case Inhibit:
        if (const auto target = surface(n[0], n[1])) {
            if (const auto it = inhibitors->findInhibitor(target, seat)) {
                it->setActive(n[2]);
            }
        }
        break;
    default: return false;
    }
    return true;
}

std::string World::lookAtInput()
{
    std::string text = "pointer " + numberOf(seat->pointerPos().x()) + " " + numberOf(seat->pointerPos().y()) + " over " + nameOf(seat->focusedPointerSurface()) + ", in " + nameOf(seat->pointer()->focusedSurface()) + " since "
        + std::to_string(seat->pointer()->focusedSerial()) + "\nkeyboard at " + nameOf(seat->focusedKeyboardSurface()) + " and " + nameOf(seat->keyboard()->focusedSurface()) + " repeats " + numberOf(seat->keyboard()->keyRepeatRate())
        + " " + numberOf(seat->keyboard()->keyRepeatDelay()) + "\nkinds " + numberOf(seat->hasKeyboard() + 2 * seat->hasPointer() + 4 * seat->hasTouch()) + "\nfingers";
    for (const auto &[id, point] : SeatInterfacePrivate::get(seat)->touchPoints) {
        text += " " + std::to_string(id) + " since " + std::to_string(point->serial) + " on " + nameOf(point->surface);
    }
    text += "\nserials";
    for (uint32_t back = 0; back < 30; ++back) {
        const uint32_t serial = display->serial() - back;
        text += " " + numberOf(seat->hasImplicitPointerGrab(serial) + 2 * seat->hasImplicitTouchGrab(serial) + 4 * tablets->hasImplicitGrab(serial));
    }
    for (const auto &[program, it] : std::views::enumerate(running)) {
        text += "\nprogram " + std::to_string(program) + " " + (it.client ? numberOf(seat->keyboard()->clientUseCompositorRepetition(it.client)) + numberOf(tablets->isClientSupported(it.client)) : "is gone");
    }
    for (int i = 0; i < programs; ++i) {
        for (const Object &object : objects(i)) {
            if (const auto it = strcmp(object.kind, "wl_surface") ? nullptr : surface(i, object.id)) {
                const auto inhibitor = inhibitors->findInhibitor(it, seat);
                text += it->inhibitsIdle() ? "\n" + nameOf(it) + " stays awake" : "";
                text += inhibitor ? "\n" + nameOf(it) + " has the shortcuts " + numberOf(inhibitor->isActive()) + " for " + nameOf(inhibitor->surface()) : "";
            }
        }
    }
    return text + "\n";
}

}
