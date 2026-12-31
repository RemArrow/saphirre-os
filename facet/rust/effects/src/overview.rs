// SPDX-FileCopyrightText: 2021 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The overview of all windows, and the grid of all desktops. Three ways lead there: from the desktop into the overview,
//! from the overview on to the grid, and from the desktop straight into the grid. Fingers can hold each of them halfway, and
//! only one of them may move at a time, so the others stop.

use crate::toggle::Status;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way { Overview, Between, Grid }

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deed {
    /// Shows the effect with an empty search field.
    Begin,
    /// Ends the effect as soon as everything has moved back.
    Leave,
    Stop, Open, Close,
}

/// What to do, and with which way if it's about one
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub deed: Deed,
    pub way: Way,
}

const BEGIN: Step = Step { deed: Deed::Begin, way: Way::Overview };
const LEAVE: Step = Step { deed: Deed::Leave, way: Way::Overview };
const fn stop(way: Way) -> Step { Step { deed: Deed::Stop, way } }
const fn open(way: Way) -> Step { Step { deed: Deed::Open, way } }
const fn close(way: Way) -> Step { Step { deed: Deed::Close, way } }

/// What follows, in this order, when one of the ways is somewhere else.
pub fn follow(way: Way, status: Status) -> &'static [Step] {
    use Way::*;
    match (way, status) {
        (Overview, Status::Opening) => const { &[BEGIN, stop(Grid)] },
        (Overview, Status::On) => const { &[BEGIN, stop(Grid), close(Between)] },
        (Overview, Status::Closing) => const { &[stop(Between)] },
        (Overview, Status::Off) => const { &[stop(Between), close(Grid), LEAVE] },
        (Between, Status::Opening) => const { &[stop(Overview)] },
        (Between, Status::On) => const { &[stop(Overview), open(Grid)] },
        (Between, Status::Closing) => const { &[stop(Grid)] },
        (Between, Status::Off) => const { &[open(Overview), stop(Grid)] },
        (Grid, Status::Opening) => const { &[BEGIN, stop(Overview)] },
        (Grid, Status::On) => const { &[BEGIN, stop(Overview), open(Between)] },
        (Grid, Status::Closing) => const { &[stop(Between)] },
        (Grid, Status::Off) => const { &[close(Overview), LEAVE, stop(Between)] },
        (_, Status::Stopped) => &[],
    }
}

/// The shortcut that goes around: desktop, overview, grid and back to the desktop, or the other way around.
pub fn cycle(overview: Status, between: Status, grid: Status, back: bool) -> &'static [Step] {
    match () {
        () if !back && overview == Status::Off => const { &[open(Way::Overview)] },
        () if !back && between == Status::Off => const { &[open(Way::Between)] },
        () if !back && grid == Status::On => const { &[close(Way::Overview)] },
        () if back && overview == Status::On => const { &[close(Way::Overview)] },
        () if back && between == Status::On => const { &[close(Way::Between)] },
        () if back && grid == Status::Off => const { &[open(Way::Grid)] },
        () => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The effect without anything to draw, which does what it's told
    struct Effect {
        ways: [Status; 3],
        runs: bool,
    }

    impl Effect {
        fn set(&mut self, way: Way, status: Status) {
            if self.ways[way as usize] != status {
                self.ways[way as usize] = status;
                self.perform(follow(way, status));
            }
        }
        fn perform(&mut self, steps: &[Step]) {
            for step in steps {
                match step.deed {
                    Deed::Begin => self.runs = true,
                    Deed::Leave => {
                        self.runs = false;
                        self.set(Way::Overview, Status::Off);
                    }
                    Deed::Stop => self.set(step.way, Status::Stopped),
                    Deed::Open => self.set(step.way, Status::On),
                    Deed::Close => self.set(step.way, Status::Off),
                }
            }
        }
        fn cycle(&mut self, back: bool) {
            let [overview, between, grid] = self.ways;
            self.perform(cycle(overview, between, grid, back));
        }
    }

    #[test]
    fn around_and_back() {
        let mut effect = Effect { ways: [Status::Off, Status::Stopped, Status::Off], runs: false };
        effect.cycle(false);
        assert!(effect.runs && effect.ways == [Status::On, Status::Off, Status::Stopped]);
        effect.cycle(false);
        assert!(effect.runs && effect.ways == [Status::Stopped, Status::On, Status::On]);
        effect.cycle(false);
        assert!(!effect.runs && effect.ways == [Status::Off, Status::Stopped, Status::Off]);

        effect.cycle(true);
        assert!(effect.runs && effect.ways == [Status::Stopped, Status::On, Status::On]);
        effect.cycle(true);
        assert!(effect.runs && effect.ways == [Status::On, Status::Off, Status::Stopped]);
        effect.cycle(true);
        assert!(!effect.runs && effect.ways == [Status::Off, Status::Stopped, Status::Off]);
    }

    #[test]
    fn one_at_a_time() {
        // Whichever way fingers hold, both others stand still.
        for (way, others) in [(Way::Overview, 0), (Way::Between, 1), (Way::Grid, 2)] {
            let mut effect = Effect { ways: [Status::Off; 3], runs: false };
            effect.set(way, Status::Opening);
            effect.set(way, Status::Closing);
            assert!(effect.ways.iter().enumerate().all(|(place, status)| place == others || *status != Status::Opening && *status != Status::Closing));
        }
    }
}
