// SPDX-FileCopyrightText: 2016 Red Hat Inc
// SPDX-FileCopyrightText: 2016 Jan Grulich <jgrulich@redhat.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: LGPL-2.0-or-later AND GPL-3.0-or-later

//! A picture of the screen, or the colour of one point on it. A sandbox keeps programs from asking the compositor
//! themselves.
use crate::questions::{Answer, CANCELLED, DONE, Questions, Who};
use crate::values::{Options, address, flag};
use anyhow::{Context, Result, bail, ensure};
use jiff::Zoned;
use saphirre_kde::config;
use saphirre_kde::service::Place;
use saphirre_kde::text::fill;
use saphirre_portal::{Ask, Shot, What, camera};
use std::collections::HashMap;
use std::fs::{self, File};
use std::env;
use std::io::{ErrorKind, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use zbus::zvariant::{OwnedObjectPath, Structure, Value};

const PICKER: Place = ["org.kde.KWin", "/ColorPicker", "org.kde.kwin.ColorPicker"];
const LONGEST_DELAY: u64 = 60;

type Call = (OwnedObjectPath, String, String, Options);

/// The person's folder for pictures, as xdg-user-dirs says
fn folder(known: &str, home: &Path) -> PathBuf {
    let found = known.lines().rev().find_map(|l| l.trim().strip_prefix("XDG_PICTURES_DIR=")).map(|v| v.trim().trim_matches('"'));
    match found.map(|v| (v.strip_prefix("$HOME"), v)) {
        Some((Some(inside), _)) => home.join(inside.trim_start_matches('/')),
        Some((None, whole)) if whole.starts_with('/') => whole.into(),
        _ => home.join("Pictures"),
    }
}

/// Never over another file, also if there are two in a second. Says where it is.
fn save(content: &[u8], folder: &Path, name: &str) -> Result<PathBuf> {
    fs::create_dir_all(folder)?;
    for number in 1.. {
        let file = folder.join(if number == 1 { format!("{name}.png") } else { format!("{name}_{number}.png") });
        match File::create_new(&file) {
            Ok(mut open) => {
                if let Err(e) = open.write_all(content) {
                    let _ = fs::remove_file(&file);
                    return Err(e.into());
                }
                return Ok(file);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists && number < 1000 => {}
            Err(e) => return Err(e).with_context(|| file.display().to_string()),
        }
    }
    bail!("too many pictures")
}

async fn keep(content: Vec<u8>) -> Result<Answer> {
    let file = blocking::unblock(move || {
        let known = fs::read_to_string(config::user_folder().join("user-dirs.dirs")).unwrap_or_default();
        let name = Zoned::now().strftime("Screenshot_%Y%m%d_%H%M%S").to_string();
        save(&content, &folder(&known, &env::home_dir().context("no home")?), &name)
    }).await?;
    Ok((DONE, HashMap::from([("uri", Value::from(address(file.as_os_str().as_bytes())))])))
}

/// Where our window puts its pictures, until nobody asks any more. Programs in a sandbox can't see what is in there.
struct Tray(PathBuf);

impl Tray {
    fn new() -> Result<Self> { Self::below(Path::new(&env::var_os("XDG_RUNTIME_DIR").context("no folder for this session")?)) }

    fn below(base: &Path) -> Result<Self> {
        // A portal that has crashed couldn't take its pictures away. They are in memory.
        for old in fs::read_dir(base)?.flatten() {
            let owner = old.file_name().to_str().and_then(|n| n.strip_prefix("saphirre-portal-")?.split_once('-')?.0.parse::<u32>().ok());
            if owner.is_some_and(|id| !Path::new(&format!("/proc/{id}")).exists()) {
                let _ = fs::remove_dir_all(old.path());
            }
        }
        for number in 0..1000 {
            let folder = base.join(format!("saphirre-portal-{}-{number}", std::process::id()));
            match fs::DirBuilder::new().mode(0o700).create(&folder) {
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                other => return other.map(|()| Self(folder)).map_err(Into::into),
            }
        }
        bail!("no place for pictures")
    }
}

impl Drop for Tray {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

pub async fn ask(questions: Questions, (_, id, parent, options): Call) -> Result<Answer> {
    if flag(&options, "interactive") != Some(true) {
        // The front half has asked already, or knows the answer from before.
        return keep(camera::take(questions.bus(), 0, true, false).await?).await;
    }
    let (who, tray) = (Who::find(&id).await, Tray::new()?);
    let word = |context, text| who.words.get(context, text);
    let seconds = |n| fill(&who.words.count("", "%1 second", "%1 seconds", n), &[&n.to_string()]);
    let shot = Shot {
        mode: word("", "Capture Mode"),
        area: word("", "Area:"),
        areas: ["Full Screen", "Current Screen", "Active Window"].map(|t| word("", t)).into(),
        delay: word("", "Delay:"),
        delays: (0..=LONGEST_DELAY).map(seconds).collect(),
        content: word("", "Content Options"),
        pointer: word("@option:check Refers to the on-screen 'mouse pointer'", "Include pointer"),
        borders: word("", "Include window borders"),
        take: word("@action:button", "Take Screenshot"),
        folder: tray.0.to_string_lossy().into(),
    };
    let ask = Ask {
        title: word("@title:window", "Screenshot Requested"),
        text: who.question(["@info %1 is the name of an application", "Allow %1 to take a screenshot?"], ["@info", "Allow an unidentifiable application to take a screenshot?"]),
        icon: "preferences-system-windows-effect-screenshot".into(),
        yes: word("@action:button Allow the application to use the screenshot", "Allow"),
        no: word("@action:button Deny the application's request to take a screenshot", "Deny"),
        what: What::Shot(shot),
        ..who.ask(parent, &options)
    };
    let reply = questions.ask(ask).await?;
    if !reply.yes {
        return Ok((CANCELLED, HashMap::new()));
    }
    // What people have seen is what they give away.
    ensure!(!reply.picture.is_empty() && !reply.picture.contains('/'), "a yes without a picture");
    let content = fs::read(tray.0.join(reply.picture))?;
    keep(content).await
}

/// As Qt has it: the compositor sends 8 bits for each, and Qt keeps 16.
fn part(color: u32, shift: u32) -> f64 { f64::from((color >> shift & 0xff) as f32 * 257. / 65535.) }

pub async fn pick(questions: Questions, _: Call) -> Result<Answer> {
    let [service, path, interface] = PICKER;
    // As long as it takes: a person has to click somewhere.
    let color = match questions.bus().call_method(Some(service), path, Some(interface), "pick", &()).await {
        Ok(reply) => {
            let body = reply.body();
            let color: Structure = body.deserialize()?;
            match color.fields() {
                [Value::U32(c)] => *c,
                [Value::Structure(c)] if let [Value::U32(c)] = c.fields() => *c,
                _ => bail!("a colour of an unknown kind"),
            }
        }
        // Also if somebody doesn't want to.
        Err(_) => return Ok((CANCELLED, HashMap::new())),
    };
    Ok((DONE, HashMap::from([("color", Value::from((part(color, 16), part(color, 8), part(color, 0))))])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        let folder_of = |known: &str| folder(known, Path::new("/home/ada"));
        assert_eq!(folder_of("# a\nXDG_PICTURES_DIR=\"$HOME/Bilder\"\n"), Path::new("/home/ada/Bilder"));
        assert_eq!(folder_of("XDG_PICTURES_DIR=\"/data/a b\""), Path::new("/data/a b"));
        assert_eq!([folder_of(""), folder_of("XDG_PICTURES_DIR=\"nonsense\"")], [Path::new("/home/ada/Pictures"); 2]);
        let place = env::temp_dir().join(format!("portal-pictures-{}", std::process::id()));
        let names = [1, 2, 3].map(|n: u8| save(&[n], &place.join("new"), "a").unwrap());
        assert_eq!(names.each_ref().map(|n| n.file_name().unwrap().to_str().unwrap().to_owned()), ["a.png", "a_2.png", "a_3.png"]);
        assert_eq!(names.map(|n| fs::read(n).unwrap()), [[1], [2], [3]]);
        fs::remove_dir_all(place).unwrap();
    }

    #[test]
    fn trays() {
        let base = env::temp_dir().join(format!("portal-trays-{}", std::process::id()));
        // This number is too high for a process.
        for left in ["saphirre-portal-99999999-0/a", "saphirre-portal-1-0", "saphirre-portal-x-0", "saphirre-portal", "other"] {
            fs::create_dir_all(base.join(left)).unwrap();
        }
        let trays = [(); 2].map(|()| Tray::below(&base).unwrap());
        assert!(trays[0].0 != trays[1].0 && trays.iter().all(|t| t.0.is_dir()));
        let left = || fs::read_dir(&base).unwrap().count();
        assert!(left() == 6 && !base.join("saphirre-portal-99999999-0").exists());
        drop(trays);
        assert_eq!(left(), 4);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn colors() {
        assert_eq!([part(0xff_ff00, 16), part(0xff_ff00, 0)], [1., 0.]);
        assert_eq!(part(0x80, 0), f64::from(0x8080 as f32 / 65535.));
    }
}
