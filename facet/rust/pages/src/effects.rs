// SPDX-FileCopyrightText: 2013 Antonis Tsiapaliokas <kok3rs@gmail.com>
// SPDX-FileCopyrightText: 2018 Vlad Zahorodnii <vlad.zahorodnii@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The effects of windows and desktops on their pages: which are on, and what is written about that. The settings have an
//! entry for an effect only if it differs from what it would be without one.

pub type Text = Vec<u16>;

/// What a page shows for an effect, with the numbers of `Qt::CheckState`. Others only come from a page that is broken, and
/// then they count as on when they are saved.
pub const OFF: i32 = 0;
/// The effect finds out by itself whether it should be on.
pub const ITSELF: i32 = 1;
pub const ON: i32 = 2;

fn status(on: bool) -> i32 { if on { ON } else { OFF } }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Effect {
    pub name: Text,
    /// Only one of a group can be on. Empty if it's in none.
    pub group: Text,
    pub by_default: bool,
    /// It finds out by itself if nobody says anything.
    pub by_itself: bool,
    status: i32,
    saved: i32,
}

/// What to do with the entry of an effect
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// Nobody has changed anything.
    Stays,
    /// The effect is what it would be without.
    Goes,
    Is(bool),
}

/// In the order of the page
#[derive(Clone, Debug, Default)]
pub struct Effects(Vec<Effect>);

impl Effects {
    /// `entry` is what the settings say, if they do.
    pub fn add(&mut self, name: &[u16], group: &[u16], by_default: bool, by_itself: bool, entry: Option<bool>) {
        let mut effect = Effect { name: name.to_vec(), group: group.to_vec(), by_default, by_itself, status: OFF, saved: OFF };
        effect.status = effect.usual(entry);
        effect.saved = effect.status;
        self.0.push(effect);
    }

    /// Takes over what somebody has changed on the page before it was read again.
    pub fn keep(&mut self, before: &Effects) {
        for old in before.0.iter().filter(|old| old.changed()) {
            if let Some(effect) = self.0.iter_mut().find(|effect| effect.name == old.name) {
                effect.status = old.status;
            }
        }
    }

    pub fn status(&self, row: usize) -> i32 { self.0.get(row).map_or(OFF, |effect| effect.status) }
    pub fn needs_save(&self) -> bool { self.0.iter().any(Effect::changed) }

    pub fn set(&mut self, row: usize, status: i32) {
        if let Some(effect) = self.0.get_mut(row) {
            effect.status = status;
        }
    }

    /// When an effect is on, the others of its group can't be. Turns off the next one, from the given row on.
    pub fn rival(&mut self, row: usize, from: usize) -> Option<usize> {
        let effect = self.0.get(row).filter(|effect| effect.status == ON && !effect.group.is_empty())?;
        let next = (from..self.0.len()).find(|other| *other != row && self.0[*other].group == effect.group)?;
        self.0[next].status = OFF;
        Some(next)
    }

    /// What to write. After this nothing is new any more. `system` is what the files of the system say, for all users.
    pub fn save(&mut self, row: usize, system: Option<bool>) -> Entry {
        let Some(effect) = self.0.get_mut(row).filter(|effect| effect.changed()) else { return Entry::Stays };
        effect.saved = effect.status;
        let on = effect.status != OFF;
        let same = match system {
            Some(system) => on == system,
            None if effect.by_itself => effect.status == ITSELF,
            None => on == effect.by_default,
        };
        if same { Entry::Goes } else { Entry::Is(on) }
    }

    /// What an effect has to become to be as it would be without an entry, if anything
    pub fn fallback(&self, row: usize, system: Option<bool>) -> Option<i32> {
        let effect = self.0.get(row)?;
        let usual = effect.usual(system);
        // What isn't off is on, unless the effect finds out by itself.
        let is_same = effect.status == usual || (usual == ON && effect.status != OFF);
        (!is_same).then_some(usual)
    }

    pub fn is_default(&self, row: usize, system: Option<bool>) -> bool { self.fallback(row, system).is_none() }
}

impl Effect {
    fn changed(&self) -> bool { self.status != self.saved }

