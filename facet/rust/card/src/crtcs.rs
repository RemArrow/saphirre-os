// SPDX-FileCopyrightText: 2020 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which screen gets its picture from which CRTC. Only the driver knows what works together, so this asks it for one
//! combination after the other.
use std::cmp::Reverse;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Connector {
    /// The kernel's number of the CRTC that it's connected to at the moment, or 0.
    pub crtc: u32,
    /// One bit for each CRTC that it can be connected to.
    pub possible: u32,
    /// We know a screen there.
    pub known: bool,
    /// The screen should get a picture.
    pub wants: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Crtc {
    /// The kernel's number.
    pub id: u32,
    /// Which bit it has in [`Connector::possible`].
    pub index: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    /// The driver takes everything at once (atomic modesetting), and then it knows what is connected now.
    pub atomic: bool,
    /// There are pictures that need less memory bandwidth, for a second attempt.
    pub can_save: bool,
    /// How many nanoseconds each of the attempts may take.
    pub patience: i64,
}

// What connectors get instead of the number of a CRTC.
pub const NONE: i32 = -1;
/// What it had before.
pub const UNCHANGED: i32 = -2;

pub const WORKS: i32 = -1;
// The numbers of KWin's OutputErrorCode. Whatever else the driver answers is a reason to try something else.
pub const INVALID_USE: i32 = 1;
pub const NO_PERMISSION: i32 = 4;
pub const TOO_FEW_CRTCS: i32 = 5;
pub const TIMEOUT: i32 = 9;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    /// [`WORKS`], or why the last combination didn't.
    pub result: i32,
    /// It was found out with pictures that need less memory bandwidth.
    pub saving: bool,
}

pub trait Driver {
    /// Nanoseconds since any time.
    fn now(&mut self) -> i64;
    /// Whether this works: a number for each connector, and whether to use pictures that need less memory bandwidth.
    fn test(&mut self, chosen: &[i32], saving: bool) -> i32;
}

/// Finds a CRTC for every screen that should get a picture. `chosen` has the number of one for each connector in the end,
/// also if nothing works. Then they are the last ones that were tried.
pub fn assign(connectors: &[Connector], crtcs: &[Crtc], rules: &Rules, chosen: &mut [i32], driver: &mut impl Driver) -> Answer {
    let mut turns: Vec<usize> = (0..connectors.len()).collect();
    if rules.atomic {
        // Screens that work already come first.
        turns.sort_by_key(|number| Reverse(connectors[*number].crtc));
    }
    chosen.fill(UNCHANGED);
    let mut attempt = |saving| {
        let deadline = driver.now().saturating_add(rules.patience);
        let free = (0..crtcs.len()).collect();
        Search { connectors, crtcs, turns: &turns, free, chosen, atomic: rules.atomic, saving, deadline, driver }.go_on(0)
    };
    let result = attempt(false);
    if matches!(result, WORKS | INVALID_USE | NO_PERMISSION) || !rules.can_save {
        return Answer { result, saving: false };
    }
    // Drivers don't say why they refuse something. It could be too much for the memory.
    Answer { result: attempt(true), saving: true }
}

struct Search<'a, D> {
    connectors: &'a [Connector],
    crtcs: &'a [Crtc],
    /// The connectors in the order in which they choose.
    turns: &'a [usize],
    /// The CRTCs that nobody has chosen.
    free: Vec<usize>,
    chosen: &'a mut [i32],
    atomic: bool,
    saving: bool,
    deadline: i64,
    driver: &'a mut D,
}

