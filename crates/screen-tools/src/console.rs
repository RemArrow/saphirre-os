// SPDX-FileCopyrightText: 2012 Alejandro Fiestas Olivares <afiestas@kde.org>
// SPDX-FileCopyrightText: 2012 Daniel Nicoletti <dantti12@gmail.com>
// SPDX-FileCopyrightText: 2012-2014 Daniel Vrátil <dvratil@redhat.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kscreen-console`: what somebody needs to know who looks for a mistake. It has the words of KDE's, which are made for
//! developers, and like there, everything is on the usual output, also complaints.
use crate::compositor::Compositor;
use crate::doctor::tablet;
use crate::json;
use crate::numbers::{quoted, short};
use crate::screens::{Config, Output};
use anyhow::Result;
use md5::{Digest, Md5};
use saphirre_kde::options::{End, Given, HELP, HELP_ALL, Tool};
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::Instant;

pub const TOOL: Tool = Tool {
    about: "KScreen Console is a CLI tool to query KScreen status\n\n\
        Commands:\n\
        \x20 bug             Show information needed for a bug report\n\
        \x20 config          Show KScreen config files\n\
        \x20 outputs         Show output information\n\
        \x20 monitor         Monitor for changes\n\
        \x20 json            Show current KScreen config",
    options: &[HELP, HELP_ALL],
    words: &[["command", "Command to execute", "bug|config|outputs|monitor|json"], ["[args...]", "Arguments for the specified command", "[args...]"]],
    has_window: true,
    ..Tool::NONE
};

const MAKERS: &str = "/usr/share/hwdata/pnp.ids";

/// What a screen says about itself
struct Label {
    maker: Option<String>,
    name: Option<String>,
    serial: Option<String>,
    model: Option<String>,
    hash: String,
    /// In centimetres
    size: (u8, u8),
    gamma: f64,
    /// Red, green, blue and white
    colors: [(f64, f64); 4],
}

/// One space between words, and a sign for what can't be seen
fn plain(bytes: &[u8]) -> Option<String> {
    let text: String = bytes.iter().map(|b| char::from(*b)).collect();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(text.chars().map(|c| if c.is_control() || c == '\u{ad}' { '-' } else { c }).collect()).filter(|t: &String| !t.is_empty())
}

/// Three letters stand for the maker.
fn maker(all: &str, letters: &[u8]) -> Option<String> {
    let line = all.lines().find(|l| l.as_bytes().starts_with(letters))?;
    let [_, name] = line.split('\t').collect::<Vec<_>>()[..] else { return None };
    Some(name.split_whitespace().collect::<Vec<_>>().join(" "))
}

impl Label {
    fn read(data: &[u8], makers: &str) -> Option<Self> {
        if data.len() < 128 || data[..2] != [0, 0xff] {
            return None;
        }
        let letter = |bits: u8| (b'A' + bits).wrapping_sub(1);
        let letters = [letter(data[8] >> 2 & 31), letter((data[8] & 3) << 3 | data[9] >> 5), letter(data[9] & 31)];
        let number = u32::from_le_bytes([data[12], data[13], data[14], data[15]]);
        // Ten bits each. KDE's forgets the lowest two of the second one, and so do we.
        let color = |at: usize, low: [u8; 2]| (f64::from(u16::from(data[at]) << 2 | u16::from(low[0] & 3)) / 1024., f64::from(u16::from(data[at + 1]) << 2 | u16::from(low[1] & 3)) / 1024.);
        let colors = [color(27, [data[25] >> 6, 0]), color(29, [data[25] >> 2, data[25]]), color(31, [data[26] >> 6, data[26] >> 4]), color(33, [data[26] >> 2, data[26]])];
        let gamma = |n: u8| f64::from(n) / 100. + 1.;
        let mut label = Self {
            maker: maker(makers, &letters), name: None, serial: (number > 0).then(|| number.to_string()), model: None, hash: Md5::digest(data).iter().map(|b| format!("{b:02x}")).collect(),
            size: if data[21] == 0 || data[22] == 0 { (0, 0) } else { (data[21], data[22]) }, gamma: if data[23] == 0xff { 1. } else { gamma(data[23]) }, colors,
        };
        for block in data[54..126].as_chunks::<18>().0.iter().filter(|b| b[0] == 0 && b[2] == 0) {
            let text = plain(&block[5..]);
            match block[3] {
                0xfc => label.name = text.or(label.name),
                0xff => label.serial = text.or(label.serial),
                0xfe => label.model = text.or(label.model),
                0xfb if block[12] != 0xff || block[17] != 0xff => label.gamma = gamma(block[12]),
                _ => {}
            }
        }
        Some(label)
    }

