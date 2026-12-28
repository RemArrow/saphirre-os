// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our settings files next to KDE's kreadconfig6 and kwriteconfig6. Only for tests/services/compare.sh.
//! Different on purpose:
//! - A group that the system locks is not locked in the user's file as well, where nobody would unlock it.
//! - A locked group without anything in it stays. KDE's loses the lock.
//! - The lock of a deleted key is written as `[$id]`. KDE's writes `[$di]`, and doesn't see the lock when it reads that.
use anyhow::{Result, ensure};
use saphirre_kde::config::{Config, INSIDE};
use saphirre_kde::testing::Random;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::{env, fs, thread};

#[path = "compare/progress.rs"]
mod progress;

#[path = "compare/signals.rs"]
mod signals;

const GROUPS: [&str; 7] = ["General", "Colors:Window", "Eins][Zwei", "Eins", "$x", "Grün", "With space"];
const KEYS: [&str; 7] = ["Name", "Key", "key", "With space", "Ä", "x-y", "a.b"];

/// A file as programs and people write it, with a few mistakes.
fn file(r: &mut Random) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..r.below(5) + 1 {
        if r.below(6) != 0 {
            out.extend(format!("[{}]{}\n", r.one(&GROUPS), r.one(&["", "", "", "", "", "[$i]"])).bytes());
        }
        for _ in 0..r.below(6) {
            let value: &[u8] = r.one(&[
                b"true" as &[u8], b"1.5", b"some text", b" spaces around ", b"\\sheld\\s", b"tab\\tnew\\nline", b"back\\\\slash", b"a\\,b,c\\;d", b"\\x41\\x20\\xe4", b"Gr\xc3\xbc\xc3\x9fe",
                b"raw \xe4\xff", b"$HOME/x ${HOME}y $$z $NOTHING.", b"a=b[c]d", b"", b"#not a comment", b"bell\x07",
            ]);
            let options = r.one(&["", "", "", "", "", "[$e]", "[$i]", "[$ie]", "[de]", "[pt_BR]"]);
            match r.below(12) {
                0 => out.extend(b"# a comment\n"),
                1 => out.extend(b"no equals sign\n"),
                2 => out.extend(format!("{}[$d]\n", r.one(&KEYS)).bytes()),
                3 => out.extend(b"\n   \n"),
                _ => {
                    out.extend(format!("{}{options}{}", r.one(&KEYS), r.one(&["=", "=", " = "])).bytes());
                    out.extend(value);
                    out.push(b'\n');
                }
            }
        }
    }
    out
}

/// Without groups that have nothing in them, and with one way to write a lock
fn calm(text: &[u8]) -> String {
    let text = "\n".to_owned() + &String::from_utf8_lossy(text).replace("[$di]", "[$id]");
    text.split("\n[").map(str::trim_end).filter(|g| g.contains('\n')).collect::<Vec<_>>().join("\n\n[")
}

fn kde(program: &str, name: &str, folder: &Path, group: &str, key: &str, more: &[&str]) -> Result<Vec<u8>> {
    let mut c = Command::new(program);
    c.env("XDG_CONFIG_HOME", folder.join("user")).env("XDG_CONFIG_DIRS", folder.join("system")).env("HOME", "/root").args(["--file", name]);
    for g in group.split("][") {
        c.args(["--group", g]);
    }
    Ok(c.args(["--key", key]).args(more).output()?.stdout)
}

