use crate::atlas::{self, Pixels, Sprite};
use crate::border::outline;
use crate::mesh::{clipped, whole};
use crate::shadow::shadow;
use crate::{Size, quad, sized};
use facet_geometry::quads::Quad;
use facet_geometry::{Point, Rect};

fn place(quad: &Quad) -> [f64; 4] {
    let r = quad.bounds();
    [r.left, r.top, r.right, r.bottom]
}

#[test]
fn shadow_around_a_window() {
    let mut out = [Quad::default(); 8];
    let sizes = [Size { width: 10.0, height: 10.0 }; 8];
    assert_eq!(shadow(sized(-10.0, -10.0, 120.0, 70.0), &sizes, &mut out), 8);
    assert_eq!(place(&out[0]), [-10.0, -10.0, 0.0, 0.0]);
    assert_eq!(place(&out[4]), [0.0, -10.0, 100.0, 0.0], "the upper side");
    // The picture is 30 x 30, and the side in its middle is stretched.
    assert_eq!((out[4].0[0].u, out[4].0[2].u, out[4].0[2].v), (10.0, 20.0, 10.0));
    assert_eq!((out[2].0[0].u, out[2].0[2].v), (20.0, 30.0));
}

#[test]
fn shadow_without_room_for_the_sides() {
    let mut out = [Quad::default(); 8];
    let sizes = [Size { width: 10.0, height: 10.0 }; 8];
    // The corners are 2 too wide and 4 too high.
    assert_eq!(shadow(sized(0.0, 0.0, 18.0, 16.0), &sizes, &mut out), 4);
    assert_eq!(place(&out[0]), [0.0, 0.0, 9.0, 8.0]);
    assert_eq!(place(&out[2]), [9.0, 8.0, 18.0, 16.0]);
}

#[test]
fn shadow_without_corners() {
    let mut out = [Quad::default(); 8];
    let (side, none) = (Size { width: 10.0, height: 10.0 }, Size::default());
    let count = shadow(sized(0.0, 0.0, 100.0, 100.0), &[side, none, side, none, side, none, side, none], &mut out);
    assert_eq!(count, 4);
    assert_eq!(place(&out[0]), [10.0, 0.0, 90.0, 10.0]);
}

#[test]
fn outlines() {
    let mut out = [Quad::default(); 8];
    let size = Size { width: 102.0, height: 52.0 };
    assert_eq!(outline(size, 1.0, [0.0; 4], &mut out), 4);
    assert_eq!(place(&out[2]), [0.0, 1.0, 1.0, 51.0], "the corners are part of the upper and lower line");
    assert_eq!(outline(size, 1.0, [5.0, 5.0, 0.0, 0.0], &mut out), 6);
    assert_eq!(place(&out[1]), [96.0, 0.0, 102.0, 6.0]);
    assert_eq!(place(&out[5]), [101.0, 6.0, 102.0, 51.0]);
}

#[test]
fn only_what_changed_is_drawn() {
    let quads = [quad(sized(0.0, 0.0, 10.0, 10.0), Rect::new(0.0, 0.0, 1.0, 1.0), false)];
    let mut out = vec![];
    // The window is at 100, 100 and the scale is 2.
    clipped(&quads, &[Rect::new(0, 0, 105, 500), Rect::new(110, 110, 120, 115)], Point { x: 100.0, y: 100.0 }, 2.0, &mut out);
    assert_eq!(out.len(), 12);
    assert_eq!((out[0].x, out[2].x, out[1].y), (0.0, 5.0, 20.0));
    assert_eq!((out[2].u, out[1].v), (0.25, 1.0));
    assert_eq!((out[6].x, out[6].y, out[6].u, out[6].v), (10.0, 10.0, 0.5, 0.5));
    out.clear();
    clipped(&quads, &[Rect::new(0, 0, 500, 500)], Point { x: 100.0, y: 100.0 }, 2.0, &mut out);
    assert_eq!(out, whole(&quads[0], 2.0, true));
}

#[test]
fn stacked_pictures() {
    let pictures = [Pixels { width: 4, height: 200 }, Pixels::default(), Pixels { width: 130, height: 20 }];
    let mut sprites = [Sprite::default(); 3];
    assert_eq!(atlas::layout(&pictures, &mut sprites), Pixels { width: 256, height: 128 });
    assert_eq!(sprites[0], Sprite { place: Rect::new(1, 1, 201, 5), turned: true });
    assert_eq!(sprites[1], Sprite::default());
    assert_eq!(sprites[2], Sprite { place: Rect::new(1, 7, 131, 27), turned: false });
    assert_eq!(atlas::layout(&[], &mut []), Pixels::default());
}

/// Sends a part into an atlas that has nothing else.
fn send(sprite: &Sprite, picture: Pixels, part: Rect<i32>, atlas: &mut [[u32; 6]; 5]) {
    let pixels: Vec<u32> = (0..picture.width * picture.height).map(|i| i as u32 + 1).collect();
    let upload = atlas::upload(sprite, picture, part);
    let Rect { left, top, right, bottom } = upload.target;
    let width = (right - left) as usize;
    let mut out = vec![99; width * (bottom - top) as usize];
    upload.copy(picture, &pixels, picture.width as usize, &mut out);
    for (y, row) in (top..bottom).zip(out.chunks(width)) {
        for (x, pixel) in (left..right).zip(row) {
            atlas[y as usize][x as usize] = *pixel;
        }
    }
}

#[test]
fn borders_repeat_the_edge() {
    let picture = Pixels { width: 3, height: 2 };
    let sprite = Sprite { place: Rect::new(1, 1, 4, 3), turned: false };
    let mut all = [[0; 6]; 5];
    send(&sprite, picture, Rect::new(0, 0, 3, 2), &mut all);
    assert_eq!(all, [[1, 1, 2, 3, 3, 0], [1, 1, 2, 3, 3, 0], [4, 4, 5, 6, 6, 0], [4, 4, 5, 6, 6, 0], [0; 6]]);
}

#[test]
fn parts_land_where_the_whole_put_them() {
    let picture = Pixels { width: 3, height: 4 };
    let sprite = Sprite { place: Rect::new(1, 1, 5, 4), turned: true };
    let mut all = [[0; 6]; 5];
    send(&sprite, picture, Rect::new(0, 0, 3, 4), &mut all);
    // The right column, 3 6 9 12, is on top.
    assert_eq!(all[0], [3, 3, 6, 9, 12, 12]);
    assert_eq!(all[4], [1, 1, 4, 7, 10, 10]);
    let mut parts = [[0; 6]; 5];
    for y in 0..4 {
        for x in 0..3 {
            send(&sprite, picture, Rect::new(x, y, x + 1, y + 1), &mut parts);
        }
    }
    assert_eq!(parts, all);
}
