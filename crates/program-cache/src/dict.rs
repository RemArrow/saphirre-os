// SPDX-FileCopyrightText: 1999-2000 Waldo Bastian <bastian@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-only AND GPL-3.0-or-later

//! KDE's lists by name inside the file: a table of places, where the place of a name comes from the few letters in which the
//! names differ the most.
use crate::out::Out;

#[derive(Default)]
pub struct Dict(Vec<(String, usize)>);

/// The letter there, counted from the beginning (1 is the first one) or from the end. KDE's doesn't look at the first one
/// from there.
fn letter(name: &[u16], at: i32) -> Option<u32> {
    let place = if at < 0 { name.len().checked_sub(at.unsigned_abs() as usize).filter(|n| *n > 0) } else { (at as usize).checked_sub(1) };
    place.and_then(|n| name.get(n)).map(|c| u32::from(c & 0xff) % 29)
}

fn mix(number: u32, letter: u32) -> u32 { (number.wrapping_mul(13).wrapping_add(letter)) & 0x3fff_ffff }

impl Dict {
    /// With the number of what has the name
    pub fn add(&mut self, name: &str, what: usize) {
        if !name.is_empty() {
            self.0.push((name.into(), what));
        }
    }

    pub fn remove(&mut self, name: &str) {
        if let Some(n) = self.0.iter().position(|(k, _)| k == name) {
            self.0.remove(n);
        }
    }

    /// `places` says where in the file the things are.
    pub fn save(&self, out: &mut Out, places: &[i32]) {
        if self.0.is_empty() {
            out.count(0);
            out.count(0);
            return;
        }
        let mut size = self.0.len() * 4 + 1;
        while [3, 5, 7, 11, 13].iter().any(|n| size.is_multiple_of(*n)) {
            size += 2;
        }
        let names: Vec<Vec<u16>> = self.0.iter().map(|(k, _)| k.encode_utf16().collect()).collect();
        let letters = choose(&names, size);
        out.count(size);
        out.count(letters.len());
        letters.iter().for_each(|n| out.number(*n));

        let mut table: Vec<Vec<usize>> = vec![Vec::new(); size];
        for (n, name) in names.iter().enumerate() {
            let number = letters.iter().filter_map(|at| letter(name, *at)).fold(0, mix);
            table[number as usize % size].push(n);
        }
        let start = out.0.len();
        table.iter().for_each(|_| out.count(0));
        // Where several have the same place in the table, a list with their names comes after it.
        let mut heads = Vec::new();
        for all in &table {
            heads.push(match all[..] {
                [] => 0,
                [one] => places[self.0[one].1],
                _ => {
                    let place = out.place();
                    for n in all {
                        out.number(places[self.0[*n].1]);
                        out.text(&self.0[*n].0);
                    }
                    out.count(0);
                    -place
                }
            });
        }
        out.numbers_at(start, &heads);
    }
}

/// Which letters tell the names apart. Each new one is the one that gives the most different numbers, together with those
/// before.
fn choose(names: &[Vec<u16>], size: usize) -> Vec<i32> {
    let longest = names.iter().map(Vec::len).max().unwrap_or_default() as i32;
    let mut known = vec![0; longest as usize * 2 + 1];
    let (mut least, mut last, mut chosen) = (0, 0, Vec::new());
    let mut numbers = vec![0; names.len()];
    // In which round a number was there the last time
    let (mut seen, mut round) = (vec![0u32; size], 0);
    loop {
        let (mut sum, mut count, mut best) = (0i64, 0i64, (0i64, 0));
        for at in -longest..=longest {
            let known = &mut known[(at + longest) as usize];
            // It was no good before, together with fewer others.
            if *known < least {
                *known = 0;
                continue;
            }
            round += 1;
            let mut different = 0;
            for (name, number) in names.iter().zip(&numbers).filter(|_| at != 0) {
                if let Some(c) = letter(name, at) {
                    let place = &mut seen[mix(*number, c) as usize % size];
                    different += i64::from(*place != round);
                    *place = round;
                }
            }
            if different > best.0 {
                best = (different, at);
            }
            *known = different;
            sum += different;
            count += 1;
        }
        if count > 0 {
            least = 3 * sum / (4 * count);
        }
        if best.0 <= last {
            return chosen;
        }
        last = best.0;
        for (name, number) in names.iter().zip(&mut numbers) {
            *number = letter(name, best.1).map_or(*number, |c| mix(*number, c));
        }
        chosen.push(best.1);
    }
}
