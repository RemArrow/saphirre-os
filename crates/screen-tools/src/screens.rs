// SPDX-FileCopyrightText: 2012 Alejandro Fiestas Olivares <afiestas@kde.org>
// SPDX-FileCopyrightText: 2014 Daniel Vrátil <dvratil@redhat.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What is known about the screens. After libkscreen's `Config`, `Output` and `Mode`.
use std::collections::BTreeMap;

/// What an output can do: the bits of `Output::can`
pub mod can {
    pub const OVERSCAN: u32 = 1;
    pub const VRR: u32 = 1 << 1;
    pub const RANGE: u32 = 1 << 2;
    pub const HDR: u32 = 1 << 3;
    pub const WIDE_COLORS: u32 = 1 << 4;
    pub const ROTATE_ITSELF: u32 = 1 << 5;
    pub const PROFILE: u32 = 1 << 6;
    pub const BRIGHTNESS: u32 = 1 << 7;
    pub const BUILT_IN_PROFILE: u32 = 1 << 8;
    pub const DDC: u32 = 1 << 9;
    pub const BITS: u32 = 1 << 10;
    pub const EDR: u32 = 1 << 11;
    pub const SHARPNESS: u32 = 1 << 12;
    pub const AUTO_BRIGHTNESS: u32 = 1 << 14;
    pub const HDR_PROFILE: u32 = 1 << 15;
    pub const SAVE_BACKLIGHT: u32 = 1 << 16;
    pub const BE_OFF: u32 = 1 << 17;
}

/// Bits of `Timing::flags`
pub const CUSTOM: u32 = 1;
pub const REDUCED: u32 = 2;

