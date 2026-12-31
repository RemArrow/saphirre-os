// SPDX-FileCopyrightText: 2023 Xaver Hugl <xaver.hugl@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keeps the settings of all displays that were ever connected, and where they were next to each other. The same display
//! gets its settings back even if it's connected to another port, unless there are two that look alike.
use crate::curve::Point;
use crate::json::Text;
use crate::modes::{CUSTOM, Modeline, Offered};
use crate::{Place, choose_mode, choose_scale};
use facet_geometry::Rect;

/// An `Option` that C++ understands
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Maybe<T> {
    #[default]
    No,
    Yes(T),
}

impl<T> From<Option<T>> for Maybe<T> {
    fn from(value: Option<T>) -> Self { value.map_or(Self::No, Self::Yes) }
}

impl<T: Copy> Maybe<T> {
    pub fn get(self) -> Option<T> { if let Self::Yes(value) = self { Some(value) } else { None } }

    fn or(self, other: T) -> Self { Self::Yes(self.get().unwrap_or(other)) }
}

/// Settings that are only numbers, laid out like `KWin::Facet::DisplayValues`. Numbers with a meaning are those of KWin.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Values {
    /// The one that the user wants. At the moment there may be another one.
    pub mode: Maybe<Modeline>,
    pub scale: Maybe<f64>,
    pub transform: Maybe<u32>,
    /// Without what the sensor says about how the computer is held
    pub manual_transform: Maybe<u32>,
    pub overscan: Maybe<u32>,
    pub rgb_range: Maybe<u32>,
    pub adaptive_sync: Maybe<u32>,
    pub high_dynamic_range: Maybe<bool>,
    pub reference_luminance: Maybe<u32>,
    pub wide_gamut: Maybe<bool>,
    pub auto_rotation: Maybe<u32>,
    pub color_source: Maybe<u32>,
    pub hdr_color_source: Maybe<u32>,
    pub max_peak_brightness: Maybe<f64>,
    pub max_average_brightness: Maybe<f64>,
    pub min_brightness: Maybe<f64>,
    pub gamut_wideness: Maybe<f64>,
    pub brightness: Maybe<f64>,
    pub software_brightness: Maybe<bool>,
    pub color_power: Maybe<u32>,
    pub detected_ddc: Maybe<bool>,
    pub allow_ddc: Maybe<bool>,
    pub max_bits: Maybe<u32>,
    pub extended_range: Maybe<u32>,
    pub sharpness: Maybe<f64>,
    pub automatic_brightness: Maybe<bool>,
    pub backlight_saving: Maybe<u32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub values: Values,
    /// Other displays that show the same picture name it by this.
    pub uuid: Option<Text>,
    pub profile: Option<Text>,
    pub hdr_profile: Option<Text>,
    pub custom_modes: Option<Vec<Modeline>>,
    pub curve: Option<Vec<Point>>,
}

/// What tells one display from another. Any of these can be missing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Name {
    pub edid: Text,
    pub hash: Text,
    /// The way to it, if it's behind another display
    pub path: Text,
    pub connector: Text,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Known {
    pub name: Name,
    /// From a file of an older version, as long as the display wasn't connected
    pub old_mode: Option<Modeline>,
    pub settings: Settings,
}

/// One display among others
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spot {
    pub position: (i32, i32),
    pub is_enabled: bool,
    pub priority: i32,
    /// The display whose picture it shows, too
    pub source: Text,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Setup {
    pub is_lid_closed: bool,
    /// Each with the number of the display
    pub spots: Vec<(usize, Spot)>,
}

impl Setup {
    pub fn spot(&self, number: usize) -> Option<&Spot> { self.spots.iter().find(|(n, _)| *n == number).map(|(_, spot)| spot) }
}

/// A display that is connected
#[derive(Clone, Debug)]
pub struct Display<'a> {
    pub name: Name,
    /// Not for a headset, for example. That only counts when somebody looks for displays that are alike.
    pub is_relevant: bool,
    pub is_internal: bool,
    pub can_be_off: bool,
    pub dims_by_itself: bool,
    pub has_broken_ddc: bool,
    /// How its panel is built in
    pub panel: u32,
    pub scale: f64,
    /// In millimeters
    pub size: (i32, i32),
    pub native: Option<(i32, i32)>,
    pub average_brightness: f64,
    pub modes: &'a [Offered],
}