    fn text(&self) -> String {
        let word = |w: &Option<String>| quoted(w.as_deref().unwrap_or_default());
        let parts: Vec<_> = [&self.maker, &self.name, &self.serial].into_iter().flatten().map(|p| format!("-{p}")).collect();
        let id = format!("xrandr{}", if parts.is_empty() { "-unknown".into() } else { parts.concat() });
        let mut out = format!("\tDevice ID:  {}\n\tName:  {}\n\tVendor:  {}\n\tSerial:  {}\n", quoted(&id), word(&self.name), word(&self.maker), word(&self.serial));
        out += &format!("\tEISA ID:  {}\n\tHash:  {}\n\tWidth:  {}\n\tHeight:  {}\n\tGamma:  {}\n", word(&self.model), quoted(&self.hash), self.size.0, self.size.1, short(self.gamma));
        for (name, (x, y)) in ["Red", "Green", "Blue", "White"].iter().zip(self.colors) {
            out += &format!("\t{name}:  QQuaternion(scalar:1, vector:({}, {}, 0))\n", short(x), short(y));
        }
        out
    }
}

fn size((width, height): (i32, i32)) -> String { format!("QSize({width}, {height})") }

fn turn(output: &Output) -> &'static str { ["None", "Left", "Inverted", "Right", "Flipped", "Flipped90", "Flipped180", "Flipped270"][output.turn as usize & 7] }

fn kind(output: &Output) -> &'static str {
    match output.kind().1 {
        "Panel" => "Panel (Laptop)",
        "DVII" => "DVI-I",
        "DVIA" => "DVI-A",
        "DVID" => "DVI-D",
        "TVComposite" => "TV-Composite",
        "TVSVideo" => "TV-SVideo",
        "TVComponent" => "TV-Component",
        "TVSCART" => "TV-SCART",
        "TVC4" => "TV-C4",
        other => other,
    }
}

fn text(config: &Config, makers: &str) -> String {
    let mut out = format!("Screen:\n\tmaxSize: QSize(64000, 64000)\n\tminSize: QSize(0, 0)\n\tcurrentSize: {}\n", size(config.size));
    for o in &config.outputs {
        out += &format!("\n-----------------------------------------------------\n\nId:  {}\nName:  {}\nType:  {}\nConnected:  true\nEnabled:  {}\n", o.id, quoted(&o.name), quoted(kind(o)), o.is_on());
        out += &format!("Priority:  {}\nRotation:  KScreen::Output::{}\nPos:  QPoint({},{})\nMMSize:  {}\nFollowPreferredMode:  false\n", o.priority, turn(o), o.position.0, o.position.1, size(o.size));
        if o.mode().is_some() {
            out += &format!("Size:  {}\n", size(o.pixels()));
        }
        let number = |n: Option<u32>| quoted(&n.map(|n| n.to_string()).unwrap_or_default());
        let preferred: Vec<_> = o.modes.iter().filter(|m| m.is_preferred).map(|m| number(Some(m.number))).collect();
        out += &format!("Scale:  {}\nClones:  None\nMode:  {}\n", short(o.scale), number(o.mode().map(|m| m.number)));
        out += &format!("Preferred Mode:  {}\nPreferred modes:  QList({})\nModes: \n", number(o.preferred_mode().map(|m| m.number)), preferred.join(", "));
        for m in o.sorted_modes() {
            out += &format!("\t {}    {}   {}   {}\n", number(Some(m.number)), quoted(&m.name()), size(m.timing.size), short(m.timing.refresh.into()));
        }
        out += &format!("EDID Info: \n{}", Label::read(&o.label, makers).map_or_else(|| "\tUnavailable\n".into(), |l| l.text()));
    }
    out
}