impl<D: Driver> Search<'_, D> {
    /// Tries everything for the connectors from this turn on.
    fn go_on(&mut self, turn: usize) -> i32 {
        if self.driver.now() > self.deadline {
            return TIMEOUT;
        }
        let Some(&number) = self.turns.get(turn) else { return self.driver.test(self.chosen, self.saving) };
        let connector = self.connectors[number];
        if !connector.wants {
            if connector.known {
                self.chosen[number] = NONE;
            }
            return self.go_on(turn + 1);
        }

        let crtc = |place: usize| self.crtcs[self.free[place]];
        let mut places: Vec<usize> = (0..self.free.len()).filter(|place| connector.possible & 1u32.wrapping_shl(crtc(*place).index) != 0).collect();
        // The one it has already is the most likely one, whatever the driver says about what is possible.
        if let Some(current) = (0..self.free.len()).find(|place| self.atomic && crtc(*place).id == connector.crtc) {
            places.retain(|place| *place != current);
            places.insert(0, current);
        }
        let mut result = TOO_FEW_CRTCS;
        for place in places {
            let crtc = self.free.remove(place);
            self.chosen[number] = crtc as i32;
            result = self.go_on(turn + 1);
            self.free.insert(place, crtc);
            if matches!(result, WORKS | INVALID_USE | NO_PERMISSION | TIMEOUT) {
                break;
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: Rules = Rules { atomic: true, can_save: false, patience: 1000 };
    const OTHER: i32 = 0;

    type Questions = Vec<(Vec<i32>, bool)>;

    /// Remembers every question.
    struct Pretend<F> {
        time: i64,
        asked: Questions,
        answer: F,
    }

    impl<F: FnMut(&[i32], bool) -> i32> Driver for Pretend<F> {
        fn now(&mut self) -> i64 {
            self.time += 1;
            self.time
        }
        fn test(&mut self, chosen: &[i32], saving: bool) -> i32 {
            self.asked.push((chosen.to_vec(), saving));
            (self.answer)(chosen, saving)
        }
    }

    fn screen(crtc: u32, possible: u32) -> Connector { Connector { crtc, possible, known: true, wants: true } }

    fn crtcs(count: u32) -> Vec<Crtc> { (0..count).map(|index| Crtc { id: 40 + index, index }).collect() }

    /// The answer, everything that was asked, and what is chosen in the end.
    fn run(connectors: &[Connector], count: u32, rules: Rules, answer: impl FnMut(&[i32], bool) -> i32) -> (Answer, Questions, Vec<i32>) {
        let mut driver = Pretend { time: 0, asked: vec![], answer };
        let mut chosen = vec![7; connectors.len()];
        let answer = assign(connectors, &crtcs(count), &rules, &mut chosen, &mut driver);
        (answer, driver.asked, chosen)
    }

    #[test]
    fn what_works_stays() {
        let (answer, asked, chosen) = run(&[screen(0, 7), screen(42, 7), screen(41, 7)], 3, RULES, |_, _| WORKS);
        assert_eq!(answer, Answer { result: WORKS, saving: false });
        assert_eq!(asked, [(vec![0, 2, 1], false)]);
        assert_eq!(chosen, [0, 2, 1]);
        // Without atomic modesetting nobody knows what is connected.
        let (_, asked, _) = run(&[screen(0, 7), screen(42, 7), screen(41, 7)], 3, Rules { atomic: false, ..RULES }, |_, _| WORKS);
        assert_eq!(asked, [(vec![0, 1, 2], false)]);
    }

    #[test]
    fn every_combination() {
        let (answer, asked, chosen) = run(&[screen(41, 7), screen(0, 3)], 3, RULES, |_, _| OTHER);
        assert_eq!(answer, Answer { result: OTHER, saving: false });
        let asked: Vec<_> = asked.into_iter().map(|(chosen, _)| chosen).collect();
        assert_eq!(asked, [[1, 0], [0, 1], [2, 0], [2, 1]]);
        assert_eq!(chosen, [2, 1]);
        // The current one counts even if the driver says that it's impossible.
        assert_eq!(run(&[screen(41, 1)], 2, RULES, |_, _| OTHER).1.len(), 2);
    }

    #[test]
    fn screens_without_a_picture() {
        let off = Connector { wants: false, ..screen(40, 7) };
        let unknown = Connector { known: false, ..off };
        let (_, asked, _) = run(&[off, unknown, screen(0, 7)], 1, RULES, |_, _| WORKS);
        assert_eq!(asked, [(vec![NONE, UNCHANGED, 0], false)]);
        assert_eq!(run(&[], 0, RULES, |_, _| OTHER).1.len(), 1);
    }

    #[test]
    fn not_enough() {
        let (answer, asked, chosen) = run(&[screen(0, 3), screen(0, 3), screen(0, 3)], 2, RULES, |_, _| WORKS);
        assert_eq!((answer.result, asked.len(), chosen), (TOO_FEW_CRTCS, 0, vec![1, 0, UNCHANGED]));
        // The second one can only have what the first one takes at first.
        let (answer, _, chosen) = run(&[screen(0, 3), screen(0, 1)], 2, RULES, |_, _| WORKS);
        assert_eq!((answer.result, chosen), (WORKS, vec![1, 0]));
        assert_eq!(run(&[screen(0, 0)], 2, RULES, |_, _| WORKS).0.result, TOO_FEW_CRTCS);
    }

    #[test]
    fn giving_up() {
        for result in [INVALID_USE, NO_PERMISSION] {
            let (answer, asked, _) = run(&[screen(0, 7), screen(0, 7)], 3, Rules { can_save: true, ..RULES }, |_, _| result);
            assert_eq!((answer, asked.len()), (Answer { result, saving: false }, 1));
        }
    }

    #[test]
    fn saving_bandwidth() {
        let rules = Rules { can_save: true, ..RULES };
        let (answer, asked, _) = run(&[screen(0, 3)], 2, rules, |chosen, saving| if saving && chosen == [1] { WORKS } else { OTHER });
        assert_eq!(answer, Answer { result: WORKS, saving: true });
        assert_eq!(asked, [(vec![0], false), (vec![1], false), (vec![0], true), (vec![1], true)]);
    }

    #[test]
    fn patience() {
        // The clock is asked for the deadline, for the first connector, for the end, and for the end again.
        let (answer, asked, chosen) = run(&[screen(0, 3)], 2, Rules { patience: 2, ..RULES }, |_, _| OTHER);
        assert_eq!((answer.result, asked.len(), chosen), (TIMEOUT, 1, vec![1]));
        // The second attempt gets its own time.
        let (answer, asked, _) = run(&[screen(0, 3)], 2, Rules { patience: 2, can_save: true, ..RULES }, |_, _| OTHER);
        assert_eq!((answer, asked.len()), (Answer { result: TIMEOUT, saving: true }, 2));
        assert_eq!(run(&[screen(0, 3)], 2, Rules { patience: -5, ..RULES }, |_, _| WORKS).0.result, TIMEOUT);
    }
}
