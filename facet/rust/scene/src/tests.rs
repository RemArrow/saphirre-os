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

/// A tree that only moves things, without the matrix library.
mod items {
    use crate::Size;
    use crate::atlas::Pixels;
    use crate::paint::{Area, Paint, Request, Scene, Surface, Window, cull};
    use crate::round::Round;
    use crate::surface;
    use crate::tree::{Change, Damage, Destination, Id, Matrix, Node, Space, Step, Tree, destination, restack, update};
    use crate::view::{Display, View, primary, viewport};
    use facet_geometry::{Point, Rect, View as Region, bounds_of};
    use std::cell::Cell;

    #[derive(Default)]
    struct Item {
        parent: Id,
        at: Point,
        node: Node,
        children: Vec<Id>,
        z: i32,
        scene: Cell<Option<Matrix>>,
        opaque: Vec<Rect<f64>>,
        dirty: Rect<i32>,
        surface: Surface,
        round: Round,
        background: Option<u32>,
    }

    struct Desk(Vec<Item>);

    impl Desk {
        fn add(&mut self, parent: Id, x: f64, y: f64, width: f64, height: f64) -> Id {
            let size = Size { width, height };
            let bounds = Rect::new(0., 0., width, height);
            let node = Node { bounds, size, opacity: 1., visible: true, explicit: true, effects: false };
            self.0.push(Item { parent, at: Point { x, y }, node, ..Item::default() });
            let id = self.0.len();
            if parent != 0 {
                self.item(parent).children.push(id);
            }
            id
        }

        fn item(&mut self, id: Id) -> &mut Item { &mut self.0[id - 1] }
    }

    impl Tree for Desk {
        fn step(&self, id: Id) -> Step {
            let Item { parent, at: position, .. } = self.0[id - 1];
            Step { parent, position, transformed: false }
        }
        fn node(&self, id: Id) -> Node { self.0[id - 1].node }
        fn children(&self, id: Id, _: bool) -> &[Id] { &self.0[id - 1].children }
        fn z(&self, id: Id) -> i32 { self.0[id - 1].z }
        fn matrix(&self, id: Id, _: bool) -> Matrix { self.0[id - 1].scene.get().unwrap() }
        fn cache(&self, id: Id, m: &Matrix) { self.0[id - 1].scene.set(Some(*m)); }
        fn map(&self, id: Id, space: Space, r: Rect<f64>, _: f64) -> Rect<f64> {
            let shift = |p: Point| r.translated(p.x, p.y);
            match space {
                Space::Parent => shift(self.0[id - 1].at),
                Space::Local | Space::Pixels => r,
                Space::Scene | Space::FromScene => unreachable!(),
            }
        }
    }

