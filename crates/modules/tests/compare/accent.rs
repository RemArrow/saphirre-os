// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Accent colours in random colour schemes: afterwards, the settings have to be the same.
use super::*;

const COLORS: [&str; 12] = [
    "BackgroundNormal", "BackgroundAlternate", "ForegroundNormal", "ForegroundInactive", "ForegroundActive", "ForegroundLink",
    "ForegroundVisited", "ForegroundNegative", "ForegroundNeutral", "ForegroundPositive", "DecorationFocus", "DecorationHover",
];
const OURS: [&str; 5] = ["BreezeLight", "BreezeDark", "BreezeClassic", "rice-saphirre", "rice-onyx"];

/// KDE's also names the colours of inactive windows here if the scheme isn't tinted, but never those of active ones.
fn is_odd(group: &str) -> bool { group.starts_with("Colors:") && group.ends_with("\u{1d}Inactive") }

struct Compositor(Log);

#[interface(name = "org.kde.KWin.BlendChanges")]
impl Compositor {
    #[zbus(name = "start")]
    fn start(&self, time: i32) { self.0.lock().expect("log").push(format!("fades for {time}")); }
}

struct Side {
    world: World,
    bus: Connection,
    log: Log,
    _compositor: Connection,
}

impl Side {
    fn new(program: &str) -> Result<Self> {
        let mut world = world(program)?;
        world.variables.push(("XDG_DATA_HOME".into(), world.folder.join("home/.local/share").to_string_lossy().into()));
        fs::create_dir_all(world.folder.join("home/.local/share/color-schemes"))?;
        let bus = begin(&mut world, program)?;
        let rule = MatchRule::builder().msg_type(zbus::message::Type::Signal).build();
        let log = listen(&bus, rule, |m| {
            let header = m.header();
            let what = format!("{:?} {:?}", header.path().map(|p| p.to_string()), header.member().map(|m| m.to_string()));
            match header.interface().map(|i| i.as_str()) {
                Some("org.kde.kconfig.notify") => {
                    let all: HashMap<String, Vec<Vec<u8>>> = m.body().deserialize().unwrap_or_default();
                    let all: BTreeMap<_, _> = all.into_iter().filter(|(group, _)| !is_odd(group)).map(|(k, v)| (k, v.into_iter().map(|k| String::from_utf8_lossy(&k).into_owned()).collect::<std::collections::BTreeSet<_>>())).collect();
                    format!("{what} {all:?}")
                }
                Some("org.kde.KGlobalSettings") => format!("{what} {:?}", m.body().deserialize::<(i32, i32)>()),
                _ => String::new(),
            }
        })?;
        let compositor = connection::Builder::address(&*world.session.address)?.name("org.kde.KWin")?.serve_at("/org/kde/KWin/BlendChanges", Compositor(log.clone()))?.build()?;
        Ok(Self { world, bus, log, _compositor: compositor })
    }

    /// The settings and what everybody hears about them
    fn take(&self, color: u32, scheme: &str, settings: &str) -> Result<(BTreeMap<String, String>, Vec<String>)> {
        self.world.write("home/.local/share/color-schemes/Random.colors", scheme)?;
        self.world.write("config/kdeglobals", settings)?;
        self.log.lock().expect("log").clear();
        let name = "org.kde.plasmashell.accentColor";
        self.bus.call_method(Some(name), "/AccentColor", Some(name), "setAccentColor", &color)?;
        // At the start, both also bring the settings of other programs up to date.
        let is_about_us = |l: &&String| !l.is_empty() && (!l.contains("ConfigChanged") || l.contains("/kdeglobals"));
        let heard = settled(|| Ok(self.log.lock().expect("log").iter().filter(is_about_us).cloned().collect::<Vec<_>>()), None)?;
        let (mut group, mut all) = (String::new(), BTreeMap::new());
        for line in self.world.read("config/kdeglobals").unwrap_or_default().lines().filter(|l| !l.is_empty()) {
            if line.starts_with('[') {
                group = line.into();
            } else {
                let (key, value) = line.split_once('=').unwrap_or((line, "nothing"));
                all.insert(format!("{group} {key}"), value.into());
            }
        }
        Ok((all, heard))
    }
}

fn color(random: &mut Random) -> String { [0; 3].map(|_| random.below(256).to_string()).join(",") }

