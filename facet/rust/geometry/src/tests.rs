//! KWin's own tests for regions are in `autotests/test_region.cpp` and run through the C++ side. These check
//! the results against the plainest possible region: a grid of pixels that are in or out.
use super::*;

const SIZE: usize = 12;
type Grid = [[bool; SIZE]; SIZE];

/// A small generator, so that a failure can be repeated.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, sides: i32) -> i32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as i32
    }
    fn rects(&mut self) -> Vec<Rect<i32>> {
        (0..self.roll(7))
            .map(|_| {
                let (x, y) = (self.roll(SIZE as i32), self.roll(SIZE as i32));
                Rect::new(x, y, x + 1 + self.roll(SIZE as i32 - x), y + 1 + self.roll(SIZE as i32 - y))
            })
            .collect()
    }
}

#[derive(Clone, Debug, Default)]
struct Owned {
    bounds: Rect<i32>,
    rects: Vec<Rect<i32>>,
}

impl Owned {
    fn new(answer: Answer<i32>, out: &[Rect<i32>], left: &Owned, right: &Owned) -> Owned {
        match answer {
            Answer::Empty => Owned::default(),
            Answer::Left => left.clone(),
            Answer::Right => right.clone(),
            Answer::One(bounds) => Owned { bounds, rects: vec![] },
            Answer::Many(bounds) => Owned { bounds, rects: out.to_vec() },
        }
    }
    fn from(rects: &[Rect<i32>]) -> Owned {
        let mut out = vec![];
        let answer = from_unsorted_rects(rects, &mut out);
        Owned::new(answer, &out, &Owned::default(), &Owned::default())
    }
    fn view(&self) -> View<'_, i32> { View { bounds: self.bounds, rects: &self.rects } }

    /// The pixels, after checking that the region is stored the way it should be.
    fn grid(&self) -> Grid {
        let view = self.view();
        assert_ne!(self.rects.len(), 1, "one rectangle needs no list");
        assert_eq!(bounds_of(view.rects()), self.bounds);
        for pair in view.rects().windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let neighbours = a.top == b.top && a.bottom == b.bottom && a.right < b.left;
            assert!(neighbours || a.bottom <= b.top, "{a:?} and {b:?} are out of order or touch");
        }
        let mut grid = Grid::default();
        for r in view.rects() {
            assert!(!r.is_empty());
            for y in r.top..r.bottom {
                for x in r.left..r.right {
                    grid[y as usize][x as usize] = true;
                }
            }
        }
        grid
    }
}

fn paint(rects: &[Rect<i32>]) -> Grid {
    std::array::from_fn(|y| std::array::from_fn(|x| rects.iter().any(|r| r.contains_point(x as i32, y as i32))))
}

type Combine = fn(&View<i32>, &View<i32>, &mut Vec<Rect<i32>>) -> Answer<i32>;
type Pixel = fn(bool, bool) -> bool;

#[test]
fn combining_regions_matches_combining_pixels() {
    let operations: [(Combine, Pixel); 4] =
        [(united, |a, b| a | b), (subtracted, |a, b| a & !b), (xored, |a, b| a ^ b), (intersected, |a, b| a & b)];
    let mut dice = Dice(0x5af1);
    for _ in 0..20_000 {
        let (left, right) = (dice.rects(), dice.rects());
        let (a, b) = (Owned::from(&left), Owned::from(&right));
        let (left, right) = (paint(&left), paint(&right));
        assert_eq!((a.grid(), b.grid()), (left, right));
        for (combine, expected) in operations {
            let mut out = vec![];
            let result = Owned::new(combine(&a.view(), &b.view(), &mut out), &out, &a, &b).grid();
            assert_eq!(result, std::array::from_fn(|y| std::array::from_fn(|x| expected(left[y][x], right[y][x]))), "{a:?} {b:?}");
        }
        let shared = (0..SIZE).any(|y| (0..SIZE).any(|x| left[y][x] && right[y][x]));
        assert_eq!(a.view().intersects(&b.view()), shared);
    }
}

#[test]
fn asking_about_points_and_rectangles() {
    let mut dice = Dice(0x0a11);
    for _ in 0..5_000 {
        let region = Owned::from(&dice.rects());
        let (view, grid) = (region.view(), region.grid());
        for (y, row) in grid.iter().enumerate() {
            for (x, inside) in row.iter().enumerate() {
                assert_eq!(view.contains_point(x as i32, y as i32), *inside);
            }
        }
        for rect in dice.rects() {
            let mut pixels = (rect.top..rect.bottom).flat_map(|y| (rect.left..rect.right).map(move |x| (x, y))).map(|(x, y)| grid[y as usize][x as usize]);
            assert_eq!(view.intersects_rect(&rect), pixels.clone().any(|p| p));
            assert_eq!(view.contains(&rect), pixels.all(|p| p), "{region:?} {rect:?}");
        }
    }
}

#[test]
fn everything_stays_everything() {
    let mut everything = Rect::<i32>::infinite();
    translate(&mut everything, &mut [], 100, -100);
    let view = View { bounds: everything, rects: &[] };
    assert!(view.is_infinite());
    assert_eq!(scaled_and_rounded_out(&view, 1.5, 1.5, &mut vec![]), Answer::Left);
    assert_eq!(scaled(&view, 1.5, 1.5, &mut vec![]), Answer::One(Rect::infinite()));
    let mut large = Rect::<f64>::infinite();
    scale(&mut large, &mut [], 2.0, 2.0);
    for rounding in [Rounding::Nearest, Rounding::In, Rounding::Out] {
        assert_eq!(rounded(&View { bounds: large, rects: &[] }, rounding, &mut vec![]), Answer::One(Rect::infinite()));
    }
}

#[test]
fn rounding_drops_slivers_and_keeps_what_is_touched() {
    let rects = [Rect::new(0.2, 0.0, 0.4, 1.0), Rect::new(1.6, 0.0, 3.4, 1.0)];
    let view = View { bounds: bounds_of(&rects), rects: &rects };
    let mut out = vec![];
    assert_eq!(rounded(&view, Rounding::Nearest, &mut out), Answer::One(Rect::new(2, 0, 3, 1)));
    assert_eq!(rounded(&view, Rounding::In, &mut out), Answer::One(Rect::new(2, 0, 3, 1)));
    assert_eq!(rounded(&view, Rounding::Out, &mut out), Answer::One(Rect::new(0, 0, 4, 1)));
}

#[test]
fn turning_a_display() {
    let size = (30, 20);
    let rect = Rect::new(3, 2, 10, 7);
    for a in Transform::ALL {
        let turned = a.rect(&rect, size);
        assert_eq!(a.inverted().rect(&turned, a.size(size)), rect, "{a:?}");
        assert_eq!(a.then(a.inverted()), Transform::Normal);
        // Corners go where the rectangle goes.
        let (x, y) = a.point((3, 2), size);
        assert!((x == turned.left || x == turned.right) && (y == turned.top || y == turned.bottom), "{a:?}");
        for b in Transform::ALL {
            assert_eq!(a.then(b).rect(&rect, size), b.rect(&turned, a.size(size)), "{a:?} then {b:?}");
        }
    }
    assert_eq!(Transform::Rotate90.rect(&rect, size), Rect::new(2, 20, 7, 27));
    assert_eq!(Transform::Flip.rect(&rect, size), Rect::new(20, 2, 27, 7));
}