/// What KDE's settings from before Plasma 6 say about a display
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Hint {
    pub is_enabled: Maybe<bool>,
    pub mode: Maybe<Modeline>,
    pub transform: Maybe<u32>,
    pub overscan: Maybe<u32>,
    pub rgb_range: Maybe<u32>,
    pub adaptive_sync: Maybe<u32>,
}

/// How a display should be from now on
#[derive(Clone, Debug)]
pub struct Config {
    /// Its number among those that were asked about
    pub display: usize,
    pub mode: Modeline,
    pub settings: Settings,
    pub spot: Spot,
    /// These displays were never together. Settings that nobody has made up are left out.
    pub is_new: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    NoDisplays,
    /// They have been together before.
    Known,
    /// They have, but with an open lid.
    LidClosed,
    /// Somebody has to call `invent`.
    New,
}

#[derive(Clone, Default)]
pub struct Store {
    pub(crate) known: Vec<Known>,
    pub(crate) setups: Vec<Setup>,
    configs: Vec<Config>,
    /// What it was before the settings that somebody is trying out. As long as nobody knows whether they work, only this gets
    /// into the file.
    pub(crate) working: Option<Box<Self>>,
}

/// Which display has which number in the store
type Numbers = Vec<(usize, usize)>;

/// The same order as `std::ranges::partition`, which doesn't keep the old one. New displays are placed in this order.
fn partition<T>(all: &mut [T], is_first: impl Fn(&T) -> bool) {
    let (mut start, mut end) = (0, all.len());
    loop {
        while start != end && is_first(&all[start]) {
            start += 1;
        }
        if start == end {
            return;
        }
        end -= 1;
        while start != end && !is_first(&all[end]) {
            end -= 1;
        }
        if start == end {
            return;
        }
        all.swap(start, end);
        start += 1;
    }
}

impl Known {
    /// The mode that the user wants, if the display has it
    fn mode(&self, display: &Display) -> Option<Modeline> {
        // One that somebody has typed in can look like one that the display offers, without being on the user's list.
        let custom = self.settings.custom_modes.iter().flatten();
        let offered = display.modes.iter().filter(|m| !m.is_removed).map(|m| &m.mode);
        if let Some(mode) = self.settings.values.mode.get() {
            let is_there = if mode.flags & CUSTOM != 0 { custom.into_iter().any(|m| *m == mode) } else { offered.into_iter().any(|m| *m == mode) };
            return is_there.then_some(mode);
        }
        let mode = self.old_mode?;
        if mode.flags & CUSTOM != 0 { mode.find_old(custom, true) } else { mode.find_old(offered, false) }
    }
}

impl Display<'_> {
    fn choose_mode(&self) -> Modeline {
        let modes: Vec<_> = self.modes.iter().map(Offered::candidate).collect();
        let is_vga = self.name.connector.0.windows(3).any(|w| w == b"VGA".map(u16::from));
        choose_mode(&modes, self.native, is_vga).map(|i| self.modes[i].mode).unwrap_or_default()
    }
}

impl Config {
    /// What it covers next to the others, if it is at this place
    fn rect(&self, (x, y): (i32, i32), display: &Display) -> Rect<i32> {
        let values = &self.settings.values;
        let scale = values.scale.get().unwrap_or(display.scale);
        let scaled = |pixels: i32| (f64::from(pixels) / scale).ceil() as i32;
        let (mut width, mut height) = (scaled(self.mode.width), scaled(self.mode.height));
        if !is_upright(values) {
            (width, height) = (height, width);
        }
        Rect::new(x, y, x.saturating_add(width), y.saturating_add(height))
    }
}

fn is_upright(values: &Values) -> bool { values.transform.get().unwrap_or(0).is_multiple_of(2) }


impl Store {
    pub fn configs(&self) -> &[Config] { &self.configs }

    pub fn clear(&mut self) { *self = Self::default(); }

    fn relevant(displays: &[Display]) -> Vec<usize> { (0..displays.len()).filter(|i| displays[*i].is_relevant).collect() }