/// What a mode needs to be made anew
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timing {
    pub size: (i32, i32),
    pub refresh: f32,
    pub flags: u32,
    /// Everything about the signal, in the order of the protocol
    pub signal: Option<[u32; 12]>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mode {
    /// They are counted over all outputs.
    pub number: u32,
    pub timing: Timing,
    pub is_preferred: bool,
}

impl Mode {
    pub fn name(&self) -> String { format!("{}x{}@{}", self.timing.size.0, self.timing.size.1, self.timing.refresh.round()) }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub id: i32,
    /// Of the socket, such as `eDP-1`
    pub name: String,
    pub uuid: String,
    /// What the screen says about itself (EDID)
    pub label: Vec<u8>,
    pub can: u32,
    pub enabled: bool,
    pub position: (i32, i32),
    /// In millimetres
    pub size: (i32, i32),
    /// By quarters, and mirrored from 4 on
    pub turn: u32,
    pub scale: f64,
    /// As they came
    pub modes: Vec<Mode>,
    /// The number of one of them
    pub mode: u32,
    pub custom: Vec<Timing>,
    pub priority: u32,
    /// The id of the output that this one shows, too
    pub source: i32,
    pub overscan: u32,
    pub vrr: u32,
    pub range: u32,
    pub hdr: bool,
    pub sdr_brightness: u32,
    pub wide_colors: bool,
    pub rotates: u32,
    pub profile: String,
    pub hdr_profile: String,
    pub profile_source: u32,
    pub hdr_profile_source: u32,
    /// Peak and average in nits, and the lowest in a 10000th of that
    pub limits: [u32; 3],
    /// What somebody wants to have in place of `limits`
    pub overrides: [Option<u32>; 3],
    /// This and the next three go up to 10000.
    pub gamut: u32,
    pub brightness: u32,
    pub dimming: u32,
    pub sharpness: u32,
    pub accuracy: u32,
    pub ddc: bool,
    /// Bits for each color, or 0 for as many as make sense
    pub bits: u32,
    pub bits_limit: u32,
    pub bits_range: (u32, u32),
    pub edr: u32,
    pub auto_brightness: bool,
    pub backlight_saving: u32,
}

impl Output {
    pub fn new(id: i32) -> Self {
        Self {
            id, name: String::new(), uuid: String::new(), label: Vec::new(), can: 0, enabled: false, position: (0, 0), size: (0, 0), turn: 0, scale: 1., modes: Vec::new(), mode: 0, custom: Vec::new(), priority: 0, source: 0,
            overscan: 0, vrr: 0, range: 0, hdr: false, sdr_brightness: 200, wide_colors: false, rotates: 1, profile: String::new(), hdr_profile: String::new(), profile_source: 0, hdr_profile_source: 2,
            limits: [0; 3], overrides: [None; 3], gamut: 0, brightness: 10_000, dimming: 10_000, sharpness: 0, accuracy: 0, ddc: true, bits: 0, bits_limit: 0, bits_range: (0, 0), edr: 1,
            auto_brightness: false, backlight_saving: 0,
        }
    }

    pub fn can(&self, what: u32) -> bool { self.can & what != 0 }

    /// Some can't be switched off.
    pub fn is_on(&self) -> bool { self.enabled || !self.can(can::BE_OFF) }

    pub fn mode(&self) -> Option<&Mode> { self.modes.iter().find(|m| m.number == self.mode) }

    /// In the order of KDE's lists, where 10 comes before 2. If several fit, the first one counts.
    pub fn sorted_modes(&self) -> Vec<&Mode> {
        let mut all: Vec<_> = self.modes.iter().collect();
        all.sort_by_key(|m| m.number.to_string());
        all
    }

    /// The largest and fastest of those that the screen prefers, or of all
    pub fn preferred_mode(&self) -> Option<&Mode> {
        let preferred: Vec<_> = self.modes.iter().filter(|m| m.is_preferred).collect();
        let area = |m: &Mode| i64::from(m.timing.size.0) * i64::from(m.timing.size.1);
        let all = if preferred.is_empty() { self.sorted_modes() } else { preferred };
        // The last one of those that are the same.
        all.into_iter().max_by(|a, b| area(a).cmp(&area(b)).then(a.timing.refresh.total_cmp(&b.timing.refresh)))
    }

    pub fn is_on_its_side(&self) -> bool { self.turn % 2 == 1 }

    /// In pixels, the way it stands
    pub fn pixels(&self) -> (i32, i32) {
        let (width, height) = self.mode().map_or((-1, -1), |m| m.timing.size);
        if self.is_on_its_side() { (height, width) } else { (width, height) }
    }

    /// Where it is on the desktop, and its size there. Everything is zero without any mode.
    pub fn geometry(&self) -> [i32; 4] {
        let (width, height) = self.pixels();
        #[allow(clippy::cast_possible_truncation, reason = "no screen is that large")]
        let scaled = |pixels: i32| (f64::from(pixels) / self.scale).ceil() as i32;
        if self.mode().is_some() { [self.position.0, self.position.1, scaled(width), scaled(height)] } else { [0; 4] }
    }

    /// What is on the other end, by the name of the socket. The number is KDE's.
    pub fn kind(&self) -> (u32, &'static str) {
        const BUILT_IN: [&str; 5] = ["LVDS", "IDP", "EDP", "LCD", "DSI"];
        const KINDS: [(&str, u32, &str); 14] = [
            ("VGA", 1, "VGA"), ("DVI-I", 3, "DVII"), ("DVI-A", 4, "DVIA"), ("DVI-D", 5, "DVID"), ("DVI", 2, "DVI"), ("HDMI", 6, "HDMI"), ("Panel", 7, "Panel"), ("TV-Composite", 9, "TVComposite"),
            ("TV-SVideo", 10, "TVSVideo"), ("TV-Component", 11, "TVComponent"), ("TV-SCART", 12, "TVSCART"), ("TV-C4", 13, "TVC4"), ("TV", 8, "TV"), ("DisplayPort", 14, "DisplayPort"),
        ];
        let name = self.name.to_uppercase();
        if BUILT_IN.iter().any(|b| name.starts_with(b)) {
            return (7, "Panel");
        }
        let known = KINDS.iter().find(|(part, ..)| self.name.contains(part)).map(|(_, number, kind)| (*number, *kind));
        known.unwrap_or(if self.name.starts_with("DP") { (14, "DisplayPort") } else { (0, "Unknown") })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// By their id
    pub outputs: Vec<Output>,
    /// Of the rectangle around everything that is on, or -1 if there was never an output
    pub size: (i32, i32),
}

/// The size of the smallest rectangle around all of them. It is KDE's: it doesn't know that some stand on their side.
pub fn around<'a>(outputs: impl Iterator<Item = &'a Output>) -> (i32, i32) {
    #[allow(clippy::cast_possible_truncation, reason = "no screen is that large")]
    let scaled = |pixels: i32, scale: f64| (f64::from(pixels) / scale).round() as i32;
    let corners = outputs.filter(|o| o.enabled).filter_map(|o| {
        let ((x, y), (width, height)) = (o.position, o.mode()?.timing.size);
        Some([x, y, x.saturating_add(scaled(width, o.scale)), y.saturating_add(scaled(height, o.scale))])
    });
    let all = corners.reduce(|[a, b, c, d], [e, f, g, h]| [a.min(e), b.min(f), c.max(g), d.max(h)]);
    all.map_or((0, 0), |[left, top, right, bottom]| (right.saturating_sub(left), bottom.saturating_sub(top)))
}

impl Config {
    /// The first one gets the panel. The others make room, so that no number is there twice.
    pub fn set_priority(&mut self, at: usize, priority: u32) {
        if self.outputs[at].priority != priority {
            self.outputs[at].priority = priority;
            self.sort_priorities(self.outputs[at].is_on().then_some(at));
        }
    }

    /// Numbers those that are on from 1 on. One of them keeps its number if that's possible.
    fn sort_priorities(&mut self, keep: Option<usize>) {
        let mut all: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for (n, output) in self.outputs.iter().enumerate().filter(|(_, o)| o.is_on()) {
            all.entry(output.priority).or_default().push(n);
        }
        let mut next = 1;
        for mut same in all.into_values() {
            let mut kept = keep.filter(|k| same.contains(k));
            same.retain(|n| Some(*n) != kept);
            // From the last one to the first
            same.sort_by(|a, b| self.outputs[*b].name.encode_utf16().cmp(self.outputs[*a].name.encode_utf16()));
            while kept.is_some() || !same.is_empty() {
                let is_its_turn = kept.is_some_and(|k| self.outputs[k].priority <= next || same.is_empty());
                let Some(output) = (if is_its_turn { kept.take() } else { same.pop() }) else { break };
                self.outputs[output].priority = next;
                next += 1;
            }
        }
    }

    /// Before they go to the compositor. Of two with the same number, the one with the lower id comes first.
    pub fn settle_priorities(&mut self) {
        let mut on: Vec<_> = (0..self.outputs.len()).filter(|n| self.outputs[*n].is_on()).collect();
        on.sort_by_key(|n| self.outputs[*n].priority);
        let Some(mut priority) = on.first().map(|n| self.outputs[*n].priority) else { return };
        for n in on.into_iter().skip(1) {
            if self.outputs[n].priority <= priority {
                self.outputs[n].priority = priority.saturating_add(1);
            }
            priority = priority.saturating_add(1);
        }
        self.sort_priorities(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(id: i32, name: &str, priority: u32, size: (i32, i32)) -> Output {
        let modes = vec![Mode { number: 1, timing: Timing { size, refresh: 60., ..Timing::default() }, is_preferred: false }];
        Output { name: name.into(), can: can::BE_OFF, enabled: true, modes, mode: 1, priority, ..Output::new(id) }
    }

    fn config(all: &[(&str, u32)]) -> Config {
        let outputs = (1..).zip(all).map(|(id, (name, priority))| output(id, name, *priority, (1920, 1080))).collect();
        Config { outputs, size: (0, 0) }
    }

    fn priorities(config: &Config) -> Vec<u32> { config.outputs.iter().map(|o| o.priority).collect() }

    #[test]
    fn one_becomes_the_first() {
        let mut all = config(&[("A", 1), ("B", 2), ("C", 3)]);
        all.set_priority(2, 1);
        assert_eq!(priorities(&all), [2, 3, 1]);
        all.set_priority(2, 2);
        // It keeps its number, and the one that had it moves up.
        assert_eq!(priorities(&all), [1, 3, 2]);
        all.set_priority(0, 100);
        assert_eq!(priorities(&all), [3, 2, 1]);
        // One that is off keeps what somebody gives it, and the others don't care.
        all.outputs[1].enabled = false;
        all.set_priority(1, 7);
        assert_eq!(priorities(&all), [2, 7, 1]);
    }

    #[test]
    fn nobody_shares_a_number() {
        for (before, after) in [([0, 0, 0], [1, 2, 3]), ([1, 3, 3], [1, 3, 2]), ([5, 5, 1], [2, 3, 1]), ([u32::MAX, u32::MAX, 0], [2, 3, 1])] {
            let mut all = config(&[("A", before[0]), ("C", before[1]), ("B", before[2])]);
            all.settle_priorities();
            assert_eq!(priorities(&all), after, "{before:?}");
        }
        let mut none = config(&[]);
        none.settle_priorities();
    }

    #[test]
    fn places() {
        let mut one = output(1, "DP-1", 1, (1920, 1080));
        (one.scale, one.position) = (1.25, (10, -20));
        assert_eq!(one.geometry(), [10, -20, 1536, 864]);
        one.turn = 3;
        assert_eq!((one.geometry(), one.pixels()), ([10, -20, 864, 1536], (1080, 1920)));
        let two = Output { position: (1546, 0), ..output(2, "DP-2", 2, (1000, 1000)) };
        assert_eq!(around([&one, &two].into_iter()), (2536, 1020));
        assert_eq!(around([&Output { enabled: false, ..two }].into_iter()), (0, 0));
        assert_eq!(Output::new(3).geometry(), [0; 4]);
    }

    #[test]
    fn the_best_mode() {
        let mode = |number, size, refresh, is_preferred| Mode { number, timing: Timing { size, refresh, ..Timing::default() }, is_preferred };
        let mut one = Output { modes: vec![mode(2, (800, 600), 60., false), mode(10, (800, 600), 75., false), mode(3, (640, 480), 100., true)], ..Output::new(1) };
        assert_eq!(one.preferred_mode().map(|m| m.number), Some(3));
        one.modes[2].is_preferred = false;
        assert_eq!(one.preferred_mode().map(|m| m.number), Some(10));
        assert_eq!(one.sorted_modes().iter().map(|m| m.number).collect::<Vec<_>>(), [10, 2, 3]);
        assert_eq!(one.modes[1].name(), "800x600@75");
    }

    #[test]
    fn kinds() {
        for (name, kind) in [("eDP-1", 7), ("HDMI-A-1", 6), ("DP-2", 14), ("DVI-I-1", 3), ("TV-C4", 13), ("lvds", 7), ("Virtual-1", 0), ("xDP", 0), ("ATV", 8)] {
            assert_eq!(Output { name: name.into(), ..Output::new(1) }.kind().0, kind, "{name}");
        }
    }
}