/// What the compositor remembers about screens
fn memory() -> String {
    let folder = env::var_os("XDG_CONFIG_HOME").filter(|f| !f.is_empty()).map_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config"), PathBuf::from);
    let file = folder.join("kwinoutputconfig.json");
    match fs::read(&file) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned() + "\n",
        Err(e) => {
            let reason = if e.kind() == io::ErrorKind::NotFound { "No such file or directory".into() } else { e.to_string() };
            format!("Failed to open {} {}\n", quoted(&file.to_string_lossy()), quoted(&reason))
        }
    }
}

fn say(text: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(text.as_bytes())?;
    out.flush()
}

pub fn run(given: &Given) -> End {
    // Nobody may be there to read it.
    let Err(e) = work(given.words.first().map_or("", |w| w)) else { return End::code(0) };
    if e.downcast_ref::<io::Error>().is_none() {
        let _ = say(&format!("{e:#}\n"));
    }
    End::code(1)
}

fn work(command: &str) -> Result<()> {
    say("START: Requesting Config\n")?;
    let start = Instant::now();
    let mut compositor = Compositor::open()?;
    let config = compositor.config()?;
    say(&format!("Received config. Took {} milliseconds\n", start.elapsed().as_millis()))?;
    let makers = String::from_utf8_lossy(&fs::read(MAKERS).unwrap_or_default()).into_owned();
    match command {
        "" => {
            say(&text(&config, &makers))?;
            compositor.follow(|new| Ok(say(&(priorities(new) + &text(new, &makers)))?))
        }
        "monitor" => {
            say(&format!("Remember to enable KSRandR or KSRandR11 in kdebugdialog\n{}", text(&config, &makers)))?;
            compositor.follow(|new| Ok(say(&priorities(new))?))
        }
        "outputs" => Ok(say(&text(&config, &makers))?),
        "config" => Ok(say(&memory())?),
        "bug" => {
            let line = |name: &str| format!("\n========================{name:=<42}\n");
            Ok(say(&(line("Outputs") + &text(&config, &makers) + &line("Configurations") + &memory()))?)
        }
        "json" => Ok(say(&json::text(&config, tablet()))?),
        _ => Ok(()),
    }
}

/// Comes with every change, and is the only thing that `monitor` says about it
fn priorities(config: &Config) -> String {
    let one = |o: &Output| {
        let mode = quoted(&o.mode().map(|m| m.number.to_string()).unwrap_or_default());
        let state = if o.is_on() { "enabled" } else { "disabled" };
        let place = format!("pos: QPoint({},{}), res: {}, modeId: {mode}, scale: {}", o.position.0, o.position.1, size(o.pixels()), short(o.scale));
        format!("({}, KScreen::Output({}, {}, connected {state} priority {}, {place}, clone: no, rotation: KScreen::Output::{}, followPreferredMode: false))", o.id, o.id, quoted(&o.name), o.priority, turn(o))
    };
    format!("Priorities changed: QMap({})\n", config.outputs.iter().map(one).collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        let mut data = vec![0; 128];
        data[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
        // DEL, and a number for those without a serial number in letters
        data[8..16].copy_from_slice(&[0x10, 0xac, 1, 2, 5, 1, 0, 0]);
        data[21..35].copy_from_slice(&[60, 34, 120, 0, 0b1101_1011, 0b0110_1100, 0xa3, 0x54, 0x4c, 0x99, 0x26, 0x0f, 0x50, 0x54]);
        data[54..59].copy_from_slice(&[0, 0, 0, 0xfc, 0]);
        data[59..72].copy_from_slice(b"DELL  U27\x01\n  ");
        let label = Label::read(&data, "DEC\tDigital\nDEL\tDell  Inc.\n").unwrap();
        assert_eq!((label.maker.as_deref(), label.name.as_deref(), label.serial.as_deref(), label.size), (Some("Dell Inc."), Some("DELL U27-"), Some("261"), (60, 34)));
        assert_eq!((label.gamma, label.colors[0], label.colors[1]), (2.2, (655. / 1024., 336. / 1024.), (306. / 1024., 615. / 1024.)));
        assert!(label.text().starts_with("\tDevice ID:  \"xrandr-Dell Inc.-DELL U27--261\"\n"), "{}", label.text());
        assert!(Label::read(&data[..127], "").is_none());
    }
}