    struct Brush<'a>(&'a Desk);

    impl Paint for Brush<'_> {
        fn draws(&self, _: Id, _: bool) -> bool { true }
        fn round(&self, id: Id) -> Round { self.0.0[id - 1].round }
        fn opaque(&mut self, id: Id) -> Region<'_, f64> {
            let rects = &self.0.0[id - 1].opaque[..];
            Region { bounds: bounds_of(rects), rects: if rects.len() > 1 { rects } else { &[] } }
        }
        fn surface(&self, id: Id) -> Surface { self.0.0[id - 1].surface }
        fn black(&self, _: Id) -> bool { false }
        fn take(&mut self, id: Id) -> Region<'_, i32> { Region { bounds: self.0.0[id - 1].dirty, rects: &[] } }
        fn background(&self, id: Id) -> Option<u32> { self.0.0[id - 1].background }
    }

    const VIEW: View = View { rect: Rect { left: 0., top: 0., right: 1000., bottom: 800. }, scale: 1., offset: [0; 2] };

    #[test]
    fn places() {
        let mut desk = Desk(Vec::new());
        let root = desk.add(0, 0., 0., 0., 0.);
        let window = desk.add(root, 10.3, 20., 100., 50.);
        let button = desk.add(window, -5., 5.3, 10., 10.);
        assert_eq!(desk.bounds(window), Rect::new(-5., 0., 100., 50.));
        desk.update(root);
        assert_eq!(desk.matrix(button, true).0[2], [5.300000000000001, 25.3, 1.]);
        // Every step on the way snaps to the pixels on its own: 10.3 to 10.4, and 5.3 to 5.6.
        let r = Rect::new(0., 0., 10., 10.);
        assert_eq!(desk.in_view(button, r, 1.25).left, 12. / 1.25 + 1. / 1.25 - 6. / 1.25);
        assert_eq!(desk.painted(button, r, View { scale: 1.25, ..VIEW }), Rect::new(7, 32, 20, 45));
        assert!(desk.contents(root) && desk.ancestor(root, button) && !desk.ancestor(button, root));
        desk.item(window).node.visible = false;
        assert!(!desk.contents(root) && !desk.visible(button) && desk.scanout(root));
    }

    #[test]
    fn order() {
        let mut list = [1, 2, 3, 4];
        assert!(restack(&mut list, 1, 3, true));
        assert_eq!(list, [2, 3, 1, 4]);
        assert!(!restack(&mut list, 3, 1, false) && !restack(&mut list, 3, 3, true) && !restack(&mut list, 9, 3, true));
        assert!(restack(&mut list, 4, 2, false));
        assert_eq!(list, [4, 2, 3, 1]);
    }

    #[test]
    fn what_to_repaint() {
        let hidden = update(Change::Visibility, false);
        assert_eq!((hidden.before, hidden.after), (Damage::None, Damage::Scene));
        assert_eq!(update(Change::Size, false).after, Damage::None);
        assert!(update(Change::Position, true).transform && update(Change::Size, true).bounds);
        // Holes in the scene matter to what is below them, but have nothing to draw themselves.
        assert_eq!(destination(Damage::Scene, false, true, false), Destination::Scene);
        assert_eq!(destination(Damage::Bounds, false, true, false), Destination::Skip);
        assert_eq!(destination(Damage::Move, true, false, true), Destination::Schedule);
        assert_eq!(destination(Damage::Move, true, false, false), Destination::Item);
    }

    /// Two windows, the upper one covers the right half of the lower one.
    fn two(desk: &mut Desk) -> [Id; 4] {
        let (root, overlay) = (desk.add(0, 0., 0., 0., 0.), desk.add(0, 0., 0., 0., 0.));
        let (low, high) = (desk.add(root, 0., 0., 400., 400.), desk.add(root, 200., 0., 400., 400.));
        desk.item(root).node.bounds = Rect::new(0., 0., 600., 400.);
        desk.item(high).opaque.push(Rect::new(0., 0., 400., 400.));
        [root, overlay, low, high]
    }

    #[test]
    fn hidden_damage() {
        let mut desk = Desk(Vec::new());
        let [_, overlay, low, high] = two(&mut desk);
        desk.item(low).dirty = Rect::new(100, 100, 300, 200);
        let paint = |desk: &Desk| {
            let (mut brush, view) = (Brush(desk), VIEW);
            let mut windows: Vec<_> = [low, high]
                .map(|item| Window {
                    item,
                    opaque: Scene { tree: desk, paint: &mut brush, view }.opaque(item, 1., false),
                    bounds: desk.painted(item, desk.node(item).rect(), view),
                    draws: true,
                    ..Window::default()
                })
                .into();
            let dirty = Scene { tree: desk, paint: &mut brush, view }.damage(overlay, &mut windows, Area::default(), Area::default());
            let rest = cull(&mut windows, dirty.clone(), view.device_rect());
            (dirty.region().bounds, windows[0].dirty.region().bounds, windows[1].dirty.region().bounds, rest.region().bounds)
        };
        // Only what the upper window leaves over.
        let seen = Rect::new(100, 100, 200, 200);
        assert_eq!(paint(&desk), (seen, seen, Rect::default(), seen));
        // Blur draws its whole window again. What is opaque in it still hides the window below.
        desk.item(high).background = Some(20);
        let (all, upper) = (Rect::new(100, 0, 600, 400), Rect::new(200, 0, 600, 400));
        let (dirty, below, above, _) = paint(&desk);
        assert_eq!((dirty, below, above), (all, seen, upper));
        desk.item(high).opaque.clear();
        let (dirty, below, above, _) = paint(&desk);
        assert_eq!((dirty, below, above), (all, Rect::new(100, 0, 400, 400), upper));
    }

    #[test]
    fn layers() {
        let mut desk = Desk(Vec::new());
        let [root, overlay, low, high] = two(&mut desk);
        let cursor = desk.add(overlay, 900., 700., 24., 24.);
        let ask = |desk: &Desk, limit, blocked| {
            let request = Request { root, overlay, cursor, limit, software_cursor: false, blocked };
            Scene { tree: desk, paint: &mut Brush(desk), view: VIEW }.layers(request)
        };
        assert_eq!(ask(&desk, 3, false), [cursor, root]);
        assert_eq!(ask(&desk, 3, true), [root]);
        let video = Surface { dma: true, bits: 64, interval: 16_000_000 };
        desk.item(high).surface = video;
        assert_eq!(ask(&desk, 3, false), [cursor, high, root]);
        // The layer for everything else only counts once something needs it.
        assert_eq!(ask(&desk, 2, false), [cursor, high, root]);
        assert_eq!(ask(&desk, 1, false), [root]);
        // Below a round corner, but only because it's opaque.
        desk.item(high).round = Round([8.; 4]);
        assert_eq!(ask(&desk, 3, false), [cursor, root, high]);
        desk.item(high).opaque.clear();
        assert_eq!(ask(&desk, 3, false), [cursor, root]);
        desk.item(low).surface = Surface { interval: -1, ..video };
        assert_eq!(ask(&desk, 9, false), [cursor, root]);
    }

    #[test]
    fn screens() {
        let r = Rect::new(0.3, 0., 60.3, 40.);
        let sizes = [(256, 256), (64, 64), (128, 32), (64, 64)].map(|(width, height)| Pixels { width, height });
        assert_eq!(viewport(r, 1., &sizes), Rect::new(0., 0., 64., 64.));
        assert_eq!(viewport(r, 1., &sizes[2..3]), Rect::new(0., 0., 60., 40.));
        let other = View { rect: Rect::new(1000., 0., 3000., 1000.), ..VIEW };
        let displays = [Display { view: VIEW, refresh: 60 }, Display { view: other, refresh: 60 }, Display { view: other, refresh: 144 }];
        assert_eq!(primary(&displays, |_| Rect::new(900., 0., 1050., 10.)), 0);
        assert_eq!(primary(&displays, |_| Rect::new(950., 0., 1050., 10.)), 2);
        assert_eq!(primary(&displays, |_| Rect::new(-90., 0., -10., 10.)), 3);
    }

    #[test]
    fn windows() {
        use surface::{Window, estimate, force, sample};
        let mut window = Window { ready: true, desktop: true, activity: true, ..Window::default() };
        assert!(window.visible());
        window.minimized = true;
        assert!(!window.visible());
        force(&mut window.forced, 1 << 2, 1);
        assert!(window.visible());
        window.locked = true;
        assert!(!window.visible());
        force(&mut window.forced, 1 << 2, -2);
        assert_eq!(window.forced, [0; 4]);
        assert_eq!(sample(1000, 20, 7, 99), (1020, false));
        assert_eq!(sample(1000, 20, 7, 100), (1013, true));
        assert_eq!((estimate(300, 3, 0), estimate(300, 3, 100_000_001), estimate(0, 0, 0)), (Some(100), None, None));
    }
}
