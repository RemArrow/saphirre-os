// SPDX-FileCopyrightText: 2006 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2022 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2022, 2025 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The layers that a display puts on top of each other by itself: what goes on which of them, where on the display that
//! is, and what to try next when the display refuses.
use crate::atlas::Pixels;
use crate::view::View;
use facet_geometry::{Margins, Point, Rect, Transform};
use std::cmp::Reverse;

/// As `KWin::OutputLayerType`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Every picture needs this one.
    Primary,
    CursorOnly,
    Efficient,
    Generic,
}

/// One layer of a display.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    /// Which one it is for the caller.
    pub index: u32,
    pub kind: Kind,
    /// Some can be put above or below others. Higher ones cover lower ones.
    pub lowest: i32,
    pub highest: i32,
    pub place: i32,
    /// The first of the sizes that work on it, and how many there are. None means that every size does.
    pub first_size: u32,
    pub sizes: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Everything that has no layer of its own.
    Scene,
    Cursor,
    /// A single surface, which the display shows without a copy.
    Surface,
}

/// Something that can go on a layer.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub role: Role,
    /// Only matters if a layer wants certain sizes.
    pub rect: Rect<f64>,
}

/// A part on its layer. Both are places in the lists.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Use {
    pub slot: u32,
    pub part: u32,
    pub role: Role,
    /// Below the scene, which needs a hole for it.
    pub under: bool,
    pub alpha_bits: u32,
}

/// The ways to use the layers, from the best one to the one that has to work.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attempt {
    Everything,
    SceneAndCursor,
    SceneOnly,
    Nothing,
}

/// Leaves only the layers that may be used, the highest one first. Returns how many there are.
pub fn sort(slots: &mut [Slot], overlays: bool, cursor: bool) -> usize {
    let mut count = 0;
    for i in 0..slots.len() {
        if (cursor || slots[i].kind != Kind::CursorOnly) && (overlays || slots[i].kind != Kind::Generic) {
            slots[count] = slots[i];
            count += 1;
        }
    }
    slots[..count].sort_by_key(|slot| Reverse(slot.highest));
    count
}

impl Slot {
    fn takes(&self, part: &Part, sizes: &[Pixels], view: &View) -> bool {
        let cursor = part.role == Role::Cursor;
        if self.kind == Kind::CursorOnly && !cursor {
            return false;
        }
        let sizes = sizes.iter().skip(self.first_size as usize).take(self.sizes as usize);
        if sizes.len() == 0 {
            return true;
        }
        let r = part.rect.translated(-view.rect.left, -view.rect.top).scaled(view.scale, view.scale).rounded();
        let (width, height) = (r.right.wrapping_sub(r.left), r.bottom.wrapping_sub(r.top));
        // The cursor is drawn into a buffer that may be larger than it.
        sizes.into_iter().any(|size| if cursor { width <= size.width && height <= size.height } else { width == size.width && height == size.height })
    }
}