fn scheme(random: &mut Random) -> String {
    let mut text = String::from("[General]\nName=Random\n");
    if random.below(3) == 0 {
        text += &format!("{}={}\n", random.one(&["TitlebarIsAccentColored", "accentActiveTitlebar"]), random.below(4) > 0);
    }
    if random.below(3) == 0 {
        text += &format!("TintFactor={}\n", random.one(&["0", "0.15", "0.5", "1", "0.73"]));
    }
    for set in ["View", "Window", "Button", "Selection", "Tooltip", "Complementary", "Header"] {
        for inactive in ["", "[Inactive]"] {
            if random.below(10) < if inactive.is_empty() { 1 } else { 6 } {
                continue;
            }
            text += &format!("\n[Colors:{set}]{inactive}\n");
            for key in COLORS {
                if random.below(12) > 0 {
                    text += &format!("{key}={}\n", color(random));
                }
            }
        }
    }
    for state in ["Inactive", "Disabled"] {
        if random.below(3) > 0 {
            text += &format!("\n[ColorEffects:{state}]\nColor={}\n", color(random));
            for (key, values) in [("Enable", ["true", "true", "false", ""]), ("ChangeSelectionColor", ["true", "false", "", ""]), ("IntensityEffect", ["0", "1", "2", "3"]), ("ColorEffect", ["0", "1", "2", "3"]),
                ("ContrastEffect", ["0", "1", "2", ""]), ("IntensityAmount", ["0", "0.1", "-0.3", "0.5"]), ("ColorAmount", ["0", "0.2", "-0.9", "0.7"]), ("ContrastAmount", ["0", "0.25", "0.65", "1"])] {
                let value = random.one(&values);
                if !value.is_empty() && random.below(6) > 0 {
                    text += &format!("{key}={value}\n");
                }
            }
        }
    }
    if random.below(2) == 0 {
        text += "\n[WM]\n";
        for key in ["activeBackground", "activeForeground", "inactiveBackground", "inactiveForeground", "activeBlend", "inactiveBlend"] {
            if random.below(4) > 0 {
                text += &format!("{key}={}\n", color(random));
            }
        }
    }
    if random.below(2) == 0 {
        text += &format!("\n[KDE]\ncontrast={}\nframeContrast={}\n", random.below(11), random.one(&["0.2", "0.35", "1"]));
    }
    text
}

fn settings(random: &mut Random) -> String {
    let name = if random.below(4) == 0 { random.one(&OURS) } else { "Random" };
    let wanted = random.one(&["accentColorFromWallpaper=true\n"; 12].iter().copied().chain(["accentColorFromWallpaper=false\n", ""]).collect::<Vec<_>>());
    let mut text = format!("[General]\nColorScheme={name}\n{wanted}TerminalApplication=konsole\n");
    if random.below(2) == 0 {
        text += &format!("AccentColor={}\n", color(random));
    }
    text += "\n[KDE]\nSingleClick=true\n";
    if random.below(2) == 0 {
        text += &format!("contrast=4\n\n[Colors:Header]\nBackgroundNormal={}\nOdd=1\n\n[Colors:Header][Inactive]\nBackgroundNormal={}\n", color(random), color(random));
    }
    text
}

#[test]
#[ignore = "needs KDE's program"]
fn same_accents() -> Result<()> {
    let one = |seed: u64| -> Result<usize> {
        let mut random = Random(seed);
        let sides = [Side::new(PROGRAMS[0])?, Side::new(PROGRAMS[1])?];
        let name = "org.kde.plasmashell.accentColor";
        ensure!(interface(&sides[0].bus, name, "/AccentColor")? == interface(&sides[1].bus, name, "/AccentColor")?);
        let mut changed = 0;
        for i in 0..40 {
            let (scheme, settings) = (scheme(&mut random), settings(&mut random));
            let wanted = match random.below(12) {
                0 => 0,
                1 => random.below(1 << 32) as u32,
                _ => 0xff00_0000 | random.below(1 << 24) as u32,
            };
            let [mut theirs, mut ours] = [sides[0].take(wanted, &scheme, &settings)?, sides[1].take(wanted, &scheme, &settings)?];
            if wanted == 0 && scheme.contains("TintFactor") {
                // Without an accent colour, KDE's makes the colours of inactive windows greyer, and only those.
                for side in [&mut theirs, &mut ours] {
                    side.0.retain(|key, _| !key.contains("][Inactive]"));
                }
            }
            changed += usize::from(!theirs.1.is_empty());
            if theirs != ours {
                let keys: std::collections::BTreeSet<_> = theirs.0.keys().chain(ours.0.keys()).collect();
                let odd: Vec<_> = keys.into_iter().filter(|k| theirs.0.get(*k) != ours.0.get(*k)).map(|k| format!("{k}: {:?} {:?}", theirs.0.get(k), ours.0.get(k))).collect();
                anyhow::bail!("seed {seed}, step {i}, {wanted:x}: {odd:#?}\n{:#?}\n{:#?}\n{settings}\n{scheme}\n{}", theirs.1, ours.1, sides[1].world.read("log").unwrap_or_default());
            }
        }
        Ok(changed)
    };
    let results: Vec<_> = thread::scope(|s| (1..=6).map(|seed| s.spawn(move || one(seed))).collect::<Vec<_>>().into_iter().map(|t| t.join().expect("side")).collect());
    let mut changed = 0;
    for r in results {
        changed += r?;
    }
    println!("240 accent colours, {changed} of them wanted, 0 differ");
    Ok(())
}