#[test]
#[ignore = "needs KDE's programs"]
fn files() -> Result<()> {
    let [bad, wrote, read] = [0; 3].map(AtomicU32::new);
    let work = &|seed: u64| -> Result<()> {
        let mut r = Random(seed * 977 + 13);
        for round in 0..250 {
            let folder = env::temp_dir().join(format!("files-{seed}-{round}"));
            for side in ["user", "system", "ours"] {
                fs::create_dir_all(folder.join(side))?;
            }
            let (text, system) = (file(&mut r), if r.below(2) == 0 { file(&mut r) } else { Vec::new() });
            // The file that all programs share has a second one from the system.
            let (name, more) = if round % 3 == 0 { ("kdeglobals", file(&mut r)) } else { ("testrc", Vec::new()) };
            for (side, text) in [("user", &text), ("ours", &text), ("system", &system)] {
                fs::write(folder.join(side).join(name), text)?;
            }
            fs::write(folder.join("system/system.kdeglobals"), &more)?;
            let system = [&*system, b"--- more\n", &*more].concat();
            let ours = || Config::at(name, folder.join("ours"), vec![folder.join("system")], false);
            let show = |bytes: &[u8]| bytes.escape_ascii().to_string().replace("\\n", "\n");
            let mut config = ours();
            for _ in 0..4 {
                let (group, key) = (r.one(&GROUPS), r.one(&KEYS));
                let theirs = kde("kreadconfig6", name, &folder, group, key, &["--default", "nothing"])?;
                let theirs = String::from_utf8_lossy(theirs.strip_suffix(b"\n").unwrap_or(&theirs)).into_owned();
                let mine = config.get(&group.replace("][", &INSIDE.to_string()), key, String::from("nothing"));
                read.fetch_add(1, Ordering::Relaxed);
                if theirs != mine && bad.fetch_add(1, Ordering::Relaxed) < 8 {
                    println!("[{group}] {key}: {theirs:?}, ours {mine:?}\n--- system\n{}--- user\n{}", show(&system), show(&text));
                }
            }
            for _ in 0..3 {
                let (group, key) = (r.one(&GROUPS), r.one(&KEYS));
                let value = r.one(&["new", " with spaces ", "", "tab\tline\nback\\slash", "Grüße=[x]", "\u{7f}\u{80}", "true"]);
                let inside = group.replace("][", &INSIDE.to_string());
                if r.below(3) == 0 {
                    kde("kwriteconfig6", name, &folder, group, key, &["--delete", ""])?;
                    config.delete(&inside, key);
                } else if r.below(4) == 0 {
                    let path = r.one(&["/root", "/root/$x y", "/rooted", "-c", "/etc/\u{fc}", "$HOME"]);
                    kde("kwriteconfig6", name, &folder, group, key, &["--type", "path", "--", path])?;
                    config.set_paths(&inside, key, &[path.into()]);
                } else {
                    kde("kwriteconfig6", name, &folder, group, key, &[value])?;
                    config.set(&inside, key, &String::from(value));
                }
                config.save().ok();
                config = ours();
                let [theirs, mine] = ["user", "ours"].map(|side| fs::read(folder.join(side).join(name)).unwrap_or_default());
                wrote.fetch_add(1, Ordering::Relaxed);
                let unlocked = |text: &[u8]| calm(text).replace("[$i]", "").replace("[$ie]", "[$e]").replace("[$id]", "[$d]");
                let same = if system.windows(5).any(|w| w == b"][$i]") { unlocked(&theirs) == unlocked(&mine) } else { theirs == mine || calm(&theirs) == calm(&mine) };
                if same && theirs != mine {
                    // Both go on with the same locks.
                    fs::write(folder.join("user").join(name), &mine)?;
                }
                if !same {
                    if bad.fetch_add(1, Ordering::Relaxed) < 8 {
                        println!("[{group}] {key}={value:?}\n--- system\n{}--- before\n{}--- KDE\n{}--- ours\n{}", show(&system), show(&text), show(&theirs), show(&mine));
                    }
                    break;
                }
            }
            fs::remove_dir_all(&folder)?;
        }
        Ok(())
    };
    thread::scope(|scope| {
        let threads: Vec<_> = (0..6).map(|i| scope.spawn(move || work(i + 1))).collect();
        threads.into_iter().try_for_each(|t| t.join().expect("a thread failed"))
    })?;
    let [bad, wrote, read] = [bad, wrote, read].map(AtomicU32::into_inner);
    println!("{read} values read, {wrote} files written: {bad} differ");
    ensure!(bad == 0);
    Ok(())
}
