// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use custom::{Layout, begin, fill, neighbour, split};

const SMALLEST: Size = Size { width: 0.15, height: 0.15 };
const OUTPUT: Rect = Rect { left: 1920.0, top: 0.0, right: 3840.0, bottom: 1080.0 };
const LEFT_HALF: Rect = Rect { left: 0.0, top: 0.0, right: 0.5, bottom: 1.0 };

fn row(count: i32) -> Layout { Layout { rect: SCREEN, direction: HORIZONTAL, count } }

#[test]
fn padding_is_shared_between_neighbours() {
    let window = window(LEFT_HALF, OUTPUT, OUTPUT, 8.0);
    assert_eq!(window, Rect::new(1928.0, 8.0, 2876.0, 1072.0));
}

#[test]
fn a_window_and_its_tile_belong_together() {
    // Only at the edges of the screen, where all of the padding is outside of the window.
    let tile = relative(window(SCREEN, OUTPUT, OUTPUT, 8.0), OUTPUT, 8.0);
    assert_eq!(tile, SCREEN);
}

#[test]
fn only_edges_inside_the_screen_can_be_dragged() {
    assert!(supports(LEFT_HALF, Gravity::Right, false, ROOT));
    assert!(!supports(LEFT_HALF, Gravity::Left, false, ROOT));
    assert!(!supports(LEFT_HALF, Gravity::TopRight, false, ROOT));
    assert!(!supports(LEFT_HALF, Gravity::Right, true, ROOT));
    assert!(supports(LEFT_HALF, Gravity::Left, false, FLOATING) && !supports(LEFT_HALF, Gravity::Center, false, FLOATING));
}

#[test]
fn neighbours_follow_the_direction_of_the_layout() {
    assert_eq!([neighbour(1, 3, HORIZONTAL, LEFT), neighbour(1, 3, HORIZONTAL, RIGHT), neighbour(1, 3, HORIZONTAL, TOP)], [0, 2, -1]);
    assert_eq!([neighbour(0, 2, VERTICAL, TOP), neighbour(0, 2, VERTICAL, BOTTOM), neighbour(1, 2, VERTICAL, BOTTOM)], [-1, 1, -1]);
}

#[test]
fn a_neighbour_can_refuse_to_get_smaller() {
    let mut resize = begin(LEFT_HALF, Rect { right: 0.7, ..LEFT_HALF }, SMALLEST, row(2), false);
    assert!(resize.allowed && resize.neighbours);
    assert_eq!(resize.next(LEFT_HALF, 0), RIGHT);
    let mut other = Rect { left: 0.5, ..SCREEN };
    assert!(resize.offer(RIGHT, &mut other, SMALLEST));
    assert_eq!(other.left, 0.7);
    assert!(!resize.offer(RIGHT, &mut Rect { left: 0.5, right: 0.8, ..SCREEN }, SMALLEST));
    // It only gave up a part of it.
    resize.accept(RIGHT, Some(Rect { left: 0.6, ..SCREEN }));
    assert_eq!(resize.rect.right, 0.6);
    assert_eq!(resize.next(LEFT_HALF, RIGHT), 0);
}

#[test]
fn splitting_halves_a_tile() {
    let s = split(LEFT_HALF, row(2), LEFT_HALF, HORIZONTAL);
    assert!(s.sibling && s.pair);
    assert_eq!((s.first.right, s.second.left, s.second.right), (0.25, 0.25, 0.5));
    // Across the layout, a new layout starts inside the tile.
    assert!(!split(LEFT_HALF, row(2), LEFT_HALF, VERTICAL).sibling);
    // The root never gets siblings.
    assert!(!split(SCREEN, Layout { direction: ROOT, count: 0, rect: SCREEN }, SCREEN, HORIZONTAL).sibling);
}

