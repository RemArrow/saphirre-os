// SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When the kernel gets the next commit: as late as possible, but early enough for the picture that it is meant for.

const MILLISECOND: i64 = 1_000_000;
/// The kernel itself waits 10 seconds for a page flip. Before that, a modeset would have to wait too, and everything with it.
const PATIENCE: i64 = 12_000 * MILLISECOND;

/// What helps after a commit that never got to the screen.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loss {
    /// It isn't lost.
    None,
    Modeset,
    /// Modesets didn't help. Maybe something else is connected now.
    LookAgain,
    /// Nothing does. Each picture has its turn, and waits as long as this one did.
    GoOn,
}

/// All times are nanoseconds of the monotonic clock.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    pub last_flip: i64,
    /// When the next commit should be on the screen.
    pub target: i64,
    /// Between two pictures at the highest rate.
    pub interval: i64,
    /// How long before the target the kernel gets the commit: a fixed part, and one that grows as soon as a commit was late.
    pub margin: i64,
    pub fixed_margin: i64,
    pub extra_margin: i64,
    /// What the last commit was like.
    pub vrr: bool,
    pub tearing: bool,
    /// When the commit was sent that isn't on the screen yet, or 0.
    pub underway: i64,
    /// How many in a row never got there.
    pub lost: u32,
}

impl Pace {
    /// `refresh` is how often in 1000 seconds. The kernel refuses commits while the screen shows nothing new.
    pub fn set_mode(&mut self, refresh: u32, vblank: i64, minimum: i64) {
        self.interval = 1_000_000_000_000_i64.checked_div(refresh.into()).unwrap_or(1_000_000_000 / 60);
        self.fixed_margin = vblank + minimum;
        self.margin = self.fixed_margin + self.extra_margin;
    }

    fn next_vblank(&self, now: i64) -> i64 {
        // The time of the last one may be in the future.
        let since = if now >= self.last_flip { (now - self.last_flip).checked_div(self.interval).unwrap_or(0) } else { 0 };
        self.last_flip.wrapping_add(self.interval.wrapping_mul(since.wrapping_add(1)))
    }

    /// There is a new commit. The answer is when its buffers have to be ready.
    pub fn added(&mut self, now: i64) -> i64 {
        let at_once = self.tearing || self.vrr && now >= self.last_flip + self.interval;
        self.target = self.target.max(if at_once { now } else { self.next_vblank(now) });
        self.target - self.margin
    }

    pub fn flipped(&mut self, at: i64, waiting: bool, now: i64) {
        self.last_flip = at;
        // After a modeset, nothing was underway. That it worked doesn't mean that page flips do.
        if std::mem::take(&mut self.underway) != 0 {
            self.lost = 0;
        }
        if waiting {
            self.target = self.next_vblank(now);
        }
    }

    /// Nothing was ready in time.
    pub fn postpone(&mut self) { self.target += if self.vrr || self.tearing { MILLISECOND / 20 } else { self.interval } }

    /// The kernel has taken a commit. It may still take some time until that is really done, but nobody says when.
    pub fn sent(&mut self, now: i64, vrr: Option<bool>, tearing: bool) {
        self.vrr = vrr.unwrap_or(self.vrr);
        self.tearing = tearing;
        self.underway = now;
        let early = self.target - self.fixed_margin - now;
        // Too late once is too often, so all of that gets added at once. Being too early only costs a bit of latency, so the
        // way back is slow.
        self.extra_margin -= if early < 0 { early } else { early / 10 };
        let most = (3 * MILLISECOND).min(self.interval / 2);
        self.extra_margin = self.extra_margin.min(most).max(0);
        self.margin = self.fixed_margin + self.extra_margin;
    }

    /// Nobody will say anymore that the last commit is on the screen.
    pub fn is_lost(&self, now: i64) -> bool { self.underway != 0 && now - self.underway >= PATIENCE }

