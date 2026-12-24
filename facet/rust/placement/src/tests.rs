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
    assert_eq!(next_edge(&window, &others, Side::Left, 400.0, 0.0, true), 250.0);
    assert_eq!(next_edge(&window, &others, Side::Left, 400.0, 0.0, false), 199.0);
    assert_eq!(next_edge(&window, &others, Side::Left, 250.0, 0.0, true), 100.0);
    assert_eq!(next_edge(&window, &others, Side::Right, 600.0, 1000.0, true), 1000.0);
    assert_eq!(next_edge(&window, &others, Side::Up, 300.0, 0.0, true), 0.0);
    assert_eq!(next_edge(&window, &[other(450.0, 700.0, 10.0, 10.0)], Side::Down, 500.0, 800.0, true), 700.0);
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
    all.arrange(&windows.iter().map(|&window| Layered { window, layer: 0 }).collect::<Vec<_>>())
}

#[test]
fn stacking() {
    let layered = [(1, 2), (2, 0), (3, 2), (4, 1)].map(|(window, layer)| Layered { window, layer });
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
