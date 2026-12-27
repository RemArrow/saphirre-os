use super::*;

const AREA: Rect<f64> = Rect { left: 0.0, top: 0.0, right: 1000.0, bottom: 800.0 };

fn other(left: f64, top: f64, width: f64, height: f64) -> Other { Other { frame: Rect::new(left, top, left + width, top + height), weight: 1 } }

#[test]
fn smart_takes_the_first_free_place() {
    assert_eq!(smart((300.0, 200.0), &AREA, &[]), (0, 0));
    assert_eq!(smart((300.0, 200.0), &AREA, &[other(0.0, 0.0, 400.0, 300.0)]), (400, 0));
    assert_eq!(smart((700.0, 200.0), &AREA, &[other(0.0, 0.0, 400.0, 300.0)]), (0, 300));
    // A free place that isn't at the corner of anything: below one window and beside another.
    assert_eq!(smart((600.0, 400.0), &AREA, &[other(0.0, 0.0, 1000.0, 300.0), other(0.0, 300.0, 350.0, 500.0)]), (350, 300));
}

#[test]
fn smart_covers_as_little_as_possible() {
    let mut others = [other(0.0, 0.0, 500.0, 800.0), other(500.0, 0.0, 500.0, 800.0)];
    assert_eq!(smart((400.0, 400.0), &AREA, &others), (0, 0));
    others[0].weight = 16;
    assert_eq!(smart((400.0, 400.0), &AREA, &others), (500, 0));
    others[0].weight = 0;
    assert_eq!(smart((400.0, 400.0), &AREA, &others), (0, 0));
}

#[test]
fn smart_with_a_window_larger_than_the_screen() {
    let others = [other(0.0, 0.0, 500.0, 100.0)];
    assert_eq!(smart((400.0, 2000.0), &AREA, &others), (500, 0));
    assert_eq!(smart((4000.0, 200.0), &AREA, &others), (0, 0));
    assert_eq!(smart((4000.0, 2000.0), &AREA, &others), (0, 0));
}

#[test]
fn cascading() {
    let window = Rect::new(100.0, 100.0, 500.0, 400.0);
    let step = (20.0, 10.0);
    assert_eq!(cascade(&window, &AREA, step, &[]), window);
    let same = other(100.0, 100.0, 400.0, 300.0);
    let next = other(120.0, 110.0, 400.0, 300.0);
    assert_eq!(cascade(&window, &AREA, step, &[same]), next.frame);
    assert_eq!(cascade(&window, &AREA, step, &[same, next]), Rect::new(140.0, 120.0, 540.0, 420.0));
    // A larger window stays visible, and one that is behind it was hidden before.
    let larger = other(50.0, 50.0, 600.0, 600.0);
    assert_eq!(cascade(&window, &AREA, step, &[same, larger]), window);
    // There is no room to move.
    let full = Rect::new(0.0, 0.0, 1000.0, 800.0);
    assert_eq!(cascade(&full, &AREA, step, &[same]), full);
}

#[test]
fn staggering_starts_again_at_the_middle() {
    let mut stagger = Stagger::default();
    let area = Rect::new(0, 0, 1000, 800);
    assert_eq!(stagger.next((100.0, 100.0), &area), (48, 96));
    assert_eq!(stagger.next((100.0, 100.0), &area), (72, 144));
    for _ in 0..100 {
        let (x, y) = stagger.next((100.0, 100.0), &area);
        assert!(x <= 500 && y <= 400);
    }
    assert_eq!(stagger.next((990.0, 790.0), &area), (10, 10));
    assert_eq!(stagger, Stagger { x: 0, y: 0 });
}

#[test]
fn edges() {
    let window = Rect::new(400.0, 300.0, 600.0, 500.0);
    let others = [other(0.0, 0.0, 100.0, 800.0), other(200.0, 350.0, 50.0, 50.0), other(300.0, 600.0, 50.0, 50.0)];
    let to = |side, from, before| pack(&window, &AREA, &AREA, &others, side, from, before);
    assert_eq!(to(Side::Left, 400.0, true), 250.0);
    assert_eq!(to(Side::Left, 400.0, false), 199.0);
    assert_eq!(to(Side::Left, 250.0, true), 100.0);
    assert_eq!(to(Side::Right, 600.0, true), 1000.0);
    assert_eq!(to(Side::Up, 300.0, true), 0.0);
    assert_eq!(pack(&window, &AREA, &AREA, &[other(450.0, 700.0, 10.0, 10.0)], Side::Down, 500.0, true), 700.0);
}