#[test]
fn a_hole_is_filled_by_whoever_is_next_to_it() {
    let hole = Rect { left: 0.25, right: 0.75, ..SCREEN };
    let (mut before, mut after) = (Rect { right: 0.25, ..SCREEN }, Rect { left: 0.75, ..SCREEN });
    assert!(fill(hole, HORIZONTAL, true, true, &mut before) && fill(hole, HORIZONTAL, false, true, &mut after));
    assert_eq!((before.right, after.left), (0.5, 0.5));
    assert!(fill(hole, HORIZONTAL, true, false, &mut before));
    assert_eq!(before.right, 0.75);
    assert!(!fill(hole, FLOATING, true, false, &mut before));
}

#[test]
fn the_pointer_picks_the_nearest_tile_it_is_in() {
    let tile = |left, right, layout| Candidate { absolute: Rect::new(left, 0.0, right, 100.0), layout };
    let tiles = [tile(0.0, 1000.0, true), tile(0.0, 400.0, false), tile(300.0, 1000.0, false)];
    assert_eq!(pick(&tiles, 350.0, 50.0, 1000.0), Some(1));
    assert_eq!(pick(&tiles, 390.0, 50.0, 1000.0), Some(1));
    assert_eq!(pick(&tiles, 500.0, 50.0, 1000.0), Some(2));
    assert_eq!(pick(&tiles[..1], 500.0, 50.0, 1000.0), None);
}

#[test]
fn quick_tiles_share_their_splits() {
    for index in 0..8 {
        let (mode, rect) = quick::initial(index);
        assert_eq!(quick::for_mode(mode), index);
        assert_eq!(width(rect) * height(rect), if index < 4 { 0.5 } else { 0.25 });
    }
    assert_eq!((quick::for_mode(0), quick::for_mode(16), quick::for_border(9)), (-1, -1, -1));
    // Dragging the edge of the bottom left corner moves both.
    let splits = quick::relayout(6, Rect::new(0.0, 0.3, 0.6, 1.0));
    assert_eq!(splits, quick::Splits { x: 0.6, y: 0.3, horizontal: true, vertical: true });
}

#[test]
fn quick_tiles_go_back_to_halves_when_they_are_empty() {
    let which = |occupied| { let s = quick::reset(occupied); (s.horizontal, s.vertical) };
    assert_eq!([which(0), which(1), which(0b100), which(0b1000_0000)], [(true, true), (false, true), (true, false), (false, false)]);
}

#[test]
fn a_smallest_size_above_one_half_is_survived() {
    assert_eq!(quick::limit(0.5, Size { width: 0.6, height: 0.1 }, true), 0.4);
    assert_eq!(quick::limit(0.05, SMALLEST, true), 0.15);
}

#[test]
fn shortcuts_combine_with_the_tile_from_before() {
    let [left, right, top, bottom] = [1, 2, 4, 8];
    assert_eq!(quick::combined(left, right), left);
    assert_eq!(quick::combined(left, top), left | top);
    assert_eq!(quick::combined(left, left), left);
    assert_eq!(quick::combined(right, left | top), top);
    assert_eq!(quick::combined(top, right | top), right | top);
    assert_eq!(quick::combined(right | bottom, left), right | bottom);
    // Out of a maximized window, or a tile of the user's own.
    assert_eq!([quick::combined(top, 0), quick::combined(top, 16)], [top, 16 | top]);
    assert_eq!([quick::sane(left | right | top), quick::sane(15), quick::sane(16)], [top, 0, 16]);
}

#[test]
fn the_next_screen_starts_at_its_other_side() {
    assert_eq!(quick::mirrored(1, true, false), 2);
    assert_eq!(quick::mirrored(2 | 4, true, false), 1 | 4);
    assert_eq!(quick::mirrored(2 | 4, true, true), 1 | 8);
    assert_eq!(quick::mirrored(2 | 4, false, false), 2 | 4);
    assert_eq!([1, 2, 4, 8, 6, 9, 16].map(quick::edge), [2, 4, 1, 8, 1, 8, 0]);
}