    /// The number of this display. `among` are the others that are connected.
    fn find(&self, display: usize, displays: &[Display], among: &[usize]) -> Option<usize> {
        let name = &displays[display].name;
        let is_unique = |is_same: &dyn Fn(&Name) -> bool| among.iter().filter(|i| is_same(&displays[**i].name)).count() == 1;
        let search = |fits: &dyn Fn(&Name) -> bool| self.known.iter().enumerate().filter(|(_, k)| fits(&k.name)).map(|(i, _)| i).collect::<Vec<_>>();
        let mut edid = name.edid.clone();
        let same = search(&|n| n.edid == edid);
        if let [one] = same[..]
            && !name.edid.is_empty()
            && is_unique(&|n| n.edid == name.edid)
        {
            return Some(one);
        }
        if same.is_empty() {
            // Maybe nobody could read its EDID in the past. The hash is still the same.
            edid = Text::default();
        }
        if is_unique(&|n| n.hash == name.hash) {
            match search(&|n| n.edid == edid && n.hash == name.hash)[..] {
                [] => return None,
                [one] => return Some(one),
                _ => {}
            }
        }
        if !name.path.is_empty()
            && is_unique(&|n| n.hash == name.hash && n.path == name.path)
            && let [one] = search(&|n| n.edid == edid && n.hash == name.hash && n.path == name.path)[..]
        {
            return Some(one);
        }
        // Two with the same names in everything don't exist, so the first one is right.
        search(&|n| n.edid == edid && n.hash == name.hash && n.path == name.path && n.connector == name.connector).first().copied()
    }

    /// The displays that were never here get a place in the store.
    fn register(&mut self, displays: &[Display], new_uuid: &dyn Fn() -> Text) {
        let all: Vec<_> = (0..displays.len()).collect();
        for display in Self::relevant(displays) {
            let number = self.find(display, displays, &all).unwrap_or_else(|| {
                self.known.push(Known::default());
                self.known.len() - 1
            });
            let known = &mut self.known[number];
            known.name = displays[display].name.clone();
            known.settings.uuid.get_or_insert_with(new_uuid);
        }
    }

    /// The setup for exactly these displays
    fn find_setup(&self, displays: &[Display], among: &[usize], is_lid_closed: bool) -> Option<(usize, Numbers)> {
        let numbers = among.iter().map(|i| Some((*i, self.find(*i, displays, among)?))).collect::<Option<Numbers>>()?;
        let is_it = |setup: &Setup| setup.is_lid_closed == is_lid_closed && setup.spots.len() == numbers.len() && numbers.iter().all(|(_, n)| setup.spot(*n).is_some());
        let setup = self.setups.iter().position(is_it)?;
        let is_impossible = numbers.iter().any(|(i, n)| !displays[*i].can_be_off && self.setups[setup].spot(*n).is_some_and(|s| !s.is_enabled));
        (!is_impossible).then_some((setup, numbers))
    }

    /// The setup with as many of these displays as possible, and no others
    fn find_part(&self, displays: &[Display], among: &[usize], is_lid_closed: bool) -> Option<(usize, Numbers)> {
        let numbers: Numbers = among.iter().filter_map(|i| Some((*i, self.find(*i, displays, among)?))).collect();
        let fitting = |setup: &Setup| {
            let has_others = setup.spots.iter().any(|(n, _)| numbers.iter().all(|(_, number)| number != n));
            if setup.is_lid_closed != is_lid_closed || has_others { 0 } else { numbers.iter().filter(|(_, n)| setup.spot(*n).is_some()).count() }
        };
        // The first one of the best
        let (setup, count) = self.setups.iter().map(fitting).enumerate().reduce(|best, one| if one.1 > best.1 { one } else { best })?;
        (count != 0 && count != among.len()).then_some((setup, numbers))
    }

    fn configs_of(&self, setup: usize, numbers: &Numbers, displays: &[Display]) -> Vec<Config> {
        let of = |(display, number): &(usize, usize)| {
            let known = &self.known[*number];
            let mode = known.mode(&displays[*display]).unwrap_or_else(|| displays[*display].choose_mode());
            let spot = self.setups[setup].spot(*number).cloned().unwrap_or_default();
            Config { display: *display, mode, settings: known.settings.clone(), spot, is_new: false }
        };
        numbers.iter().map(of).collect()
    }