#[test]
fn a_window_at_the_edge_goes_on_to_the_next_screen() {
    let window = Rect::new(0.0, 300.0, 200.0, 500.0);
    let beside = Rect::new(-1000.0, 0.0, 0.0, 800.0);
    assert_eq!(pack(&window, &AREA, &beside, &[], Side::Left, 0.0, true), -1000.0);
    assert_eq!(pack(&window, &AREA, &beside, &[other(-300.0, 400.0, 100.0, 10.0)], Side::Left, 0.0, true), -200.0);
    // There is none.
    assert_eq!(pack(&window, &AREA, &AREA, &[], Side::Left, 0.0, true), 0.0);
    assert_eq!(pack(&window, &AREA, &AREA, &[], Side::Down, 900.0, true), 900.0);
}

const ZONES: Zones = Zones { border: 10.0, window: 10.0, center: 0.0, only_beyond: false };

fn moved_to(x: f64, y: f64, others: &[Other], zones: &Zones) -> (f64, f64) {
    let others: Vec<_> = others.iter().map(|other| other.frame).collect();
    snap_position(&Rect::new(x, y, x + 200.0, y + 100.0), &AREA, &others, zones, 1.0, [false; 2], false)
}

#[test]
fn moving_close_to_something() {
    assert_eq!(moved_to(300.0, 300.0, &[], &ZONES), (300.0, 300.0));
    assert_eq!(moved_to(8.0, -8.0, &[], &ZONES), (0.0, 0.0));
    assert_eq!(moved_to(795.0, 705.0, &[], &ZONES), (800.0, 700.0));
    let others = [other(300.0, 300.0, 200.0, 150.0)];
    assert_eq!(moved_to(505.0, 340.0, &others, &ZONES), (500.0, 340.0));
    // The edges line up as soon as they touch.
    assert_eq!(moved_to(505.0, 307.0, &others, &ZONES), (500.0, 300.0));
    assert_eq!(moved_to(505.0, 355.0, &others, &ZONES), (500.0, 350.0));
    let beyond = Zones { only_beyond: true, ..ZONES };
    assert_eq!(moved_to(505.0, 340.0, &others, &beyond), (505.0, 340.0));
    assert_eq!(moved_to(495.0, 340.0, &others, &beyond), (500.0, 340.0));
}

#[test]
fn moving_close_to_the_center() {
    let zones = Zones { center: 20.0, ..ZONES };
    assert_eq!(moved_to(390.0, 360.0, &[], &zones), (400.0, 350.0));
    assert_eq!(moved_to(390.0, 100.0, &[], &zones), (390.0, 100.0));
    assert_eq!(moved_to(5.0, 360.0, &[], &zones), (0.0, 350.0));
    assert_eq!(moved_to(390.0, 5.0, &[], &zones), (400.0, 0.0));
}

#[test]
fn maximized_windows_stay_longer() {
    let window = Rect::new(-50.0, 20.0, 950.0, 120.0);
    assert_eq!(snap_position(&window, &AREA, &[], &ZONES, 1.0, [true, false], false), (0.0, 20.0));
    assert_eq!(snap_position(&window, &AREA, &[], &ZONES, 1.0, [false, false], false), (-50.0, 20.0));
}

#[test]
fn resizing() {
    let window = Rect::new(100.0, 100.0, 295.0, 304.0);
    let others = [Rect::new(300.0, 50.0, 500.0, 300.0)];
    let size = |gravity| snap_size(&window, &AREA, &others, &ZONES, gravity);
    assert_eq!(size(Gravity::Right), Rect::new(100.0, 100.0, 300.0, 304.0));
    assert_eq!(size(Gravity::Left), window);
    // Down here there is nothing beside it, but the corner attracts.
    assert_eq!(size(Gravity::BottomRight), Rect::new(100.0, 100.0, 300.0, 300.0));
    assert_eq!(size(Gravity::Bottom), window);
    let window = Rect::new(4.0, 9.0, 995.0, 780.0);
    assert_eq!(snap_size(&window, &AREA, &[], &ZONES, Gravity::TopLeft), Rect::new(0.0, 0.0, 995.0, 780.0));
}

fn arranged(constraints: &[(usize, usize)], windows: &[usize]) -> Vec<usize> {
    let mut all = Constraints::default();
    for &(below, above) in constraints {
        assert!(all.add(below, above));
    }
    all.arrange(&windows.iter().map(|&window| Layered { window, ..Default::default() }).collect::<Vec<_>>())
}

