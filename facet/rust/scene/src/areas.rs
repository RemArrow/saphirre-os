// SPDX-FileCopyrightText: 2022 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Whole regions at another place: each rectangle goes there on its own, and then they are one region again.
use facet_geometry::{Answer, Number, Rect, View as Region, from_unsorted_rects};

pub fn mapped<T: Number, U: Number>(region: &Region<T>, out: &mut Vec<Rect<U>>, place: impl FnMut(Rect<T>) -> Rect<U>) -> Answer<U> {
    // When rounded towards the inside, small ones disappear.
    let mut places = region.rects().iter().copied().map(place).filter(|rect| !rect.is_empty());
    let Some(first) = places.next() else { return Answer::Empty };
    // Most regions are just a rectangle, and that needs no list.
    let Some(second) = places.next() else { return Answer::One(first) };
    let all: Vec<_> = [first, second].into_iter().chain(places).collect();
    from_unsorted_rects(&all, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use facet_geometry::{from_rects_sorted_by_y, united};

    fn map(rects: &[Rect<i32>], place: impl Fn(Rect<i32>) -> Rect<i32>) -> (Answer<i32>, Vec<Rect<i32>>) {
        let mut list = Vec::new();
        let bounds = match from_rects_sorted_by_y(rects, &mut list) {
            Answer::Many(bounds) | Answer::One(bounds) => bounds,
            _ => Rect::default(),
        };
        let mut out = Vec::new();
        let answer = mapped(&Region { bounds, rects: &list }, &mut out, &place);
        if !matches!(answer, Answer::Many(_)) {
            out.clear();
        }
        // The slow way: one after the other.
        let (mut all, mut whole) = (Vec::new(), Rect::default());
        for rect in if list.is_empty() { rects } else { &list[..] } {
            let mut next = Vec::new();
            let one = Region { bounds: place(*rect), rects: &[] };
            match united(&Region { bounds: whole, rects: &all }, &one, &mut next) {
                Answer::Many(bounds) => (whole, all) = (bounds, next),
                Answer::One(bounds) => (whole, all) = (bounds, Vec::new()),
                Answer::Right => (whole, all) = (one.bounds, Vec::new()),
                Answer::Left | Answer::Empty => {}
            }
        }
        assert_eq!(out, all);
        (answer, out)
    }

    #[test]
    fn places_of_rectangles() {
        let stairs = [Rect::new(0, 0, 4, 2), Rect::new(2, 2, 8, 4), Rect::new(6, 4, 9, 9)];
        assert_eq!(map(&[], |rect| rect).0, Answer::Empty);
        assert_eq!(map(&stairs[..1], |rect| rect.translated(1, 1)).0, Answer::One(Rect::new(1, 1, 5, 3)));
        assert_eq!(map(&stairs, |rect| rect).0, Answer::Many(Rect::new(0, 0, 9, 9)));
        // Upside down
        map(&stairs, |rect| Rect::new(rect.left, -rect.bottom, rect.right, -rect.top));
        // Only one is left, or none.
        assert_eq!(map(&stairs, |rect| Rect::new(rect.left + 3, rect.top, rect.right - 2, rect.bottom)).0, Answer::One(Rect::new(5, 2, 6, 4)));
        assert_eq!(map(&stairs, |rect| Rect::new(rect.right, rect.top, rect.left, rect.bottom)).0, Answer::Empty);
        // All on top of each other
        map(&stairs, |rect| Rect::new(0, 0, rect.right - rect.left, 5));
    }
}