/// `parts` are sorted from top to bottom, and the last one is the scene, which may be there twice.
fn fit(attempt: Attempt, parts: &[Part], slots: &mut [Slot], sizes: &[Pixels], view: &View, out: &mut [Use]) -> usize {
    let (Some(first), Some(scene)) = (slots.first(), parts.len().checked_sub(1)) else { return 0 };
    let mut place = first.highest;
    let mut free = 0..slots.len();
    let mut count = 0;
    for (index, part) in parts.iter().enumerate() {
        let wanted = match attempt {
            Attempt::Everything => index != scene,
            Attempt::SceneAndCursor => index == scene || part.role == Role::Cursor,
            Attempt::SceneOnly => index == scene,
            Attempt::Nothing => false,
        };
        if !wanted {
            continue;
        }
        // Layers above this one are lost for everything below.
        let found = free.find(|&slot| slots[slot].lowest <= place.min(slots[slot].highest) && slots[slot].takes(part, sizes, view));
        let Some(slot) = found else { return 0 };
        place = place.min(slots[slot].highest);
        slots[slot].place = place;
        out[count] = Use { slot: slot as u32, part: index as u32, role: part.role, under: false, alpha_bits: 0 };
        count += 1;
        place = place.wrapping_sub(1);
    }
    let uses = &mut out[..count];
    uses.reverse();
    if uses.iter().all(|used| slots[used.slot as usize].kind != Kind::Primary) {
        // It takes over from the lowest layer whose neighbours leave room for it. With two layers at the same height, the
        // driver decides which one is on top. The scene has to fit: the last attempt has nothing else.
        let Some(primary) = slots.iter().position(|slot| slot.kind == Kind::Primary) else { return 0 };
        let Slot { lowest, highest, .. } = slots[primary];
        let place = |used: &Use| slots[used.slot as usize].place;
        let takes = |used: &Use| used.role == Role::Scene || slots[primary].takes(&parts[used.part as usize], sizes, view);
        let fits = |i: usize| (i == 0 || highest > place(&uses[i - 1])) && uses.get(i + 1).is_none_or(|next| lowest < place(next)) && takes(&uses[i]);
        let Some(i) = (0..count).find(|&i| fits(i)) else { return 0 };
        let wish = place(&uses[i]);
        slots[primary].place = if wish < lowest { lowest } else { wish.min(highest) };
        uses[i].slot = primary as u32;
    }
    let scene = uses.iter().position(|used| used.role == Role::Scene).unwrap_or(0);
    for (i, used) in uses.iter_mut().enumerate() {
        used.under = i < scene;
        // With something below the scene, shadows on top of that would look terrible with fewer steps.
        used.alpha_bits = if used.role == Role::Cursor || (used.role == Role::Scene && i > 0) { 8 } else { 0 };
    }
    count
}

/// Finds a layer for each part, and simplifies the picture until that works. `attempt` is where to begin. Returns how many
/// layers are used, and writes them from bottom to top. Changes where the layers are.
pub fn assign(attempt: Attempt, parts: &[Part], slots: &mut [Slot], sizes: &[Pixels], view: &View, out: &mut [Use]) -> usize {
    use Attempt::*;
    let mut count = 0;
    for next in [Everything, SceneAndCursor, SceneOnly].into_iter().skip(attempt as usize) {
        count = fit(next, parts, slots, sizes, view, out);
        if count != 0 {
            break;
        }
    }
    count
}

/// What to try after the display refused these. `again` says whether something else already didn't work.
pub fn retry(uses: &[Use], again: bool) -> Attempt {
    let simple = uses.len() <= 2 && uses.iter().all(|used| used.role != Role::Surface);
    if !again && !simple {
        Attempt::SceneAndCursor
    } else if uses.is_empty() || (uses.len() == 1 && uses[0].role == Role::Scene) {
        Attempt::Nothing
    } else {
        Attempt::SceneOnly
    }
}

/// Which part of the desktop a display shows, and how.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Raster {
    /// Its top left corner on the desktop.
    pub corner: Point,
    pub scale: f64,
    pub offset: [i32; 2],
    pub turn: Transform,
    /// Before it is turned.
    pub size: Pixels,
}

/// A picture that is drawn for a layer.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawing {
    pub rect: Rect<i32>,
    pub hotspot: Point,
    pub visible: bool,
}

/// As `qRound`, which differs from `f64::round` right below a half.
fn whole(value: f64) -> i32 { (value + 0.5_f64.copysign(value)) as i32 }

impl Raster {
    /// Where something on the desktop is in the pixels of the display.
    pub fn place(&self, rect: &Rect<f64>) -> Rect<i32> {
        let by = |corner: f64, offset: i32| offset.wrapping_sub(whole(corner * self.scale));
        let pixels = rect.scaled(self.scale, self.scale).rounded().translated(by(self.corner.x, self.offset[0]), by(self.corner.y, self.offset[1]));
        self.turn.rect(&pixels, (self.size.width, self.size.height))
    }

    /// `border` is as wide as the black bars beside a mirrored display, and `mode` is how many pixels there are. The hotspot
    /// is in pixels already.
    pub fn drawing(&self, rect: &Rect<f64>, border: [i32; 2], hotspot: Point, mode: Pixels) -> Drawing {
        let (x, y) = self.turn.size((border[0], border[1]));
        let rect = self.place(rect).grown(&Margins { left: x, top: y, right: x, bottom: y });
        let size = (rect.right.wrapping_sub(rect.left).into(), rect.bottom.wrapping_sub(rect.top).into());
        let (x, y) = self.turn.point((hotspot.x, hotspot.y), size);
        Drawing { rect, hotspot: Point { x, y }, visible: !rect.intersected(&Rect::new(0, 0, mode.width, mode.height)).is_empty() }
    }
}