#[test]
fn stacking() {
    let layered = [(1, 2), (2, 0), (3, 2), (4, 1)].map(|(window, layer)| Layered { window, layer, ..Default::default() });
    assert_eq!(Constraints::default().arrange(&layered), [2, 4, 1, 3]);
    assert_eq!(arranged(&[], &[3, 1, 2]), [3, 1, 2]);
    // A dialog comes along with its window, and so does the dialog's own dialog.
    assert_eq!(arranged(&[(1, 2), (2, 3)], &[3, 2, 1, 4]), [1, 2, 3, 4]);
    assert_eq!(arranged(&[(1, 2), (1, 3)], &[3, 2, 1, 4]), [1, 3, 2, 4]);
    assert_eq!(arranged(&[(1, 2), (1, 3)], &[1, 4, 3, 2]), [1, 4, 3, 2]);
    // One of them isn't there.
    assert_eq!(arranged(&[(1, 9), (9, 2)], &[2, 1]), [2, 1]);
}

#[test]
fn constraints_that_go_round_in_circles() {
    assert_eq!(arranged(&[(1, 2), (2, 1)], &[2, 1]), [1, 2]);
    assert_eq!(arranged(&[(2, 1), (1, 2)], &[2, 1]), [2, 1]);
    assert_eq!(arranged(&[(1, 2), (2, 3), (3, 1)], &[3, 2, 1]), [3, 2, 1]);
    let mut all = Constraints::default();
    assert!(all.add(1, 2) && all.add(2, 3) && all.add(3, 1));
    assert!(!all.add(1, 2) && !all.add(4, 4));
    // KWin never comes back from this one.
    assert!(!all.applies(1, 4));
    assert!(all.applies(1, 3) && all.applies(3, 2));
    all.forget(3);
    assert!(all.applies(1, 2) && !all.applies(2, 3));
    assert!(all.remove(1, 2) && !all.remove(1, 2));
}

mod drag {
    use crate::Gravity;
    use crate::drag::{Edges, Field, Hold, Size, Target, grip, hang, move_corner, move_step, pull, resize_step, set_size, target};
    use facet_geometry::{Point, Rect};

    const SCREEN: Rect<f64> = Rect { left: 0.0, top: 0.0, right: 1000.0, bottom: 800.0 };
    const ANY: Size = Size { width: 1e9, height: 1e9 };
    const NONE: Size = Size { width: 0.0, height: 0.0 };

    fn at(x: f64, y: f64) -> Point { Point { x, y } }
    fn rect(left: f64, top: f64, right: f64, bottom: f64) -> Rect<f64> { Rect::new(left, top, right, bottom) }
    fn field<'a>(screens: &'a [Rect<f64>], struts: &'a [Rect<f64>]) -> Field<'a> { Field { area: SCREEN, screens, struts, visible: Size { width: 100.0, height: 30.0 } } }

    #[test]
    fn hanging_on_the_pointer() {
        let hung = hang(&Rect::new(0.0, 0.0, 400.0, 300.0), Point { x: 0.25, y: 0.1 }, Point { x: 500.0, y: 20.0 });
        assert_eq!(hung, Rect::new(400.0, -10.0, 800.0, 290.0));
    }

    #[test]
    fn only_the_pulled_edges_move() {
        let window = rect(100.0, 100.0, 300.0, 200.0);
        // Held in the middle, so the edge stays as far from the pointer as it was.
        let middle = at(0.5, 0.5);
        assert_eq!(pull(&window, middle, at(250.0, 170.0), Gravity::Right), rect(100.0, 100.0, 350.0, 200.0));
        assert_eq!(pull(&window, middle, at(250.0, 170.0), Gravity::TopLeft), rect(150.0, 120.0, 300.0, 200.0));
        assert_eq!(pull(&window, middle, at(250.0, 170.0), Gravity::Center), window);
        let size = Size { width: 50.0, height: 60.0 };
        assert_eq!(set_size(&window, size, Gravity::BottomLeft), rect(250.0, 100.0, 300.0, 160.0));
        assert_eq!(set_size(&window, size, Gravity::Top), rect(100.0, 140.0, 300.0, 200.0));
        assert_eq!(move_corner(&window, at(1.0, 2.0), Gravity::TopRight), rect(100.0, 2.0, 1.0, 200.0));
        assert_eq!(move_corner(&window, at(1.0, 2.0), Gravity::BottomRight), rect(100.0, 100.0, 1.0, 200.0), "the bottom follows the pointer");
        assert_eq!(move_corner(&window, at(1.0, 222.0), Gravity::Bottom), rect(100.0, 100.0, 300.0, 222.0));
    }