    /// Stops waiting for the last commit if it's lost, however many were lost before: as long as one is underway, there can't be
    /// a modeset for any screen. One can help, but it may also stop everything for a while. With a driver that never says
    /// anything, that isn't tried forever.
    pub fn give_up(&mut self, now: i64) -> Loss {
        if !self.is_lost(now) {
            return Loss::None;
        }
        self.underway = 0;
        self.lost = self.lost.saturating_add(1);
        match self.lost {
            ..=3 => Loss::Modeset,
            4 => Loss::LookAgain,
            _ => Loss::GoOn,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pace() -> Pace {
        let mut pace = Pace { last_flip: 0, target: 0, interval: 0, margin: 0, fixed_margin: 0, extra_margin: MILLISECOND, vrr: false, tearing: false, underway: 0, lost: 0 };
        pace.set_mode(100_000, 500_000, MILLISECOND);
        pace
    }

    #[test]
    fn modes() {
        let mut pace = pace();
        assert_eq!((pace.interval, pace.fixed_margin, pace.margin), (10 * MILLISECOND, 1_500_000, 2_500_000));
        pace.set_mode(0, 0, 0);
        assert_eq!(pace.interval, 16_666_666);
    }

    #[test]
    fn the_next_picture() {
        let mut pace = pace();
        assert_eq!(pace.added(12 * MILLISECOND), 20 * MILLISECOND - 2_500_000);
        pace.flipped(20 * MILLISECOND, false, 19 * MILLISECOND);
        assert_eq!(pace.target, 20 * MILLISECOND);
        pace.flipped(20 * MILLISECOND, true, 19 * MILLISECOND);
        assert_eq!(pace.target, 30 * MILLISECOND);
        pace.postpone();
        assert_eq!(pace.target, 40 * MILLISECOND);
    }

    #[test]
    fn vrr_waits_for_nothing() {
        let mut pace = Pace { vrr: true, ..pace() };
        pace.added(5 * MILLISECOND);
        assert_eq!(pace.target, 10 * MILLISECOND);
        pace.added(33 * MILLISECOND);
        assert_eq!(pace.target, 33 * MILLISECOND);
        pace.postpone();
        assert_eq!(pace.target, 33 * MILLISECOND + 50_000);
    }

    #[test]
    fn commits_that_never_arrive() {
        let mut pace = pace();
        assert_eq!(pace.give_up(PATIENCE), Loss::None);
        for expected in [Loss::Modeset, Loss::Modeset, Loss::Modeset, Loss::LookAgain, Loss::GoOn, Loss::GoOn] {
            pace.sent(5, None, false);
            assert_eq!(pace.give_up(PATIENCE + 4), Loss::None);
            assert!(pace.is_lost(PATIENCE + 5));
            assert_eq!(pace.give_up(PATIENCE + 5), expected);
            // Whatever comes next, nobody waits for this one.
            assert_eq!((pace.underway, pace.is_lost(PATIENCE * 9)), (0, false));
            // A modeset works.
            pace.flipped(PATIENCE + 6, false, PATIENCE + 6);
        }
        // One came after all.
        pace.sent(5, None, false);
        pace.flipped(PATIENCE * 9, false, PATIENCE * 9);
        pace.sent(5, None, false);
        assert_eq!(pace.give_up(PATIENCE + 5), Loss::Modeset);
        pace.lost = u32::MAX;
        pace.sent(5, None, false);
        assert_eq!(pace.give_up(PATIENCE + 5), Loss::GoOn);
    }

    #[test]
    fn late_once_and_then_slowly_back() {
        let mut pace = Pace { target: 20 * MILLISECOND, ..pace() };
        pace.sent(19 * MILLISECOND, Some(true), false);
        assert_eq!((pace.extra_margin, pace.vrr), (1_500_000, true));
        pace.sent(17 * MILLISECOND, None, true);
        assert_eq!((pace.extra_margin, pace.vrr, pace.tearing), (1_350_000, true, true));
        pace.sent(90 * MILLISECOND, None, false);
        assert_eq!(pace.extra_margin, 3 * MILLISECOND);
        pace.sent(-90 * MILLISECOND, None, false);
        assert_eq!((pace.extra_margin, pace.margin), (0, 1_500_000));
    }
}