    /// What it is if this is all that the settings say
    fn usual(&self, entry: Option<bool>) -> i32 {
        match entry {
            Some(on) => status(on),
            None if self.by_itself => ITSELF,
            None => status(self.by_default),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effects(all: &[(&str, &str, bool, bool, Option<bool>)]) -> Effects {
        let mut effects = Effects::default();
        for (name, group, by_default, by_itself, entry) in all {
            let text = |text: &str| text.encode_utf16().collect::<Text>();
            effects.add(&text(name), &text(group), *by_default, *by_itself, *entry);
        }
        effects
    }
    fn statuses(effects: &Effects) -> Vec<i32> { (0..effects.0.len()).map(|row| effects.status(row)).collect() }

    #[test]
    fn only_one_of_a_group_is_on() {
        let mut effects = effects(&[("slide", "desktops", true, false, None), ("blur", "", true, false, None), ("cube", "desktops", false, false, None), ("fade", "desktops", false, false, Some(true)), ("zoom", "", false, false, None)]);
        assert_eq!(statuses(&effects), [ON, ON, OFF, ON, OFF]);
        effects.set(2, ON);
        assert_eq!(effects.rival(2, 0), Some(0));
        assert_eq!(effects.rival(2, 1), Some(3));
        assert_eq!(effects.rival(2, 4), None);
        assert_eq!(statuses(&effects), [OFF, ON, ON, OFF, OFF]);
        // Those without a group have nothing to do with each other, and turning one off concerns nobody else.
        effects.set(4, ON);
        assert_eq!(effects.rival(4, 0), None);
        effects.set(2, OFF);
        assert_eq!(effects.rival(2, 0), None);
    }

    #[test]
    fn an_entry_is_only_written_if_it_says_something() {
        let mut effects = effects(&[("a", "", true, false, None), ("b", "", false, false, None), ("c", "", false, true, None)]);
        assert!(!effects.needs_save() && effects.save(0, None) == Entry::Stays);
        effects.set(0, OFF);
        effects.set(1, ON);
        effects.set(2, ON);
        assert!(effects.needs_save());
        assert_eq!([effects.save(0, None), effects.save(1, Some(true)), effects.save(2, None)], [Entry::Is(false), Entry::Goes, Entry::Is(true)]);
        assert!(!effects.needs_save());
        effects.set(0, ON);
        effects.set(2, ITSELF);
        assert_eq!([effects.save(0, None), effects.save(2, None)], [Entry::Goes, Entry::Goes]);
    }

    #[test]
    fn back_to_the_defaults() {
        let mut effects = effects(&[("a", "", true, false, Some(false)), ("b", "", false, true, Some(true)), ("c", "", true, false, None)]);
        assert_eq!([0, 1, 2].map(|row| effects.is_default(row, None)), [false, false, true]);
        assert_eq!([0, 1, 2].map(|row| effects.fallback(row, None)), [Some(ON), Some(ITSELF), None]);
        assert_eq!((effects.fallback(2, Some(false)), effects.is_default(2, Some(false))), (Some(OFF), false));
        effects.set(1, ITSELF);
        assert_eq!((effects.is_default(1, None), effects.fallback(1, None)), (true, None));
    }

    /// Whoever goes back to the defaults has them, and nothing more to do after that.
    #[test]
    fn the_defaults_are_the_defaults() {
        for (by_default, by_itself, system) in [false, true].into_iter().flat_map(|a| [false, true].into_iter().flat_map(move |b| [None, Some(false), Some(true)].map(|c| (a, b, c)))) {
            for now in [OFF, ITSELF, ON, 48] {
                let mut effects = effects(&[("a", "", by_default, by_itself, system.or(Some(now == OFF)))]);
                effects.set(0, now);
                let back = effects.fallback(0, system);
                assert_eq!(effects.is_default(0, system), back.is_none());
                back.into_iter().for_each(|status| effects.set(0, status));
                assert!(effects.is_default(0, system) && effects.save(0, system) != Entry::Is(true) && effects.save(0, system) != Entry::Is(false), "{by_default} {by_itself} {system:?} {now}");
            }
        }
    }

    #[test]
    fn reading_again_keeps_what_is_new() {
        let mut old = effects(&[("a", "", true, false, None), ("b", "", false, false, None), ("gone", "", false, false, None)]);
        old.set(0, OFF);
        old.set(2, ON);
        let mut new = effects(&[("b", "", false, false, Some(true)), ("a", "", true, false, None)]);
        new.keep(&old);
        assert_eq!(statuses(&new), [ON, OFF]);
        assert!(new.needs_save());
    }

    #[test]
    fn rows_that_do_not_exist() {
        let mut effects = Effects::default();
        effects.set(3, ON);
        assert_eq!((effects.status(3), effects.rival(3, usize::MAX), effects.save(3, None), effects.fallback(3, None), effects.is_default(3, None)), (OFF, None, Entry::Stays, None, true));
    }
}
