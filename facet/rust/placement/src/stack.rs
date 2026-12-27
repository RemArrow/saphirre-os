use crate::restack::layers;
use std::collections::{HashMap, HashSet, VecDeque};

/// Which windows have to stay above which others, for example dialogs above the window they belong to.
/// Windows are known by a number that means nothing here.
#[derive(Debug, Default)]
pub struct Constraints {
    pairs: Vec<Pair>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pair {
    below: usize,
    above: usize,
}

/// A window and its layer: panels are in a higher one than normal windows, for example.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Layered {
    pub window: usize,
    pub layer: u32,
    /// The windows of an X11 program that belong together. 0 for all others.
    pub group: usize,
    pub screen: usize,
}

impl Constraints {
    /// Returns whether this is new.
    pub fn add(&mut self, below: usize, above: usize) -> bool {
        let pair = Pair { below, above };
        let new = below != above && !self.pairs.contains(&pair);
        if new {
            self.pairs.push(pair);
        }
        new
    }

    /// Returns whether there was such a constraint.
    pub fn remove(&mut self, below: usize, above: usize) -> bool {
        let before = self.pairs.len();
        self.pairs.retain(|&pair| pair != Pair { below, above });
        self.pairs.len() < before
    }

    pub fn forget(&mut self, window: usize) { self.pairs.retain(|pair| pair.below != window && pair.above != window); }

    /// Whether one window has to be above another, also by way of others in between. Constraints can go round in circles.
    pub fn applies(&self, below: usize, above: usize) -> bool {
        let mut seen = HashSet::from([below]);
        let mut open = vec![below];
        while let Some(window) = open.pop() {
            for pair in self.pairs.iter().filter(|pair| pair.below == window) {
                if pair.above == above {
                    return true;
                }
                if seen.insert(pair.above) {
                    open.push(pair.above);
                }
            }
        }
        false
    }

    /// Sorts windows by layer, and then lifts those that have to be above others. Apart from that, the order stays.
    /// `windows` and the result start at the bottom.
    pub fn arrange(&self, windows: &[Layered]) -> Vec<usize> {
        let mut layered: Vec<(u32, usize)> = layers(windows).into_iter().zip(windows.iter().map(|window| window.window)).collect();
        layered.sort_by_key(|&(layer, _)| layer);
        let mut stack: Vec<usize> = layered.into_iter().map(|(_, window)| window).collect();
        if self.pairs.is_empty() {
            return stack;
        }

        // Those that depend on nothing go first, and then what depends on them.
        let depends_on_any = |pair: usize| (0..self.pairs.len()).any(|other| self.depends(pair, other));
        let (mut waiting, first): (Vec<usize>, Vec<usize>) = (0..self.pairs.len()).partition(|&pair| depends_on_any(pair));
        let mut queue: VecDeque<usize> = self.topmost_first(first, &stack).into();
        while let Some(done) = queue.pop_front() {
            let position = |window| stack.iter().position(|&other| other == window);
            let (Some(below), Some(above)) = (position(self.pairs[done].below), position(self.pairs[done].above)) else { continue };
            if above < below {
                // This puts it right above, because the others move down by one.
                stack[above..=below].rotate_left(1);
            }
            let next = waiting.extract_if(.., |&mut pair| self.depends(pair, done)).collect();
            queue.extend(self.topmost_first(next, &stack));
        }
        stack
    }

    /// Whether one constraint can only be applied after another. If two windows both want to be above the other, the older
    /// constraint waits for the newer one, and so has the last word.
    fn depends(&self, pair: usize, other: usize) -> bool {
        let (this, that) = (self.pairs[pair], self.pairs[other]);
        that.above == this.below && (that.below != this.above || other > pair)
    }

    /// Lifting the topmost window first keeps the order among windows that belong to the same one.
    fn topmost_first(&self, mut pairs: Vec<usize>, stack: &[usize]) -> Vec<usize> {
        if pairs.len() > 1 {
            let positions: HashMap<usize, usize> = stack.iter().enumerate().map(|(position, &window)| (window, position)).collect();
            pairs.sort_by_key(|&pair| std::cmp::Reverse(positions.get(&self.pairs[pair].above)));
        }
        pairs
    }
}
