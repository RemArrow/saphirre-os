// SPDX-FileCopyrightText: 2014 Sebastian Kügler <sebas@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What somebody wants to have different: `output.eDP-1.scale.1.5` and the like. The words, their mistakes and the
//! complaints are those of KDE's `kscreen-doctor`.
use crate::numbers::{decimal, quoted, unsigned, whole};
use crate::screens::{CUSTOM, Config, REDUCED, Timing, can};

const TURNS: [(&str, u32); 9] = [("none", 0), ("normal", 0), ("left", 1), ("right", 3), ("inverted", 2), ("flipped", 4), ("flipped90", 5), ("flipped180", 6), ("flipped270", 7)];

pub struct Orders<'a> {
    pub config: &'a mut Config,
    /// Asks the compositor where somebody is working, or says why nobody knows.
    pub active: &'a dyn Fn() -> Result<String, String>,
    /// For the output, and for the one for errors
    pub text: String,
    pub complaint: String,
    /// Whether anything was asked for, also if it's like that already
    pub is_changed: bool,
}

/// The rest doesn't count any more, and neither does what came before.
#[derive(Debug, PartialEq)]
pub struct Stop;

impl Orders<'_> {
    pub fn follow(&mut self, all: &[String]) -> Result<(), Stop> { all.iter().try_for_each(|order| self.one(order)) }

    fn remark(&mut self, text: &str) { self.complaint += &format!("kscreen.doctor: {text}\n"); }

    fn wrong(&mut self, text: &str) -> Stop {
        self.remark(text);
        Stop
    }

    fn find(&mut self, name: &str) -> Result<usize, Stop> {
        let outputs = &self.config.outputs;
        if let Some(n) = outputs.iter().position(|o| o.name == name || o.uuid == name) {
            return Ok(n);
        }
        let Some(id) = whole(name) else {
            self.complaint += &format!("Output with name or uuid {name} not found.\n");
            return Err(Stop);
        };
        outputs.iter().position(|o| o.id == id).ok_or_else(|| {
            self.complaint += &format!("Output with id {id} not found.\n");
            Stop
        })
    }

    /// One of these words
    fn pick<T: Copy>(&mut self, word: &str, words: &[(&str, T)], wrong: &str) -> Result<T, Stop> { words.iter().find(|(w, _)| *w == word).map(|(_, value)| *value).ok_or_else(|| self.wrong(wrong)) }

    /// On, off, or the other way around
    fn switch(&mut self, word: &str, now: bool, what: &str) -> Result<bool, Stop> {
        let wrong = format!("Wrong input: Only allowed values for {what} are \"enable\", \"disable\" and \"toggle\"");
        self.pick(&word.to_lowercase(), &[("enable", true), ("disable", false), ("toggle", !now)], &wrong)
    }

    /// Anything that isn't a number counts as 0, like with KDE's.
    fn up_to_100(&mut self, number: Option<u32>, what: &str) -> Result<u32, Stop> { Some(number.unwrap_or_default()).filter(|n| *n <= 100).ok_or_else(|| self.wrong(&format!("Wrong input: {what} 0 to 100"))) }

    fn nits(&mut self, word: &str, what: &str) -> Result<Option<u32>, Stop> {
        if word == "disable" {
            return Ok(None);
        }
        unsigned(word).filter(|n| *n != 0).map(Some).ok_or_else(|| self.wrong(&format!("Wrong input: {what} must be bigger than 0")))
    }

    fn enable(&mut self, at: usize, enabled: bool) {
        let output = &mut self.config.outputs[at];
        let id = output.id;
        if output.can(can::BE_OFF) {
            output.enabled = enabled;
            self.text += &format!("{} output {id}\n", if enabled { "Enabling" } else { "Disabling" });
            self.is_changed = true;
        } else {
            self.remark(&format!("Output {id} does not support disabling"));
        }
    }

    #[allow(clippy::too_many_lines, reason = "one place for each word")]
    fn one(&mut self, order: &str) -> Result<(), Stop> {
        let all: Vec<_> = order.split('.').collect();
        let (["output", name, what, values @ ..], count) = (&*all, all.len()) else { return Ok(()) };
        let active;
        let name = if *name == "activeOutput" {
            active = (self.active)().map_err(|e| self.wrong(&e))?;
            &*active
        } else {
            name
        };
        let at = self.find(name)?;
        let value = values.first().copied().unwrap_or_default();
        let id = self.config.outputs[at].id;
        // A closure would keep all of it.
        macro_rules! output {
            () => { self.config.outputs[at] };
        }
        match (*what, count) {
            ("primary", 3) => self.config.set_priority(at, 1),
            ("priority", 4) => {
                let priority = unsigned(value).filter(|p| *p <= 100).ok_or_else(|| self.wrong("Wrong input: allowed values for priority are from 1 to 100"))?;
                self.config.set_priority(at, priority);
            }
            ("enable" | "disable", 3) => {
                self.enable(at, *what == "enable");
                return Ok(());
            }
            ("mode", 4) => {
                let Some(mode) = output!().sorted_modes().into_iter().find(|m| m.number.to_string() == value || m.name() == value).map(|m| m.number) else {
                    self.text += &format!("Output mode {value} not found.\n");
                    return Err(Stop);
                };
                output!().mode = mode;
            }
            ("position", 4) => {
                let [x, y] = value.split(',').collect::<Vec<_>>()[..] else { return Err(self.wrong(&format!("Invalid position: {}", quoted(value)))) };
                let (Some(x), Some(y)) = (whole(x), whole(y)) else {
                    self.complaint += &format!("Unable to parse position: {value}\n");
                    return Err(Stop);
                };
                output!().position = (x, y);
            }
            ("scale", 4 | 5) => {
                let number = values.join(".").replacen(value, &value.replace(',', "."), 1);
                // KDE's sends what isn't a number to the compositor.
                let scale = decimal(&number).filter(|s| *s != 0.).ok_or_else(|| self.wrong(&format!("Could not set scale  0  to output  {id}")))?;
                let output = &mut output!();
                if (output.scale - scale).abs() * 1e12 > output.scale.abs().min(scale.abs()) {
                    output.scale = scale;
                }
            }
            ("orientation" | "rotation", 4) => {
                let turn = value.to_lowercase();
                output!().turn = self.pick(&turn, &TURNS, &format!("Could not set orientation  {}  to output  {id}", quoted(&turn)))?;
            }
            ("overscan", 4) => output!().overscan = self.up_to_100(Some(whole(value).unwrap_or_default().cast_unsigned()), "allowed values for overscan are from")?,
            ("vrrpolicy", 4) => output!().vrr = self.pick(&value.to_lowercase(), &[("never", 0), ("always", 1), ("automatic", 2)], "Wrong input: Only allowed values are \"never\", \"always\" and \"automatic\"")?,
            ("rgbrange", 4) => output!().range = self.pick(&value.to_lowercase(), &[("automatic", 0), ("full", 1), ("limited", 2)], "Wrong input: Only allowed values for rgbrange are \"automatic\", \"full\" and \"limited\"")?,
            ("hdr", 4) => output!().hdr = self.switch(value, output!().hdr, "hdr")?,
            ("wcg", 4) => output!().wide_colors = self.switch(value, output!().wide_colors, "wcg")?,
            ("hdrAndWcg", 4) => {
                let is_on = self.switch(value, output!().hdr, "hdrAndWcg")?;
                (output!().hdr, output!().wide_colors) = (is_on, is_on);
            }
            ("sdr-brightness", 4) => {
                let nits = whole(value).and_then(|n| u32::try_from(n).ok()).filter(|n| (50..=10_000).contains(n));
                output!().sdr_brightness = nits.ok_or_else(|| self.wrong("Wrong input: Allowed range for sdr-brightness is 50 to 10000"))?;
            }
            ("iccprofile", 4..) => output!().profile = values.join("."),
            ("hdrIccProfile", 4..) => output!().hdr_profile = values.join("."),
            ("sdrGamut", 4..) => output!().gamut = 100 * self.up_to_100(unsigned(value), "Allowed range for sdr wideness is")?,
            ("maxBrightnessOverride", 4..) => output!().overrides[0] = self.nits(value, "max brightness")?,
            ("maxAverageBrightnessOverride", 4..) => output!().overrides[1] = self.nits(value, "max average brightness")?,
            ("minBrightnessOverride", 4..) => {
                let nits = if value == "disable" { None } else { Some(unsigned(value).ok_or_else(|| self.wrong(&format!("Wrong input: couldn't parse {}", quoted(value))))?) };
                output!().overrides[2] = nits;
            }
            ("colorProfileSource", 4..) => output!().profile_source = self.pick(value, &[("sRGB", 0), ("ICC", 1), ("EDID", 2)], "Wrong input: only allowed values for colorProfileSource are \"sRGB\", \"ICC\" and \"EDID\"")?,
            ("hdrColorProfileSource", 4..) => output!().hdr_profile_source = self.pick(value, &[("ICC", 1), ("EDID", 2)], "Wrong input: only allowed values for hdrColorProfileSource are \"ICC\" and \"EDID\"")?,
            ("brightness", 4..) => output!().brightness = 100 * self.up_to_100(unsigned(value), "Allowed range for brightness is")?,
            ("colorPowerTradeoff", 4..) => {
                let wrong = "Wrong input: only allowed values for colorPowerTradeoff are \"preferEfficiency\" and \"preferAccuracy\"";
                output!().accuracy = self.pick(value, &[("preferEfficiency", 0), ("preferAccuracy", 1)], wrong)?;
            }
            ("dimming", 4..) => output!().dimming = 100 * self.up_to_100(unsigned(value), "Allowed range for dimming is")?,
            ("mirror", 4..) => {
                let source = if value == "none" { Ok(0) } else { self.find(value).map(|n| self.config.outputs[n].id) };
                output!().source = source.map_err(|_| self.wrong(&format!("No output {value}")))?;
            }
            ("ddcCi", 4..) => output!().ddc = self.pick(&value.to_lowercase(), &[("allow", true), ("disallow", false)], "Wrong input: Only allowed values for ddcCi are \"allow\" and \"disallow\"")?,
            ("maxbpc", 4..) => {
                let bits = if value == "automatic" { Some(0) } else { unsigned(value).filter(|b| (6..=16).contains(b) && b % 2 == 0) };
                output!().bits = bits.ok_or_else(|| self.wrong("Wrong input: Only 'automatic' and whole numbers between 6 and 16 are allowed"))?;
            }
            ("edrPolicy", 4..) => output!().edr = self.pick(value, &[("never", 0), ("always", 1)], "Wrong input: Only 'never' and 'automatic' are valid")?,
            ("sharpness", 4..) => output!().sharpness = 100 * self.up_to_100(unsigned(value), "Allowed range for sharpness is")?,
            ("addCustomMode", 6..) => {
                let blanking = values.get(3).map_or(Ok(0), |b| self.pick(b, &[("reduced", REDUCED), ("full", 0)], "Invalid input: Only 'reduced' or 'full' allowed"))?;
                let [width, height, refresh] = [0, 1, 2].map(|n| unsigned(values[n]).unwrap_or_default());
                #[allow(clippy::cast_precision_loss, reason = "KDE's calculates with these")]
                output!().custom.push(Timing { size: (width.cast_signed(), height.cast_signed()), refresh: refresh as f32 / 1000., flags: CUSTOM | blanking, signal: None });
            }
            ("removeCustomMode", 4) => {
                let n = usize::try_from(whole(value).unwrap_or_default()).ok().filter(|n| *n < output!().custom.len()).ok_or_else(|| self.wrong("Invalid index"))?;
                output!().custom.remove(n);
            }
            ("autoBrightness", 4..) => output!().auto_brightness = self.pick(value, &[("enable", true), ("disable", false)], "Invalid input: Only 'enable' and 'disable' are allowed")?,
            ("autoRotatePolicy", 4) => output!().rotates = self.pick(value, &[("never", 0), ("inTabletMode", 1), ("always", 2)], "Invalid input: Only 'never', 'inTabletMode', and 'always' are allowed")?,
            ("abm", 4..) => output!().backlight_saving = unsigned(value).filter(|l| *l < 5).ok_or_else(|| self.wrong("Invalid input: Allowed values for abm level are 0, 1, 2, 3, 4"))?,
            _ => {
                self.complaint += &format!("Unable to parse arguments: {order}\n");
                return Err(Stop);
            }
        }
        self.is_changed = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::{Mode, Output};

    fn config() -> Config {
        let mode = |number, size, refresh| Mode { number, timing: Timing { size, refresh, ..Timing::default() }, is_preferred: false };
        let one = |id, name: &str, modes: Vec<Mode>| Output { name: name.into(), uuid: format!("uuid-{id}"), can: u32::MAX, enabled: true, priority: id as u32, mode: modes[0].number, modes, ..Output::new(id) };
        Config { outputs: vec![one(1, "eDP-1", vec![mode(1, (1920, 1200), 60.), mode(2, (1920, 1200), 59.95)]), one(2, "HDMI-A-1", vec![mode(3, (800, 600), 75.)])], size: (0, 0) }
    }

    /// The outputs, everything that was said, and whether it goes to the compositor
    fn follow(orders: &str) -> (Vec<Output>, String, bool) {
        let mut config = config();
        let active = || if orders.contains("lost") { Err("DBus error from KWin: \"x\" \"y\"".into()) } else { Ok("HDMI-A-1".into()) };
        let mut all = Orders { config: &mut config, active: &active, text: String::new(), complaint: String::new(), is_changed: false };
        let is_right = all.follow(&orders.split(' ').map(str::to_owned).collect::<Vec<_>>()).is_ok();
        let (said, is_changed) = (all.text + &all.complaint, all.is_changed);
        (config.outputs, said, is_right && is_changed)
    }

    #[test]
    fn right_ones() {
        let (all, said, goes) = follow("output.eDP-1.scale.1,5 output.uuid-2.scale.1.25 output.2.position.-5,7 output.activeOutput.rotation.LEFT output.eDP-1.mode.1920x1200@60 output.2.primary output.1.iccprofile./a/b.icc");
        assert_eq!((&*said, goes), ("", true));
        assert_eq!((all[0].scale, all[1].scale, all[1].position, all[1].turn, &*all[0].profile), (1.5, 1.25, (-5, 7), 1, "/a/b.icc"));
        assert_eq!((all[0].mode, all[0].priority, all[1].priority), (1, 2, 1));
        let (all, said, _) = follow("output.1.disable output.2.enable output.2.addCustomMode.1.2.75000 output.2.addCustomMode.3.4.60000.reduced output.2.removeCustomMode.0 output.1.mirror.2 output.1.hdrAndWcg.toggle output.1.brightness.50");
        assert_eq!(said, "Disabling output 1\nEnabling output 2\n");
        assert_eq!(all[1].custom, [Timing { size: (3, 4), refresh: 60., flags: CUSTOM | REDUCED, signal: None }]);
        assert_eq!((all[0].enabled, all[0].source, all[0].hdr, all[0].wide_colors, all[0].brightness), (false, 2, true, true, 5000));
    }

    #[test]
    fn wrong_ones() {
        for (order, said) in [
            ("output.DP-9.enable", "Output with name or uuid DP-9 not found.\n"),
            ("output.7.enable", "Output with id 7 not found.\n"),
            ("output.1.mode.800x600@75", "Output mode 800x600@75 not found.\n"),
            ("output.1.position.1", "kscreen.doctor: Invalid position: \"1\"\n"),
            ("output.1.position.1,x", "Unable to parse position: 1,x\n"),
            ("output.1.scale.nan", "kscreen.doctor: Could not set scale  0  to output  1\n"),
            ("output.1.scale.0.0", "kscreen.doctor: Could not set scale  0  to output  1\n"),
            ("output.1.rotation.Up", "kscreen.doctor: Could not set orientation  \"up\"  to output  1\n"),
            ("output.1.overscan.-1", "kscreen.doctor: Wrong input: allowed values for overscan are from 0 to 100\n"),
            ("output.1.brightness.101", "kscreen.doctor: Wrong input: Allowed range for brightness is 0 to 100\n"),
            ("output.1.mirror.x", "Output with name or uuid x not found.\nkscreen.doctor: No output x\n"),
            ("output.1.enable.now", "Unable to parse arguments: output.1.enable.now\n"),
            ("output.1.brightness", "Unable to parse arguments: output.1.brightness\n"),
            ("output.activeOutput.lost", "kscreen.doctor: DBus error from KWin: \"x\" \"y\"\n"),
        ] {
            // Nothing of it happens, also not what was right.
            assert_eq!(follow(&format!("output.2.scale.2 {order} output.2.disable")), (follow("output.2.scale.2").0, said.into(), false), "{order}");
        }
        // Whatever has another form is no order at all.
        assert_eq!(follow("output.1 screen.1.enable x"), (config().outputs, String::new(), false));
    }
}