/// A way to write down colours.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    /// Which one it is for the caller.
    pub index: u32,
    pub color_bits: u32,
    pub alpha_bits: u32,
    pub pixel_bits: u32,
    pub floating: bool,
}

/// Leaves only the formats that are good enough, the best one first. Returns how many there are.
pub fn formats(list: &mut [Format], alpha_bits: u32, accurate: bool) -> usize {
    let mut count = 0;
    for i in 0..list.len() {
        if list[i].alpha_bits >= alpha_bits && list[i].color_bits >= 8 {
            list[count] = list[i];
            count += 1;
        }
    }
    let bits = |format: &Format| Reverse(format.color_bits);
    list[..count].sort_by_key(|format| (accurate.then(|| bits(format)), format.floating, format.alpha_bits == 0, format.pixel_bits, bits(format)));
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: View = View { rect: Rect { left: 100., top: 0., right: 2020., bottom: 1080. }, scale: 1., offset: [0; 2] };
    const NONE: Use = Use { slot: 9, part: 9, role: Role::Scene, under: false, alpha_bits: 0 };

    fn slot(kind: Kind, lowest: i32, highest: i32) -> Slot { Slot { index: 0, kind, lowest, highest, place: -1, first_size: 0, sizes: 0 } }
    fn part(role: Role) -> Part { Part { role, rect: Rect::new(150., 50., 214., 114.) } }

    /// Which part goes on which layer, from bottom to top.
    fn try_all(attempt: Attempt, parts: &[Part], slots: &mut [Slot], sizes: &[Pixels]) -> Vec<(u32, u32)> {
        let mut out = [NONE; 8];
        let count = assign(attempt, parts, slots, sizes, &VIEW, &mut out);
        out[..count].iter().map(|used| (used.slot, used.part)).collect()
    }

    #[test]
    fn everything_has_its_layer() {
        use Role::*;
        let mut slots = [slot(Kind::CursorOnly, 5, 5), slot(Kind::Generic, 1, 3), slot(Kind::Primary, 0, 0)];
        let parts = [part(Cursor), part(Surface), part(Scene), part(Scene)];
        assert_eq!(try_all(Attempt::Everything, &parts, &mut slots, &[]), [(2, 2), (1, 1), (0, 0)]);
        assert_eq!(slots.map(|slot| slot.place), [5, 3, 0]);
        assert_eq!(try_all(Attempt::SceneAndCursor, &parts, &mut slots, &[]), [(2, 3), (0, 0)]);
        assert_eq!(try_all(Attempt::SceneOnly, &parts, &mut slots, &[]), [(2, 3)]);
        assert!(try_all(Attempt::Nothing, &parts, &mut slots, &[]).is_empty());
        assert!(try_all(Attempt::Everything, &parts, &mut [], &[]).is_empty());
        assert!(try_all(Attempt::Everything, &[], &mut slots, &[]).is_empty());
    }

    #[test]
    fn too_many_parts_or_too_large() {
        use Role::*;
        let mut slots = [slot(Kind::CursorOnly, 1, 1), slot(Kind::Primary, 0, 0)];
        // Two surfaces and the scene don't fit, so the surfaces become a part of the scene.
        let parts = [part(Cursor), part(Surface), part(Surface), part(Scene), part(Scene)];
        assert_eq!(try_all(Attempt::Everything, &parts, &mut slots, &[]), [(1, 4), (0, 0)]);
        // A cursor of 64 pixels fits into a larger buffer, but not into a smaller one.
        (slots[0].first_size, slots[0].sizes) = (1, 1);
        let sizes = |cursor| [Pixels { width: 500, height: 500 }, Pixels { width: cursor, height: cursor }];
        assert_eq!(try_all(Attempt::SceneAndCursor, &parts, &mut slots, &sizes(64)), [(1, 4), (0, 0)]);
        assert_eq!(try_all(Attempt::SceneAndCursor, &parts, &mut slots, &sizes(63)), [(1, 4)]);
        // A surface has to match exactly.
        let parts = [part(Surface), part(Scene)];
        slots[0].kind = Kind::Efficient;
        assert_eq!(try_all(Attempt::Everything, &parts, &mut slots, &sizes(65)), [(1, 0)]);
        assert_eq!(try_all(Attempt::Everything, &parts, &mut slots, &sizes(64)), [(1, 0)]);
        assert_eq!(slots.map(|slot| slot.place), [1, 0]);
    }

    #[test]
    fn the_primary_layer_is_always_used() {
        use Role::*;
        // One surface alone would go on the overlay above it.
        let mut slots = [slot(Kind::Generic, 1, 1), slot(Kind::Primary, 0, 0)];
        assert_eq!(try_all(Attempt::Everything, &[part(Surface), part(Scene)], &mut slots, &[]), [(1, 0)]);
        assert_eq!(slots[1].place, 0);
        // The lowest one can't move that far up.
        let mut slots = [slot(Kind::Generic, 4, 4), slot(Kind::Generic, 3, 3), slot(Kind::Primary, 0, 2)];
        assert_eq!(try_all(Attempt::Everything, &[part(Surface), part(Surface), part(Scene)], &mut slots, &[]), [(2, 1), (0, 0)]);
        assert_eq!(slots[2].place, 2);
        // Without one, nothing works.
        assert!(try_all(Attempt::Everything, &[part(Scene), part(Scene)], &mut slots[..2], &[]).is_empty());
    }

    #[test]
    fn no_two_at_the_same_height() {
        use Role::*;
        // At the height of the surface, the primary layer can't have the scene.
        let mut slots = [slot(Kind::Generic, 0, 4), slot(Kind::Generic, 0, 4), slot(Kind::Primary, 3, 3), slot(Kind::Generic, 0, 2)];
        let parts = [part(Cursor), part(Surface), part(Scene), part(Scene)];
        (slots[2].first_size, slots[2].sizes) = (0, 1);
        assert_eq!(try_all(Attempt::Everything, &parts, &mut slots, &[Pixels { width: 64, height: 64 }]), [(3, 2), (2, 1), (0, 0)]);
        assert_eq!(slots.map(|slot| slot.place), [4, 3, 3, 2]);
        // Nor can it have the surface if that has the wrong size, but the scene always.
        assert_eq!(try_all(Attempt::Everything, &parts, &mut slots, &[Pixels { width: 65, height: 64 }]), [(2, 3), (0, 0)]);

        let mut dice = 1_u32;
        let mut roll = |sides: u32| {
            dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (dice >> 16) % sides
        };
        for _ in 0..20_000 {
            let count = 1 + roll(5);
            let primary = roll(count);
            let mut slots = (0..count).map(|i| {
                let kind = if i == primary { Kind::Primary } else { [Kind::CursorOnly, Kind::Efficient, Kind::Generic][roll(3) as usize] };
                let lowest = roll(5) as i32;
                Slot { index: i, first_size: roll(2), sizes: if i == primary { 0 } else { roll(4) / 3 }, ..slot(kind, lowest, lowest + roll(4) as i32) }
            }).collect::<Vec<_>>();
            sort(&mut slots, true, true);
            let parts = [part(Cursor), part(Surface), part(Surface), part(Scene), part(Surface), part(Scene)];
            let sizes = [Pixels { width: 64, height: 64 }, Pixels { width: 500, height: 64 }];
            let used = try_all(Attempt::Everything, &parts[roll(4) as usize..], &mut slots, &sizes);
            let used = used.iter().map(|&(slot, _)| slots[slot as usize]).collect::<Vec<_>>();
            assert_eq!(used.iter().filter(|slot| slot.kind == Kind::Primary).count(), 1);
            assert!(used.windows(2).all(|two| two[0].place < two[1].place) && used.iter().all(|slot| (slot.lowest..=slot.highest).contains(&slot.place)), "{used:?}");
        }
    }

    #[test]
    fn holes_and_alpha() {
        use Role::*;
        let mut slots = [slot(Kind::Generic, 2, 2), slot(Kind::Primary, 1, 1), slot(Kind::Generic, 0, 0)];
        let mut out = [NONE; 4];
        let parts = [part(Cursor), part(Scene), part(Surface), part(Scene)];
        assert_eq!(assign(Attempt::Everything, &parts, &mut slots, &[], &VIEW, &mut out), 3);
        let found = out.map(|used| (used.role, used.under, used.alpha_bits));
        assert_eq!(found[..3], [(Surface, true, 0), (Scene, false, 8), (Cursor, false, 8)]);
        // Without the scene, nobody needs a hole.
        assert_eq!(assign(Attempt::Everything, &[part(Cursor), part(Surface), part(Scene)], &mut slots, &[], &VIEW, &mut out), 2);
        assert!(!out[0].under && !out[1].under);
    }

    #[test]
    fn simpler_and_simpler() {
        use Role::*;
        let uses = |roles: &[Role]| roles.iter().map(|&role| Use { role, ..NONE }).collect::<Vec<_>>();
        assert_eq!(retry(&uses(&[Scene, Surface]), false), Attempt::SceneAndCursor);
        assert_eq!(retry(&uses(&[Scene, Cursor, Cursor]), false), Attempt::SceneAndCursor);
        assert_eq!(retry(&uses(&[Surface]), false), Attempt::SceneAndCursor);
        assert_eq!(retry(&uses(&[Scene, Cursor]), false), Attempt::SceneOnly);
        assert_eq!(retry(&uses(&[Scene, Cursor]), true), Attempt::SceneOnly);
        for again in [false, true] {
            assert_eq!(retry(&uses(&[Scene]), again), Attempt::Nothing);
            assert_eq!(retry(&[], again), Attempt::Nothing);
        }
    }

    #[test]
    fn only_some_layers() {
        let list = [slot(Kind::Primary, 0, 0), slot(Kind::Generic, 0, 7), slot(Kind::CursorOnly, 3, 3), slot(Kind::Efficient, 0, 3)];
        let kinds = |overlays, cursor| {
            let mut slots = list;
            let count = sort(&mut slots, overlays, cursor);
            slots[..count].iter().map(|slot| slot.kind).collect::<Vec<_>>()
        };
        assert_eq!(kinds(true, true), [Kind::Generic, Kind::CursorOnly, Kind::Efficient, Kind::Primary]);
        assert_eq!(kinds(false, true), [Kind::CursorOnly, Kind::Efficient, Kind::Primary]);
        assert_eq!(kinds(false, false), [Kind::Efficient, Kind::Primary]);
    }

    #[test]
    fn places_on_a_turned_display() {
        let mut raster = Raster { corner: Point { x: 100., y: 0. }, scale: 1.5, offset: [0, 0], turn: Transform::Normal, size: Pixels { width: 1920, height: 1080 } };
        let rect = Rect::new(110., 10., 120., 30.);
        assert_eq!(raster.place(&rect), Rect::new(15, 15, 30, 45));
        let hotspot = Point { x: 3., y: 6. };
        let drawing = raster.drawing(&rect, [5, 1], hotspot, raster.size);
        assert_eq!(drawing, Drawing { rect: Rect::new(10, 14, 35, 46), hotspot: Point { x: 3., y: 6. }, visible: true });
        raster.turn = Transform::Rotate180;
        assert_eq!(raster.place(&rect), Rect::new(1890, 1035, 1905, 1065));
        assert!(!raster.drawing(&Rect::new(0., 0., 90., 10.), [0; 2], hotspot, raster.size).visible);
    }

    #[test]
    fn the_best_format() {
        let format = |index, color_bits, alpha_bits, pixel_bits, floating| Format { index, color_bits, alpha_bits, pixel_bits, floating };
        let list = [format(0, 8, 0, 32, false), format(1, 16, 16, 64, true), format(2, 10, 2, 32, false), format(3, 5, 0, 16, false), format(4, 8, 8, 32, false), format(5, 8, 0, 24, false)];
        let order = |alpha_bits, accurate| {
            let mut formats = list;
            let count = super::formats(&mut formats, alpha_bits, accurate);
            formats[..count].iter().map(|format| format.index).collect::<Vec<_>>()
        };
        assert_eq!(order(0, false), [2, 4, 5, 0, 1]);
        assert_eq!(order(0, true), [1, 2, 4, 5, 0]);
        assert_eq!(order(8, false), [4, 1]);
    }
}
