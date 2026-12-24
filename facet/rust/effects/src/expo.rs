// SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2024 Yifan Zhu <fanzhuyifan@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pack windows into rows of similar heights. For columns, work in a mirror about y = x.
use facet_geometry::{Margins, Point, Rect};
use std::collections::VecDeque;

type Frame = Rect<f64>;
type Border = Margins<f64>;

#[repr(C)]
pub struct Layout {
    pub width: f64,
    pub height: f64,
    pub margin: Border,
    pub min_length: f64,
    pub max_gap: f64,
    pub max_scale: f64,
    pub ideal: f64,
    pub tolerance: f64,
    pub columns: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Cell {
    pub frame: Frame,
    pub border: Border,
}

fn size(r: Frame) -> Point { Point { x: r.right - r.left, y: r.bottom - r.top } }
fn center(r: Frame) -> Point { Point { x: r.left, y: r.top } + size(r) * 0.5 }
// Goes through the size, which rounds, as in the original.
fn transpose(r: Frame) -> Frame { Frame::new(r.top, r.left, r.top + size(r).y, r.left + size(r).x) }

fn shrink(r: Frame, m: Border) -> Frame {
    Frame::new(r.left + m.left, r.top + m.top, r.right - m.right, r.bottom - m.bottom)
}

fn margins(m: Border, f: impl Fn(f64) -> f64) -> Border {
    Border { left: f(m.left), top: f(m.top), right: f(m.right), bottom: f(m.bottom) }
}

// Like std::min, including when just one operand is NaN.
fn min(a: f64, b: f64) -> f64 { if b < a { b } else { a } }

fn fit(mut r: Frame, target: Frame) -> Frame {
    let scale = min(size(target).x / size(r).x, size(target).y / size(r).y);
    r.right = r.left + size(r).x * scale;
    r.bottom = r.top + size(r).y * scale;
    let at = center(target) - size(r) * 0.5;
    Frame::new(at.x, at.y, r.right + (at.x - r.left), r.bottom + (at.y - r.top))
}

pub fn interpolate(r: Frame, natural: Frame, offset: Point, t: f64) -> Frame {
    let x = r.left * t + (natural.left + offset.x) * (1.0 - t);
    let y = r.top * t + (natural.top + offset.y) * (1.0 - t);
    let s = size(r) * t + size(natural) * (1.0 - t);
    Frame::new(x, y, x + s.x, y + s.y)
}

struct Window {
    center: Point,
    size: Point,
}

struct Row {
    start: usize,
    end: usize,
    width: f64,
    height: f64,
}

#[derive(Default)]
struct Packing {
    rows: Vec<Row>,
    width: f64,
    height: f64,
}

// Hirschberg and Larmore's Bridge algorithm. A candidate can only beat an earlier
// break from some point onwards. Find that point and see if the later break wins there.
fn dominated(a: usize, b: usize, c: usize, n: usize, cost: impl Fn(usize, usize) -> f64) -> bool {
    if cost(a, n) <= cost(b, n) {
        return true;
    }
    let (mut low, mut high) = (c, n);
    while high - low >= 2 {
        let mid = low.midpoint(high);
        if cost(a, mid) <= cost(b, mid) {
            low = mid;
        } else {
            high = mid;
        }
    }
    cost(c, high) <= cost(b, high)
}

// Least weight subsequence, using the Basic algorithm. Keep a deque of possible
// starts for the last row. A row exceeding the strip costs more than n single rows.
fn breaks(sums: &[f64], width: f64, ideal: f64) -> Vec<usize> {
    let n = sums.len() - 1;
    let mut start = vec![0; n + 1];
    let mut least = vec![0.0; n + 1];
    let mut candidates = VecDeque::from([0]);
    let penalty = |i: usize, j: usize| {
        let length = sums[j] - sums[i];
        let d = length - ideal;
        if length < ideal {
            d * d / ideal / ideal
        } else {
            sums.len() as f64 * d * d / (width - ideal) / (width - ideal)
        }
    };
    for j in 1..n {
        start[j] = candidates[0];
        least[j] = least[start[j]] + penalty(start[j], j);
        let cost = |i: usize, k| least[i] + penalty(i, k);
        candidates.push_back(j);
        while candidates.len() >= 2 && cost(candidates[1], j + 1) <= cost(candidates[0], j + 1) {
            candidates.pop_front();
        }
        candidates.pop_back();
        while let len @ 2.. = candidates.len() {
            if !dominated(candidates[len - 2], candidates[len - 1], j, n, cost) {
                break;
            }
            candidates.pop_back();
        }
        if candidates.back().is_none_or(|&i| cost(j, n) < cost(i, n)) {
            candidates.push_back(j);
        }
    }
    start[n] = candidates[0];
    start
}

impl Packing {
    fn new(windows: &[Window], ids: &[usize], sums: &[f64], width: f64, ideal: f64) -> Self {
        let starts = breaks(sums, width, width * ideal);
        let mut result = Packing::default();
        let mut end = ids.len();
        while end > 0 {
            let start = starts[end];
            // Subtract from the strip, as in ExpoLayer, to keep the same rounding.
            let left = ids[start..end].iter().fold(width, |w, &id| w - windows[id].size.x);
            let height = windows[ids[end - 1]].size.y;
            result.rows.push(Row { start, end, width: width - left, height });
            end = start;
        }
        result.rows.reverse();
        for row in &result.rows {
            result.width = result.width.max(row.width);
            result.height += row.height;
        }
        result
    }

