// SPDX-FileCopyrightText: 2012 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the script of an effect says about its animations. It can animate several things at once, and say once for all of
//! them what they have in common.

/// Bits for what is in an object of the script
pub const ATTRIBUTE: u32 = 1;
pub const CURVE: u32 = 2;
pub const DELAY: u32 = 4;
pub const DURATION: u32 = 8;
pub const FULL_SCREEN: u32 = 16;
pub const KEEP_ALIVE: u32 = 32;
pub const SHADER: u32 = 64;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wish {
    pub said: u32,
    pub attribute: i32,
    pub curve: i32,
    pub delay: i32,
    pub duration: u32,
    pub shader: u32,
    pub full_screen: bool,
    pub keep_alive: bool,
}

/// What is missing for an animation that can end.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lack {
    Nothing,
    Attribute,
    Duration,
}

impl Wish {
    /// Takes over what only the object for all animations says, if there is one. Afterwards `said` tells whether there is a
    /// shader from either.
    pub fn complete(&mut self, all: Option<&Wish>) -> Lack {
        let said = self.said | all.map_or(0, |all| all.said);
        if said & ATTRIBUTE == 0 {
            return Lack::Attribute;
        } else if said & DURATION == 0 {
            return Lack::Duration;
        }
        let Some(all) = all else { return Lack::Nothing };
        // KWin forgets the attribute. An animation without one of its own runs, but nobody sees anything of it.
        macro_rules! take { ($($bit:ident $field:ident),*) => { $(if self.said & $bit == 0 { self.$field = all.$field; })* } }
        take!(CURVE curve, DELAY delay, DURATION duration, FULL_SCREEN full_screen, KEEP_ALIVE keep_alive, SHADER shader);
        self.said |= all.said & SHADER;
        Lack::Nothing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTHING: Wish = Wish { said: 0, attribute: -1, curve: 0, delay: 0, duration: 0, shader: 0, full_screen: false, keep_alive: true };

    #[test]
    fn something_is_needed() {
        let complete = |said, all: Option<u32>| Wish { said, ..NOTHING }.complete(all.map(|said| Wish { said, ..NOTHING }).as_ref());
        assert_eq!(complete(0, None), Lack::Attribute);
        assert_eq!(complete(ATTRIBUTE, None), Lack::Duration);
        assert_eq!(complete(ATTRIBUTE | DURATION, None), Lack::Nothing);
        assert_eq!(complete(ATTRIBUTE, Some(DURATION)), Lack::Nothing);
        assert_eq!(complete(CURVE, Some(DURATION)), Lack::Attribute);
        assert_eq!(complete(CURVE, Some(ATTRIBUTE)), Lack::Duration);
    }

    #[test]
    fn what_all_have_in_common() {
        let all = Wish { said: 127, attribute: 3, curve: 7, delay: 20, duration: 300, shader: 2, full_screen: true, keep_alive: false };
        let mut one = Wish { said: DELAY | KEEP_ALIVE, delay: 5, ..NOTHING };
        assert_eq!(one.complete(Some(&all)), Lack::Nothing);
        assert_eq!(one, Wish { said: DELAY | KEEP_ALIVE | SHADER, attribute: -1, delay: 5, keep_alive: true, ..all });
        let mut own = Wish { attribute: 1, duration: 1, ..all };
        own.complete(Some(&all));
        assert_eq!((own.attribute, own.duration), (1, 1));
    }
}