    /// With a closed lid, the other displays stay the way that they are. Only the gap is closed, if there is one.
    fn close_lid(&self, displays: &[Display], among: &[usize]) -> Option<Vec<Config>> {
        let internal = among.iter().position(|i| displays[*i].is_internal)?;
        let (setup, numbers) = self.find_setup(displays, among, false)?;
        let mut configs = self.configs_of(setup, &numbers, displays);
        if !configs[internal].spot.is_enabled {
            return Some(configs);
        }
        configs[internal].spot.is_enabled = false;
        if configs.iter().all(|c| !c.spot.is_enabled) {
            return None;
        }
        let gone = configs[internal].rect(configs[internal].spot.position, &displays[configs[internal].display]);
        let closer = |place: i32, start: i32, end: i32| if place >= end { place.saturating_sub(end.saturating_sub(start)) } else { place };
        let places: Vec<_> = configs.iter().map(|c| c.spot.position).map(|(x, y)| (closer(x, gone.left, gone.right), closer(y, gone.top, gone.bottom))).collect();
        // Not if they would cover each other then. Those that show the same picture always do.
        let is_seen = |(c, _): &(&Config, _)| c.spot.is_enabled && c.spot.source.is_empty();
        let covered: Vec<_> = configs.iter().zip(&places).filter(is_seen).map(|(c, place)| c.rect(*place, &displays[c.display])).collect();
        if (1..covered.len()).all(|i| covered[..i].iter().all(|other| !other.intersects(&covered[i]))) {
            configs.iter_mut().zip(places).for_each(|(c, place)| c.spot.position = place);
        }
        Some(configs)
    }

    /// How these displays should be. The answer is in `configs`.
    pub fn query(&mut self, displays: &[Display], is_lid_closed: bool, new_uuid: &dyn Fn() -> Text) -> Answer {
        let among = Self::relevant(displays);
        self.configs.clear();
        if among.is_empty() {
            return Answer::NoDisplays;
        }
        self.register(displays, new_uuid);
        if let Some((setup, numbers)) = self.find_setup(displays, &among, is_lid_closed) {
            self.configs = self.configs_of(setup, &numbers, displays);
            return Answer::Known;
        }
        if is_lid_closed && let Some(configs) = self.close_lid(displays, &among) {
            self.configs = configs;
            return Answer::LidClosed;
        }
        Answer::New
    }

    /// Which displays will be on after `query`, if they have been together before.
    pub fn expected(&self, displays: &[Display], is_lid_closed: bool) -> Option<Vec<bool>> {
        let (setup, numbers) = self.find_setup(displays, &Self::relevant(displays), is_lid_closed)?;
        let is_on = |i| numbers.iter().any(|(display, n)| *display == i && self.setups[setup].spot(*n).is_some_and(|spot| spot.is_enabled));
        Some((0..displays.len()).map(is_on).collect())
    }

