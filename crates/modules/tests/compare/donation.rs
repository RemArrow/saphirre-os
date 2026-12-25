// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! KDE's yearly wish for a donation, with every answer
use super::*;

const STATE: &str = "state/plasmashellstaterc";

/// What they see on that day, what happens then, and what is in the file afterwards
fn day(program: &str, now: i64, state: &str, answer: &str) -> Result<Vec<String>> {
    let mut world = world(program)?;
    world.set_clock(now)?;
    world.write(STATE, state)?;
    world.write("home/.local/share/applications/browser.desktop", &format!("[Desktop Entry]\nType=Application\nName=Browser\nExec={} %u\nMimeType=x-scheme-handler/https;\n", world.folder.join("start").display()))?;
    world.write("config/mimeapps.list", "[Default Applications]\nx-scheme-handler/https=browser.desktop\n")?;
    world.write("start", &format!("#!/bin/sh\necho \"$1 $XDG_ACTIVATION_TOKEN\" >> {}\n", world.folder.join("started").display()))?;
    fs::set_permissions(world.folder.join("start"), fs::Permissions::from_mode(0o755))?;
    let shown = Log::default();
    let panel = connection::Builder::address(&*world.session.address)?.name("org.freedesktop.Notifications")?.serve_at("/org/freedesktop/Notifications", Panel { log: shown.clone(), next: 0 })?.build()?;
    let _ = begin(&mut world, program)?;
    let start = Instant::now();
    while shown.lock().expect("log").is_empty() && start.elapsed() < Duration::from_millis(1500) {
        thread::sleep(Duration::from_millis(5));
    }
    thread::sleep(Duration::from_millis(100));
    if !shown.lock().expect("log").is_empty() {
        let emitter = SignalEmitter::new(panel.inner(), "/org/freedesktop/Notifications")?;
        let token = |id: u32, token: &str| panel.emit_signal(None::<&str>, "/org/freedesktop/Notifications", "org.freedesktop.Notifications", "ActivationToken", &(id, token));
        // Plasma writes something else into the same file, and somebody answers other messages.
        world.write(STATE, &format!("{state}\n[Panel]\nopen=1\n"))?;
        for key in ["default", "1", "2"] {
            zbus::block_on(Panel::action_invoked(&emitter, 7, key))?;
        }
        zbus::block_on(Panel::notification_closed(&emitter, 7, 2))?;
        if answer == "restart" {
            panel.release_name("org.freedesktop.Notifications")?;
        }
        if !matches!(answer, "close" | "wait" | "restart") {
            token(1, "token")?;
            token(7, "wrong")?;
            zbus::block_on(Panel::action_invoked(&emitter, 1, answer))?;
        }
        if !matches!(answer, "wait" | "restart") {
            zbus::block_on(Panel::notification_closed(&emitter, 1, 2))?;
        }
        let start = Instant::now();
        while matches!(answer, "default" | "1") && world.read("started").is_none() && start.elapsed() < Duration::from_secs(5) {
            thread::sleep(Duration::from_millis(5));
        }
        thread::sleep(Duration::from_millis(300));
    }
    let mut out: Vec<_> = shown.lock().expect("log").drain(..).collect();
    out.push(format!("started {:?}", world.read("started")));
    out.push(format!("file {:?}", world.read(STATE)));
    Ok(out)
}

#[test]
#[ignore = "needs KDE's program"]
fn same_wish() -> Result<()> {
    // 2026-12-25, 2027-01-15 and 2027-12-01
    let [christmas, january, december] = [1_798_200_000, 1_800_000_000, 1_827_662_400];
    let since = |day: &str| format!("[General]\nSystemInstallDate={day}\n");
    let last = |year: &str| format!("{}\n[ShowDonationMessage]\nyearLastSuppressedOrDonated={year}\n", since("2026-01-01"));
    let cases = [
        (christmas, String::new(), "wait"),
        (christmas, since("2026-12-12"), "wait"),
        (christmas, since("2026-12-11"), "close"),
        (christmas, since("2026-12-10"), "default"),
        (christmas, since("2026-01-01"), "1"),
        (christmas, since("2026-01-01") + "Other=1\n", "2"),
        (christmas, since("2026-01-01"), "wait"),
        (christmas, since("nonsense"), "close"),
        (christmas, last("2026"), "close"),
        (christmas, last("2025"), "close"),
        (christmas, last("last"), "close"),
        (january, since("2026-01-01"), "close"),
        (december, last("2026"), "2"),
        (christmas, since("2026-01-01"), "restart"),
    ];
    let mut wishes = 0;
    for (now, state, answer) in &cases {
        let [theirs, ours] = thread::scope(|s| PROGRAMS.map(|p| s.spawn(move || day(p, *now, state, answer))).map(|t| t.join().expect("a day")));
        let (theirs, mut ours) = (theirs?, ours?);
        // KDE's forgets the token, so that the browser can stay behind other windows.
        if matches!(*answer, "default" | "1") {
            let started = ours.iter_mut().find(|l| l.starts_with("started")).context("nothing about the browser")?;
            ensure!(started.contains(" token\\n"), "ours forgets the token, too: {started}");
            *started = started.replace(" token\\n", " \\n");
        }
        assert_eq!(theirs, ours, "{now} {state:?} {answer}");
        wishes += usize::from(theirs.len() > 2);
    }
    println!("{} days, {wishes} wishes, 0 differ", cases.len());
    ensure!(wishes == 9, "{wishes} wishes");
    Ok(())
}
