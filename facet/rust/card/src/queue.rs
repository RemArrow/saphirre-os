// SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Commits that wait for the kernel: which of them become one, and which may overtake others.

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Waiting {
    /// Its buffers can be read.
    pub readable: bool,
    /// They can be, and it isn't meant for a later picture.
    pub ready: bool,
    /// Which planes it changes, one bit for each.
    pub planes: u64,
}

/// Whether each commit becomes one with those before it.
pub fn joined(waiting: &[Waiting]) -> Vec<bool> {
    let mut joined = vec![false; waiting.len()];
    let Some((first, others)) = waiting.split_first() else { return joined };
    // What is ready goes out together, whatever it changes.
    let together = if first.readable { 1 + others.iter().take_while(|commit| commit.ready).count() } else { 1 };
    joined[1..together].fill(true);
    // Behind that, later pictures replace earlier ones on the same planes.
    for (place, pair) in waiting.windows(2).enumerate().skip(together - 1) {
        joined[place + 1] = pair[1].ready && pair[1].planes == pair[0].planes;
    }
    joined
}

/// Moves commits that are ready before others that aren't, if the driver agrees. Returns the new order, and how many at its
/// beginning become one.
///
/// `test` gets the numbers of commits, asks the driver about all of them as one, and says whether that works. The second
/// argument says that these are those of the last question and one more.
pub fn reorder(waiting: &[Waiting], mut test: impl FnMut(&[usize], bool) -> bool) -> (Vec<usize>, usize) {
    let mut rest: Vec<usize> = (0..waiting.len()).collect();
    let mut front = Vec::new();
    if waiting.first().is_some_and(|commit| commit.ready) {
        front.push(rest.remove(0));
    }
    let mut place = 1;
    while place < rest.len() {
        let number = rest[place];
        let commit = &waiting[number];
        // What changes the same planes has to stay in the same order.
        let overtakes = rest[..place].iter().all(|other| waiting[*other].planes & commit.planes == 0);
        if !commit.ready || !overtakes {
            place += 1;
            continue;
        }
        let mut trial = front.clone();
        trial.push(number);
        let mut works = test(&trial, false);
        // And everything has to work that comes after it.
        for other in rest.iter().filter(|other| **other != number) {
            if !works {
                break;
            }
            trial.push(*other);
            works = test(&trial, true);
        }
        if works {
            front.push(number);
            rest.remove(place);
        } else {
            place += 1;
        }
    }
    let count = front.len();
    front.extend(rest);
    (front, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn waits(ready: bool, planes: u64) -> Waiting { Waiting { readable: ready, ready, planes } }

    #[test]
    fn what_is_ready_goes_together() {
        assert_eq!(joined(&[]), []);
        assert_eq!(joined(&[waits(true, 1), waits(true, 2), waits(false, 1), waits(true, 1)]), [false, true, false, true]);
        assert_eq!(joined(&[waits(false, 1), waits(true, 2), waits(true, 2)]), [false, false, true]);
        // The first one only needs readable buffers.
        let early = Waiting { readable: true, ready: false, planes: 1 };
        assert_eq!(joined(&[early, waits(true, 2), waits(false, 3), waits(true, 3)]), [false, true, false, true]);
    }

    #[test]
    fn the_pointer_overtakes() {
        let mut asked = Vec::new();
        let order = reorder(&[waits(false, 1), waits(true, 2)], |numbers, more| {
            asked.push((numbers.to_vec(), more));
            true
        });
        assert_eq!(order, (vec![1, 0], 1));
        assert_eq!(asked, [(vec![1], false), (vec![1, 0], true)]);
    }

    #[test]
    fn the_same_planes_stay_in_order() {
        assert_eq!(reorder(&[waits(false, 1), waits(true, 3)], |_, _| true), (vec![0, 1], 0));
        assert_eq!(reorder(&[waits(false, 1), waits(false, 2), waits(true, 2)], |_, _| true), (vec![0, 1, 2], 0));
    }

    #[test]
    fn refused_orders() {
        let waiting = [waits(true, 4), waits(false, 1), waits(true, 2), waits(true, 8)];
        assert_eq!(reorder(&waiting, |_, _| true), (vec![0, 2, 3, 1], 3));
        assert_eq!(reorder(&waiting, |numbers, _| !numbers.contains(&2) || numbers.contains(&3)), (vec![0, 3, 1, 2], 2));
        assert_eq!(reorder(&waiting, |_, more| !more), (vec![0, 1, 2, 3], 1));
    }
}
