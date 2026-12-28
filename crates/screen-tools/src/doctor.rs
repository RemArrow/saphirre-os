// SPDX-FileCopyrightText: 2014 Sebastian Kügler <sebas@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kscreen-doctor`: shows the screens, changes them and makes them dark. Its exit code is 0 for almost everything, also
//! when nothing has changed: KDE's means to say more, but forgets it on the way.
use crate::compositor::{Answer, Compositor};
use crate::numbers::quoted;
use crate::orders::Orders;
use crate::{json, show};
use anyhow::Result;
use saphirre_kde::options::{End, Given, HELP, HELP_ALL, Tool, flag, with};
use std::time::Duration;
use zbus::Error;
use zbus::blocking::{Connection, connection::Builder};
use zbus::zvariant::OwnedValue;

const ABOUT: &str = "\
    kscreen-doctor allows to change the screen setup from the command-line.\n\
    \n\
    Setting the output configuration is done in an atomic fashion, all settings\n\
    are applied in a single command.\n\
    kscreen-doctor can be used to enable and disable outputs, to position screens,\n\
    change resolution (mode setting), etc.. You should put all your options into \n\
    a single invocation of kscreen-doctor, so they can all be applied at once.\n\
    \n\
    Usage examples:\n\
    \n\
    \x20  Show output information:\n\
    \x20  $ kscreen-doctor -o\n\
    \x20  Output: 1 eDP-1 enabled connected Panel Modes: Modes: 1:800x600@60 [...] Geometry: 0,0 1280x800\n\
    \x20  Output: 70 HDMI-2 enabled connected  HDMI Modes: 1:800x600@60 [...] Geometry: 1280,0 1920x1080\n\
    \n\
    \x20  Disable the hdmi output, enable the laptop panel and set it to a specific mode\n\
    \x20  $ kscreen-doctor output.HDMI-2.disable output.eDP-1.mode.1 output.eDP-1.enable\n\
    \n\
    \x20  Position the hdmi monitor on the right of the laptop panel\n\
    \x20  $ kscreen-doctor output.HDMI-2.position.1280,0 output.eDP-1.position.0,0\n\
    \n\
    \x20  Set resolution mode\n\
    \x20  $ kscreen-doctor output.HDMI-2.mode.1920x1080@60 \n\
    \n\
    \x20  Set scale (note: fractional scaling is only supported on wayland)\n\
    \x20  $ kscreen-doctor output.HDMI-2.scale.2 \n\
    \n\
    \x20  Set rotation (possible values: none, left, right, inverted, flipped, flipped90, flipped180, flipped270)\n\
    \x20  $ kscreen-doctor output.HDMI-2.rotation.left \n\
    \n\
    \x20  Set HDR mode (possible values: enable, disable)\n\
    \x20  $ kscreen-doctor output.HDMI-2.hdr.enable\n\
    \n\
    \x20  Set SDR brightness (possible values: 100-1000)\n\
    \x20  $ kscreen-doctor output.HDMI-2.sdr-brightness.300\n\
    \n\
    \x20  Toggle HDR and wide color gamut for the current active display\n\
    \x20  $ kscreen-doctor output.activeOutput.hdrAndWcg.toggle\n\
    \n\
    \x20  Set brightness on non HDR screens (possible values: 0-100)\n\
    \x20  $ kscreen-doctor output.HDMI-2.brightness.10\n\
    \n\
    \x20  Set wide color gamut mode (possible values: enable, disable)\n\
    \x20  $ kscreen-doctor output.HDMI-2.wcg.enable\n\
    \n\
    \x20  Set ICC profile path for SDR mode\n\
    \x20  $ kscreen-doctor output.HDMI-2.iccprofile.\"/path/to/profile.icc\"\n\
    \n\
    \x20  Set color profile source for SDR mode (possible values: sRGB, ICC, EDID)\n\
    \x20  $ kscreen-doctor output.HDMI-2.colorProfileSource.ICC\n\
    \n\
    \x20  Set ICC profile path for HDR mode\n\
    \x20  $ kscreen-doctor output.HDMI-2.hdrIccProfile.\"/path/to/profile.icc\"\n\
    \n\
    \x20  Set color profile source for HDR mode (possible values: ICC, EDID)\n\
    \x20  $ kscreen-doctor output.HDMI-2.hdrColorProfileSource.ICC\n\
    \n\
    \x20  Show dpms information:\n\
    \x20  $ kscreen-doctor --dpms show\n\
    \n\
    \x20  Set dpms mode: (possible values: on, off)\n\
    \x20  $ kscreen-doctor --dpms on\n\
    \x20  Add a custom mode: (arguments: width,height,refresh rate in mHz,blanking 'reduced' or 'full')\n\
    \x20  $ kscreen-doctor output.1.addCustomMode.1920.1080.75000.full\n\
    \x20  Remove a custom mode: (arguments: index in the custom mode list)\n\
    \x20  $ kscreen-doctor output.1.removeCustomMode.0\n\
    \n\
    \x20  Set an output to mirror another output (possible values: another output's name, or none)\n\
    \x20  $ kscreen-doctor output.HDMI-2.mirror.eDP-1\n\
    \x20  $ kscreen-doctor output.HDMI-2.mirror.none";
