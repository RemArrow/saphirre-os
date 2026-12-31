// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Numbers for notifications. If this program starts again within a session, nobody gets a number that somebody else may
//! still have: a file says up to where they can be in use.
use saphirre_kde::config;
use std::env;
use std::fs;
use std::path::PathBuf;

/// Programs only get smaller ones. The panel gets those from here on. It tells every program what happens to them, also
/// those that don't look who says that, and so nobody takes one for their own.
const HALF: u32 = 1 << 30;
/// So many are taken at once, so that not every notification writes the file.
const BLOCK: u32 = 64;

pub struct Ids {
    next: u32,
    /// Counts for the panel in the same way, but without `HALF`
    shown: u32,
    /// What the file says
    taken: [u32; 2],
    file: Option<PathBuf>,
}

fn after(n: u32) -> u32 { if n + 1 >= HALF { 1 } else { n + 1 } }

impl Ids {
    pub fn load() -> Self { Self::from(env::var_os("XDG_RUNTIME_DIR").map(|f| PathBuf::from(f).join("saphirre-notices"))) }

    fn from(file: Option<PathBuf>) -> Self {
        let text = file.as_ref().and_then(|f| fs::read_to_string(f).ok()).unwrap_or_default();
        let mut numbers = text.split_whitespace().map(|n| n.parse().ok().filter(|n| (1..HALF).contains(n)).unwrap_or(1));
        let taken = [numbers.next().unwrap_or(1), numbers.next().unwrap_or(1)];
        Self { next: taken[0], shown: taken[1], taken, file }
    }

    /// For a program, if nobody has it
    pub fn next(&mut self, is_used: impl Fn(u32) -> bool) -> u32 {
        while is_used(self.next) {
            self.next = after(self.next);
        }
        let id = self.next;
        self.next = after(id);
        self.save();
        id
    }

    /// For the panel
    pub fn shown(&mut self) -> u32 {
        let id = self.shown;
        self.shown = after(id);
        self.save();
        HALF | id
    }

    fn save(&mut self) {
        let is_inside = |next: u32, taken: u32| (1..=BLOCK).contains(&taken.wrapping_sub(next));
        if is_inside(self.next, self.taken[0]) && is_inside(self.shown, self.taken[1]) {
            return;
        }
        self.taken = [self.next, self.shown].map(|n| if n + BLOCK >= HALF { HALF - 1 } else { n + BLOCK });
        // Without the file, it only is as it is with KDE's.
        if let Some(file) = &self.file && let Err(e) = config::replace(file, format!("{} {}\n", self.taken[0], self.taken[1]).as_bytes()) {
            eprintln!("{}: {e:#}", file.display());
            self.file = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_gets_the_same() {
        let file = env::temp_dir().join(format!("numbers-{}", std::process::id()));
        let mut ids = Ids::from(Some(file.clone()));
        assert_eq!([ids.next(|_| false), ids.next(|n| n < 5), ids.next(|_| false), ids.shown(), ids.shown()], [1, 5, 6, HALF + 1, HALF + 2]);
        let mut used: Vec<_> = (0..200).map(|_| ids.next(|_| false)).collect();
        for _ in 0..3 {
            let mut again = Ids::from(Some(file.clone()));
            let new: Vec<_> = (0..100).map(|_| again.next(|_| false)).collect();
            assert!(new.iter().all(|n| !used.contains(n)), "{new:?}");
            assert!(again.shown() > HALF + 2);
            used.extend(new);
        }
        for text in ["", "0 0", "x", "99999999999 5", "1073741824 1073741824", "\u{ff}\0"] {
            fs::write(&file, text).unwrap();
            assert_eq!(Ids::from(Some(file.clone())).next(|_| false), 1, "{text}");
        }
        fs::write(&file, "1073741822 1073741823").unwrap();
        let mut end = Ids::from(Some(file.clone()));
        assert_eq!([end.next(|_| false), end.next(|_| false), end.next(|_| false), end.shown(), end.shown()], [HALF - 2, HALF - 1, 1, 2 * HALF - 1, HALF + 1]);
        fs::remove_file(file).unwrap();
    }
}