    #[test]
    fn a_moved_title_bar_stays_in_sight() {
        let panel = [rect(0.0, 760.0, 1000.0, 800.0)];
        let (screens, moved) = ([SCREEN], |x: f64, y: f64| rect(x, y, x + 300.0, y + 200.0));
        let field = field(&screens, &panel);
        assert_eq!(field.moved(&moved(200.0, 100.0)), Some(at(200.0, 100.0)));
        assert_eq!(field.moved(&moved(200.0, -50.0)), Some(at(200.0, 0.0)));
        assert_eq!(field.moved(&moved(200.0, 790.0)), Some(at(200.0, 730.0)), "above the panel");
        assert_eq!((field.moved(&moved(-290.0, 100.0)), field.moved(&moved(990.0, 100.0))), (Some(at(-200.0, 100.0)), Some(at(900.0, 100.0))));
        // Nothing of the area is on a screen.
        assert_eq!(Field { screens: &[], ..field }.moved(&moved(200.0, 100.0)), None);
    }

    #[test]
    fn a_resized_window_keeps_its_limits() {
        let screens = [SCREEN];
        let field = field(&screens, &[]);
        let window = rect(100.0, -40.0, 500.0, 300.0);
        assert_eq!(field.resized(&window, Gravity::Top, NONE, ANY), Some(at(100.0, 0.0)));
        assert_eq!(field.resized(&window, Gravity::TopRight, NONE, ANY), Some(at(500.0, 0.0)));
        // It would have to be higher than it may be.
        assert_eq!(field.resized(&window, Gravity::Top, NONE, Size { width: 1e9, height: 100.0 }), Some(at(100.0, 200.0)));
        assert_eq!(field.resized(&window, Gravity::Top, Size { width: 0.0, height: 400.0 }, ANY), None);
        assert_eq!(field.resized(&rect(100.0, 100.0, 300.0, 110.0), Gravity::Bottom, NONE, ANY), Some(at(100.0, 130.0)));
    }

    #[test]
    fn edges_say_what_happens() {
        let right = [Rect::new(1000, 0, 2000, 800)];
        let edges = Edges { tile: true, maximize: true, corner: 0.25 };
        let drop = |x, y| target(x, y, &SCREEN, &right, &edges);
        assert_eq!(drop(500, 400), Target::default());
        assert_eq!(drop(500, 3), Target { tile: 0, maximize: true, passing: false });
        assert_eq!(drop(10, 400), Target { tile: 1, maximize: false, passing: false });
        assert_eq!(drop(990, 100), Target { tile: 2 + 4, maximize: false, passing: true });
        assert_eq!(drop(10, 700), Target { tile: 1 + 8, maximize: false, passing: false });
        // Without tiles, the upper corners maximize as well.
        assert_eq!(target(990, 2, &SCREEN, &right, &Edges { tile: false, ..edges }), Target { tile: 0, maximize: true, passing: false });
    }

    #[test]
    fn a_window_is_grabbed_by_the_closest_edge() {
        let window = Size { width: 900.0, height: 600.0 };
        let grabbed = |x, y| grip(at(x, y), window);
        assert_eq!(grabbed(10.0, 10.0), Gravity::TopLeft);
        assert_eq!(grabbed(450.0, 199.0), Gravity::Top);
        assert_eq!(grabbed(449.0, 300.0), Gravity::Left);
        assert_eq!(grabbed(450.0, 300.0), Gravity::Right);
        assert_eq!(grabbed(600.0, 400.0), Gravity::BottomRight);
    }

    #[test]
    fn a_maximized_window_keeps_the_direction_that_nobody_pulls() {
        let (to, free) = (rect(40.0, 0.0, 1920.0, 1080.0), rect(300.0, 200.0, 900.0, 700.0));
        let step = resize_step(&to, &free, false, 3, Gravity::Left);
        assert_eq!((step.hold, step.maximized), (Hold::Maximized, 1));
        assert_eq!(step.free, Rect { left: 40.0, right: 1920.0, ..free });
        let step = resize_step(&to, &free, false, 1, Gravity::Left);
        assert_eq!(step.hold, Hold::Free);
        let step = resize_step(&to, &free, false, 1, Gravity::TopLeft);
        assert_eq!((step.hold, step.maximized, step.free), (Hold::Maximized, 0, to));
    }

    #[test]
    fn a_window_that_is_maximized_only_in_height_moves_sideways() {
        let from = rect(100.0, 0.0, 900.0, 1080.0);
        let sideways = Rect { left: 110.0, right: 910.0, ..from };
        assert_eq!(move_step(&from, &sideways, true, 1), Hold::Free);
        assert_eq!(move_step(&from, &sideways, true, 2), Hold::Maximized);
        assert_eq!(move_step(&from, &sideways, true, 0), Hold::Tile);
    }
}