    /// For displays that were never together. `hints` has one for each display. A computer without a lid is something that
    /// people hold in their hands.
    pub fn invent(&mut self, displays: &[Display], hints: &[Hint], is_lid_closed: bool, has_lid: bool) {
        let among = Self::relevant(displays);
        let closest = self.find_part(displays, &among, is_lid_closed);
        let mut order = among.clone();
        if let Some((setup, numbers)) = &closest {
            // First those whose place is known
            partition(&mut order, |i| numbers.iter().any(|(display, number)| display == i && self.setups[*setup].spot(*number).is_some()));
        }
        let (mut right, mut next_priority) = ((0, 0), 0);
        self.configs = order.into_iter().map(|i| {
            let (display, hint) = (&displays[i], hints.get(i).copied().unwrap_or_default());
            let number = self.find(i, displays, &among);
            let spot = closest.as_ref().zip(number).and_then(|((setup, _), number)| self.setups[*setup].spot(number));
            let known = number.map(|n| self.known[n].clone()).unwrap_or_default();
            let offered = |mode: &Modeline| display.modes.iter().any(|m| !m.is_removed && m.mode == *mode);
            let mode = known.mode(display).or_else(|| hint.mode.get().filter(offered)).unwrap_or_else(|| display.choose_mode());
            let place = if !display.is_internal { Place::External } else if has_lid { Place::Laptop } else { Place::Handheld };
            let (old, turned) = (known.settings.values, hint.transform.get().unwrap_or(display.panel));
            let settings = Settings {
                values: Values {
                    mode: Maybe::Yes(mode),
                    // The old settings can be those of X11, and then they have a wrong scale.
                    scale: old.scale.or(choose_scale(mode.size(), display.size, place)),
                    transform: old.transform.or(turned),
                    manual_transform: old.manual_transform.or(turned),
                    overscan: old.overscan.or(hint.overscan.get().unwrap_or(0)),
                    rgb_range: old.rgb_range.or(hint.rgb_range.get().unwrap_or(0)),
                    adaptive_sync: old.adaptive_sync.or(hint.adaptive_sync.get().unwrap_or(0)),
                    high_dynamic_range: old.high_dynamic_range.or(false),
                    reference_luminance: old.reference_luminance.or(display.average_brightness.clamp(200.0, 500.0) as u32),
                    wide_gamut: old.wide_gamut.or(false),
                    // While it's a tablet
                    auto_rotation: old.auto_rotation.or(1),
                    // sRGB, and what the display says about itself
                    color_source: old.color_source.or(0),
                    hdr_color_source: old.hdr_color_source.or(2),
                    brightness: old.brightness.or(1.0),
                    software_brightness: old.software_brightness.or(!display.dims_by_itself),
                    color_power: old.color_power.or(0),
                    detected_ddc: old.detected_ddc.or(false),
                    allow_ddc: old.allow_ddc.or(!display.has_broken_ddc),
                    // Always
                    extended_range: old.extended_range.or(1),
                    sharpness: old.sharpness.or(0.0),
                    automatic_brightness: old.automatic_brightness.or(false),
                    backlight_saving: old.backlight_saving.or(0),
                    ..old
                },
                ..known.settings
            };
            let is_enabled = hint.is_enabled.get().unwrap_or(!is_lid_closed || !display.is_internal || among.len() == 1);
            let spot = spot.cloned().unwrap_or_else(|| Spot { position: right, is_enabled, priority: next_priority, source: Text::default() });
            // One without a priority is the very last, and there is nothing after that.
            next_priority = next_priority.max(spot.priority.checked_add(1).unwrap_or(0));
            if spot.is_enabled {
                let width = f64::from(if is_upright(&settings.values) { mode.width } else { mode.height });
                let end = (f64::from(spot.position.0) + width / settings.values.scale.get().unwrap_or(1.0)).ceil();
                // With a scale from a broken file, the end can be further away than any number.
                if end < f64::from(i32::MAX) && (end as i32 > right.0 || end as i32 == right.0 && spot.position.1 < right.1) {
                    right = (end as i32, spot.position.1);
                }
            }
            Config { display: i, mode, settings, spot, is_new: true }
        }).collect();
    }

    /// What gets remembered from now on may not work.
    pub fn try_out(&mut self) {
        if self.working.is_none() {
            self.working = Some(Box::new(self.clone()));
        }
    }

    /// Now somebody knows. If it didn't work, it's forgotten. Says whether there is something to save.
    pub fn settle(&mut self, has_worked: bool) -> bool {
        let Some(working) = self.working.take() else { return false };
        if !has_worked {
            *self = *working;
        }
        has_worked
    }

    /// Remembers how the displays are now. Says whether there is something to save.
    pub fn remember(&mut self, displays: &[Display], now: Vec<(Settings, Spot)>, is_lid_closed: bool, new_uuid: &dyn Fn() -> Text) -> bool {
        let (among, all) = (Self::relevant(displays), (0..displays.len()).collect::<Vec<_>>());
        if among.is_empty() {
            return false;
        }
        self.register(displays, new_uuid);
        let setup = self.find_setup(displays, &among, is_lid_closed).map_or_else(|| {
            self.setups.push(Setup { is_lid_closed, spots: Vec::new() });
            self.setups.len() - 1
        }, |(setup, _)| setup);
        for (display, (settings, spot)) in now.into_iter().enumerate().filter(|(i, _)| displays[*i].is_relevant) {
            let Some(number) = self.find(display, displays, &all) else { continue };
            let known = &mut self.known[number];
            let uuid = known.settings.uuid.take();
            *known = Known { name: displays[display].name.clone(), old_mode: None, settings: Settings { uuid, ..settings } };
            let spots = &mut self.setups[setup].spots;
            match spots.iter_mut().find(|(n, _)| *n == number) {
                Some((_, old)) => *old = spot,
                None => spots.push((number, spot)),
            }
        }
        self.working.is_none()
    }
}

#[cfg(test)]
mod tests;
