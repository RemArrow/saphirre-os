/*
    SPDX-FileCopyrightText: 2024 David Redondo <kde@david-redondo.de>

    SPDX-License-Identifier: GPL-2.0-only OR GPL-3.0-only OR LicenseRef-KDE-Accepted-GPL
*/

#pragma once

#include "eisinputcapturemanager.h"
#include "facet/remote.h"
#include "input.h"

extern "C" {
struct eis_device;
struct eis_touch;
};

namespace KWin
{

class EisInputCaptureFilter : public InputEventFilter
{
public:
    EisInputCaptureFilter(EisInputCaptureManager *m_manager);

    void clearTouches();
    void setPendingModifierChange(bool pendingModifierChange);

    bool pointerMotion(PointerMotionEvent *event) override;
    bool pointerButton(PointerButtonEvent *event) override;
    bool pointerFrame() override;
    bool pointerAxis(PointerAxisEvent *event) override;

    bool keyboardKey(KeyboardKeyEvent *event) override;

    bool touchDown(TouchDownEvent *event) override;
    bool touchMotion(TouchMotionEvent *event) override;
    bool touchUp(TouchUpEvent *event) override;
    bool touchCancel() override;
    bool touchFrame() override;

    // Nobody can send gestures, so they are only kept away from everything else
    bool pinchGestureBegin(PointerPinchGestureBeginEvent *) override { return isActive(); }
    bool pinchGestureUpdate(PointerPinchGestureUpdateEvent *) override { return isActive(); }
    bool pinchGestureEnd(PointerPinchGestureEndEvent *) override { return isActive(); }
    bool pinchGestureCancelled(PointerPinchGestureCancelEvent *) override { return isActive(); }

    bool swipeGestureBegin(PointerSwipeGestureBeginEvent *) override { return isActive(); }
    bool swipeGestureUpdate(PointerSwipeGestureUpdateEvent *) override { return isActive(); }
    bool swipeGestureEnd(PointerSwipeGestureEndEvent *) override { return isActive(); }
    bool swipeGestureCancelled(PointerSwipeGestureCancelEvent *) override { return isActive(); }

    bool holdGestureBegin(PointerHoldGestureBeginEvent *) override { return isActive(); }
    bool holdGestureEnd(PointerHoldGestureEndEvent *) override { return isActive(); }
    bool holdGestureCancelled(PointerHoldGestureCancelEvent *) override { return isActive(); }

private:
    bool isActive() const { return m_manager->activeCapture(); }
    eis_device *device(Facet::RemoteDevice kind) const;

    EisInputCaptureManager *m_manager;
    QHash<qint32, eis_touch *> m_touches;
    bool m_hasPendingModifierChange = false;
};

}