    fn scale(&self, area: Point) -> f64 { min(area.x / self.width, area.y / self.height) }
}

impl Layout {
    fn pack(&self, area: Point, windows: &[Window], ids: &[usize]) -> Packing {
        let mut sums = vec![0.0];
        let mut low = 0.0_f64;
        for (i, &id) in ids.iter().enumerate() {
            let width = windows[id].size.x;
            low = low.max(width);
            sums.push(sums[i] + width);
        }
        low /= self.ideal;
        let mut high = sums[ids.len()] / self.ideal;
        let target = area.y / area.x;
        let pack = |width| Packing::new(windows, ids, &sums, width, self.ideal);
        let mut narrow = pack(low);
        if narrow.height / narrow.width <= target {
            return narrow;
        }
        let mut wide = pack(high);
        if wide.height / wide.width >= target {
            return wide;
        }
        while high / low > 1.0 + self.tolerance {
            let mid = (low * high).sqrt();
            // A zero tolerance can leave the same two adjacent floats forever.
            if !(low < mid && mid < high) {
                break;
            }
            let next = pack(mid);
            if next.height / next.width > target {
                low = mid;
                narrow = next;
            } else {
                high = next.width;
                wide = next;
            }
        }
        if narrow.scale(area) > wide.scale(area) { narrow } else { wide }
    }

    /// Cells arrive in persistent key order. Equal heights and positions keep that order.
    pub fn arrange(&self, cells: &mut [Cell]) {
        if cells.is_empty() {
            return;
        }
        let total: f64 = cells.iter().map(|c| size(c.frame).x * size(c.frame).y).sum();
        let estimate = ((self.width * self.height / total).sqrt() * 0.7).clamp(0.1, 10.0);
        let mut area = Point { x: self.width, y: self.height };
        let mut m = margins(self.margin, |v| v * min(area.x, area.y));
        let min_size = area * min(self.min_length, 1.0);
        let max_size = area * 4.0;
        let clip = |v: f64, lo: f64, hi: f64| min(if v < lo { lo } else { v }, hi);
        let windows: Vec<_> = cells.iter().map(|c| {
            let mut r = c.frame.grown(&margins(c.border, |v| v / estimate));
            let mut center = center(r);
            r.right = r.left + clip(size(r).x, min_size.x, max_size.x);
            r.bottom = r.top + clip(size(r).y, min_size.y, max_size.y);
            r = r.grown(&m);
            if self.columns {
                std::mem::swap(&mut center.x, &mut center.y);
                r = transpose(r);
            }
            Window { center, size: size(r) }
        }).collect();
        if self.columns {
            std::mem::swap(&mut area.x, &mut area.y);
            m = Border { left: m.top, top: m.right, right: m.bottom, bottom: m.left };
        }

        // Sort NaNs together so even malformed inputs give a total ordering.
        let cmp = |a: f64, b: f64| a.partial_cmp(&b).unwrap_or_else(|| a.is_nan().cmp(&b.is_nan()));
        let mut ids: Vec<_> = (0..cells.len()).collect();
        ids.sort_by(|&i, &j| {
            let (a, b) = (&windows[i], &windows[j]);
            cmp(a.size.y, b.size.y).then_with(|| cmp(a.center.y, b.center.y))
        });
        let packing = self.pack(area, &windows, &ids);
        let scale = min(packing.scale(area), self.max_scale);
        m = margins(m, |v| v * scale);
        let gap = |space: f64, count: usize, normal: f64| {
            let step = min(self.max_gap * normal, space / (count + 1) as f64);
            ((space - step * (count - 1) as f64) / 2.0, step)
        };
        let (mut y, dy) = gap(area.y - packing.height * scale, packing.rows.len(), m.top + m.bottom);
        for row in packing.rows {
            let row_ids = &mut ids[row.start..row.end];
            row_ids.sort_by(|&a, &b| cmp(windows[a].center.x, windows[b].center.x));
            let (mut x, dx) = gap(area.x - row.width * scale, row_ids.len(), m.left + m.right);
            for &id in row_ids.iter() {
                let s = windows[id].size;
                let top = y + (row.height - s.y) * scale / 2.0;
                let r = Frame::new(x, top, x + s.x * scale, top + s.y * scale);
                x += size(r).x + dx;
                let mut target = shrink(r, m);
                if self.columns {
                    target = transpose(target);
                }
                let cell = &mut cells[id];
                let inset = shrink(target, cell.border);
                if !inset.is_empty() {
                    target = inset;
                }
                cell.frame = fit(cell.frame, target);
            }
            y += row.height * scale + dy;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> Layout {
        Layout { width: 800.0, height: 600.0, margin: Border::default(), min_length: 0.15,
            max_gap: 1.5, max_scale: 1.0, ideal: 0.8, tolerance: 0.2, columns: false }
    }

    #[test]
    fn equal_windows_keep_order() {
        let mut cells = [Cell { frame: Frame::new(-5.0, 10.0, 195.0, 110.0), border: Border::default() }; 2];
        layout().arrange(&mut []);
        layout().arrange(&mut cells);
        assert_eq!(cells[0].frame, Frame::new(300.0, 200.0, 500.0, 300.0));
        assert_eq!(cells[1].frame.top, 300.0);
    }

    #[test]
    fn columns_and_zero_tolerance() {
        let mut cells = [Cell { frame: Frame::new(0.0, 0.0, 400.0, 300.0), border: Border::default() }; 17];
        Layout { columns: true, tolerance: 0.0, ..layout() }.arrange(&mut cells);
        assert!(cells[0].frame.bottom <= cells[1].frame.top + 1e-10);
    }
}
