// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A table in the order of Qt's `QHash`. The order of everything in the file comes from such tables. Any order is right, and
//! with KDE's it is another one each time. Ours is always the same, and in tests KDE's is made the same as well.

/// Qt has at least so many places, and never more than half of them are taken.
const LEAST: usize = 128;

#[derive(Clone)]
pub struct Table<V> {
    places: Vec<Option<(String, V)>>,
    count: usize,
}

impl<V> Default for Table<V> {
    fn default() -> Self { Self { places: Vec::new(), count: 0 } }
}

/// Any function would do. This one is short, so that a test can have it, too.
fn number(key: &str) -> usize { key.encode_utf16().fold(0xcbf2_9ce4_8422_2325_u64, |n, c| (n ^ u64::from(c)).wrapping_mul(0x100_0000_01b3)) as usize >> 7 }

impl<V> Table<V> {
    /// Room for so many from the start, which is another order than with room that grows
    pub fn with_room(count: usize) -> Self {
        let mut places = Vec::new();
        places.resize_with((count * 2).next_power_of_two().max(LEAST), || None);
        Self { places, count: 0 }
    }

    fn next(&self, place: usize) -> usize { (place + 1) % self.places.len() }

    /// Where it is, or where it would be
    fn place(&self, key: &str) -> usize {
        let mut place = number(key) & (self.places.len() - 1);
        while self.places[place].as_ref().is_some_and(|(k, _)| k != key) {
            place = self.next(place);
        }
        place
    }

    pub fn get(&self, key: &str) -> Option<&V> { if self.count == 0 { None } else { self.places[self.place(key)].as_ref().map(|(_, v)| v) } }

    pub fn has(&self, key: &str) -> bool { self.get(key).is_some() }

    /// Finds it, or makes a new one.
    pub fn entry(&mut self, key: &str) -> &mut V
    where
        V: Default,
    {
        if !self.has(key) {
            self.insert(key, V::default());
        }
        let place = self.place(key);
        &mut self.places[place].get_or_insert_with(|| (key.into(), V::default())).1
    }

    pub fn insert(&mut self, key: &str, value: V) {
        if self.places.is_empty() {
            self.places.resize_with(LEAST, || None);
        }
        let mut place = self.place(key);
        if self.places[place].is_none() {
            if self.count >= self.places.len() / 2 {
                self.grow();
                place = self.place(key);
            }
            self.count += 1;
        }
        self.places[place] = Some((key.into(), value));
    }

    fn grow(&mut self) {
        let mut new = Vec::new();
        new.resize_with(self.places.len() * 2, || None);
        for (key, value) in std::mem::replace(&mut self.places, new).into_iter().flatten() {
            let place = self.place(&key);
            self.places[place] = Some((key, value));
        }
    }

    pub fn remove(&mut self, key: &str) {
        if self.has(key) {
            self.clear(self.place(key));
        }
    }

    /// What comes after it moves up, so that everything can still be found.
    fn clear(&mut self, mut hole: usize) {
        self.places[hole] = None;
        self.count -= 1;
        let mut next = hole;
        loop {
            next = self.next(next);
            let Some((key, _)) = &self.places[next] else { return };
            let mut place = number(key) & (self.places.len() - 1);
            while place != next && place != hole {
                place = self.next(place);
            }
            if place == hole {
                self.places.swap(next, hole);
                hole = next;
            }
        }
    }

    /// Goes through all like Qt's iterator that can change the table. What moves up to a place before it isn't looked at.
    pub fn retain(&mut self, mut stays: impl FnMut(&V) -> bool) {
        let mut place = 0;
        while place < self.places.len() {
            match &self.places[place] {
                Some((_, value)) if !stays(value) => {
                    self.clear(place);
                    if place + 1 == self.places.len() || self.places[place].is_none() {
                        place += 1;
                    }
                }
                _ => place += 1,
            }
        }
    }

    pub fn len(&self) -> usize { self.count }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &V)> { self.places.iter().flatten().map(|(k, v)| (&**k, v)) }

    pub fn values(&self) -> impl Iterator<Item = &V> { self.iter().map(|(_, v)| v) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_whole() {
        let mut table = Table::default();
        let name = |n: usize| format!("name {n}");
        (0..1000).for_each(|n| table.insert(&name(n), n));
        (0..1000).filter(|n| n % 3 == 0).for_each(|n| table.remove(&name(n)));
        table.insert(&name(1), 7);
        assert_eq!((table.len(), table.places.len(), table.iter().count()), (666, 2048, 666));
        assert!((0..1000).all(|n| table.get(&name(n)).copied() == if n == 1 { Some(7) } else { Some(n).filter(|n| n % 3 != 0) }));
        table.retain(|n| n % 2 == 0);
        assert!(table.values().all(|n| n % 2 == 0) && table.len() == 333 && !table.has(&name(1)));
        *table.entry("new") += 5;
        assert_eq!([0, 64, 65, 997].map(|n| Table::<u8>::with_room(n).places.len()), [128, 128, 256, 2048]);
        assert_eq!((table.get("new"), Table::<u8>::default().get("new")), (Some(&5), None));
    }
}