const SYNTAX: &str = "\
    Specific output settings are separated by spaces, each setting is in the form of\n\
    output.<name>.<setting>[.<value>]\n\
    For example:\n\
    $ kscreen-doctor output.HDMI-2.enable \\ \n\
    \x20               output.eDP-1.mode.4 \\ \n\
    \x20               output.eDP-1.position.1280,0\n\
    Multiple settings are passed in order to have kscreen-doctor apply these settings in one go.\n";

pub const TOOL: Tool = Tool {
    about: ABOUT,
    options: &[
        HELP, HELP_ALL, flag(&["j", "json"], "Show configuration in JSON format"), flag(&["o", "outputs"], "Show outputs"),
        with(&["d", "dpms"], "Display power management (wayland only)", "off"),
    ],
    words: &[["config", SYNTAX, "[output.<name>.<setting> output.<name>.setting [...]]"]],
    has_window: true,
    ..Tool::NONE
};

const KWIN: &str = "org.kde.KWin";
/// As long as Qt waits
const PATIENCE: Duration = Duration::from_secs(25);

fn bus() -> Result<Connection, Error> { Builder::session()?.method_timeout(PATIENCE).build() }

/// The output where somebody is working
fn active() -> Result<String, String> {
    let wrong = |error: Error| {
        let (name, text) = match error {
            Error::MethodError(name, text, _) => (name.to_string(), text.unwrap_or_default()),
            other => ("org.freedesktop.DBus.Error.Failed".into(), other.to_string()),
        };
        format!("DBus error from KWin: {} {}", quoted(&name), quoted(&text))
    };
    let answer = bus().and_then(|bus| bus.call_method(Some(KWIN), "/KWin", Some(KWIN), "activeOutputName", &())).map_err(wrong)?;
    answer.body().deserialize().map_err(|_| "activeOutputName returned no arguments".into())
}

/// Whether the computer can be a tablet, and whether it is one now
pub fn tablet() -> [bool; 2] {
    let Ok(bus) = bus() else { return [false; 2] };
    ["tabletModeAvailable", "tabletMode"].map(|name| {
        let answer = bus.call_method(Some(KWIN), "/org/kde/KWin", Some("org.freedesktop.DBus.Properties"), "Get", &("org.kde.KWin.TabletModeManager", name));
        answer.ok().and_then(|a| a.body().deserialize::<OwnedValue>().ok()).and_then(|v| bool::try_from(v).ok()).unwrap_or_default()
    })
}

pub fn run(given: &Given) -> End {
    let mut end = End::code(0);
    if let Err(e) = work(given, &mut end) {
        end.complaint += &format!("{e:#}\n");
        end.code = 1;
    }
    end
}

fn work(given: &Given, end: &mut End) -> Result<()> {
    let [json, outputs] = ["json", "outputs"].map(|o| given.has(o));
    if json || outputs || !given.words.is_empty() {
        return configure(given, [json, outputs], end);
    }
    given.value("dpms").map_or(Ok(()), |what| light(what, end))
}

fn configure(given: &Given, [json, outputs]: [bool; 2], end: &mut End) -> Result<()> {
    let mut compositor = Compositor::open()?;
    let old = compositor.config()?;
    if json {
        end.text.extend(json::text(&old, tablet()).bytes());
    }
    if outputs {
        end.text.extend(show::text(&old).bytes());
    }
    let mut new = old.clone();
    let mut orders = Orders { config: &mut new, active: &active, text: String::new(), complaint: String::new(), is_changed: false };
    let is_right = orders.follow(&given.words).is_ok();
    let is_changed = orders.is_changed;
    end.text.extend(orders.text.bytes());
    end.complaint += &orders.complaint;
    // Whoever wants to see the screens only sees them, also with KDE's.
    if !is_right || !is_changed || json || outputs {
        return Ok(());
    }
    new.settle_priorities();
    match compositor.change(&old, &new)? {
        Answer::Done | Answer::Nothing => {}
        Answer::Gone(id) => end.complaint += &format!("kscreen.kwayland: Cannot find output with id {id}\n"),
        // KDE's keeps this one a secret.
        Answer::Refused(reason) if reason.is_empty() => end.text.extend(b"applying config failed! The compositor doesn't say why.\n"),
        Answer::Refused(reason) => end.text.extend(format!("applying config failed! {reason}\n").bytes()),
    }
    Ok(())
}

/// Dark or not. KDE's never ends where this complains.
fn light(what: &str, end: &mut End) -> Result<()> {
    let new = match what {
        "show" => None,
        "on" | "off" => Some(what == "on"),
        _ => {
            *end = End::complains(format!("--dpms argument not understood ({what})"), 1);
            return Ok(());
        }
    };
    let Some(all) = Compositor::open()?.light(new)? else {
        *end = End::complains("DPMS not supported in this system", 1);
        return Ok(());
    };
    if new.is_none() {
        let line = |(name, mode): (String, u32)| format!("dpms mode for screen {name}: {}\n", if mode == 0 { "on" } else { "off" });
        end.text.extend(all.into_iter().map(line).collect::<String>().bytes());
    }
    Ok(())
}
