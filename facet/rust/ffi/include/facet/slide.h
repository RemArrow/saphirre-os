/*
    SPDX-FileCopyrightText: 2026 The Saphirre OS authors
    SPDX-License-Identifier: GPL-3.0-or-later

    The way from one virtual desktop to another, as rust/ffi/src/slide.rs offers it. Both files must say the same. A desktop is its
    column and its row.
*/
#pragma once

#include "facet/motion.h"

#include <QPoint>
#include <QPointF>
#include <QSize>

#include <cstddef>
#include <cstdint>

namespace KWin::Facet
{
enum class SlideWay : uint32_t {
    Rests,
    Springs,
    Held, // by fingers
};

struct Pulled
{
    SpringState last[2];
    double part;
    Spring spring;
};

// The slide of one screen. Only Rust looks inside.
struct DesktopSlide
{
    SlideWay way;
    Pulled springs[2];
    QPointF held;
    QPointF place;
    bool around;
};

struct SlideDesktops
{
    QPoint grid; // how many there are
    QSize size; // of one of them, in pixels
    bool around; // the first one comes again after the last one
};

struct SlidingWindow
{
    bool everywhere;
    bool desktop; // the wallpaper
    bool taken; // to the other desktop, by the pointer
    bool inView; // on a desktop that is
};

enum class SlidePaint : uint8_t {
    Nothing,
    AsAlways,
    WithDesktops,
};

extern "C" {
// With a larger factor, everything takes longer.
DesktopSlide facet_desktop_slide_new(double factor);
void facet_desktop_slide_configure(DesktopSlide &slide, double factor);
SlideWay facet_desktop_slide_way(const DesktopSlide &slide);
void facet_desktop_slide_stop(DesktopSlide &slide);
// From a desktop if it rests, or else from wherever it is.
void facet_desktop_slide_go(DesktopSlide &slide, const QPoint &from, const QPoint &to, const SlideDesktops &desktops);
void facet_desktop_slide_hold(DesktopSlide &slide, const QPoint &desktop, const QPointF &by, const SlideDesktops &desktops);
void facet_desktop_slide_frame(DesktopSlide &slide, int64_t milliseconds, const SlideDesktops &desktops);
bool facet_desktop_slide_has_arrived(const DesktopSlide &slide);
// Says for each desktop whether it can be in view.
void facet_desktop_slide_in_view(const DesktopSlide &slide, const QPoint *desktops, bool *answers, size_t count, const QPoint &grid);
SlidePaint facet_desktop_slide_window(const DesktopSlide &slide, SlidingWindow window, bool wallpaperSlides);
// How many pixels a desktop is away, with the size of the screen and the gap after it.
QPoint facet_desktop_slide_shift(const DesktopSlide &slide, const QPoint &desktop, const QPoint &grid, const QSize &size);
}
}
