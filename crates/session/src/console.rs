//! Console mode: Steam's controller interface inside gamescope, without a desktop.
use crate::switch;
use anyhow::{Context, Result};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// Tells Steam what gamescope can do. Steam hides the switches for the rest.
const STEAM_ENV: &[(&str, &str)] = &[
    ("STEAM_MULTIPLE_XWAYLANDS", "1"),
    ("STEAM_GAMESCOPE_VRR_SUPPORTED", "1"),
    ("STEAM_GAMESCOPE_HDR_SUPPORTED", "1"),
    ("STEAM_GAMESCOPE_HAS_TEARING_SUPPORT", "1"),
    ("STEAM_GAMESCOPE_TEARING_SUPPORTED", "1"),
    ("STEAM_GAMESCOPE_COLOR_MANAGED", "1"),
    ("STEAM_GAMESCOPE_VIRTUAL_WHITE", "1"),
    ("STEAM_GAMESCOPE_NIS_SUPPORTED", "1"),
    ("STEAM_GAMESCOPE_FANCY_SCALING_SUPPORT", "1"),
    ("STEAM_GAMESCOPE_DYNAMIC_FPSLIMITER", "1"),
    // The performance display is drawn by MangoHud, which gamescope starts.
    ("STEAM_USE_MANGOAPP", "1"),
    ("STEAM_MANGOAPP_PRESETS_SUPPORTED", "1"),
    ("STEAM_MANGOAPP_HORIZONTAL_SUPPORTED", "1"),
    ("STEAM_DISABLE_MANGOAPP_ATOM_WORKAROUND", "1"),
    // There is no desktop to do these.
    ("STEAM_ENABLE_VOLUME_HANDLER", "1"),
    ("STEAM_ALLOW_DRIVE_UNMOUNT", "1"),
    ("SRT_URLOPEN_PREFER_STEAM", "1"),
    ("QT_IM_MODULE", "steam"),
    ("GTK_IM_MODULE", "Steam"),
    // PipeWire already does this.
    ("STEAM_DISABLE_AUDIO_DEVICE_SWITCHING", "1"),
    ("ENABLE_GAMESCOPE_WSI", "1"),
    ("SDL_VIDEO_MINIMIZE_ON_FOCUS_LOSS", "0"),
    // Wrong colours on some Intel chips otherwise. No other driver reads it.
    ("INTEL_DEBUG", "norbc"),
    ("XDG_CURRENT_DESKTOP", "gamescope"),
    ("XDG_SESSION_DESKTOP", "gamescope"),
];
const GAMESCOPE: &[&str] = &[
    "--steam", "--mangoapp", "--xwayland-count", "2", "--default-touch-mode", "4", "--hide-cursor-delay", "3000", "--fade-out-duration", "200",
    // A display that was plugged in goes before the one of a laptop.
    "--prefer-output", "*,eDP-1",
];
const STEAM: &[&str] = &["steam", "-gamepadui", "-steamos3", "-steampal", "-steamdeck"];

fn home() -> Result<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).context("there is no HOME")
}

fn folder(variable: &str, otherwise: &str) -> Result<PathBuf> {
    match std::env::var_os(variable).filter(|v| !v.is_empty()) {
        Some(d) => Ok(PathBuf::from(d)),
        None => Ok(home()?.join(otherwise)),
    }
}

/// Steam leaves one of these behind instead of turning the computer off while it is still closing.
fn sentinels(runtime: &Path) -> [(&'static str, PathBuf, &'static str); 2] {
    [
        ("STEAMOS_STEAM_SHUTDOWN_SENTINEL", runtime.join("saphirre-poweroff"), "poweroff"),
        ("STEAMOS_STEAM_REBOOT_SENTINEL", runtime.join("saphirre-reboot"), "reboot"),
    ]
}

/// Own settings, one NAME=VALUE per line. GAMESCOPE_ARGS adds options for gamescope.
fn settings(text: &str) -> (Vec<(String, String)>, Vec<String>) {
    let (mut env, mut args) = (vec![], vec![]);
    for line in text.lines().map(str::trim).filter(|l| !l.starts_with('#')) {
        match line.split_once('=') {
            Some(("GAMESCOPE_ARGS", v)) => args.extend(v.split_whitespace().map(String::from)),
            Some((k, v)) if !k.trim().is_empty() => env.push((k.trim().into(), v.trim().into())),
            _ => {}
        }
    }
    (env, args)
}

pub fn command() -> Result<Command> {
    let runtime = switch::runtime_dir()?;
    let state = folder("XDG_STATE_HOME", ".local/state")?.join("saphirre");
    fs::create_dir_all(&state)?;
    let log = File::create(state.join("console.log"))?;
    // Steam fills this in. Until then no numbers on the screen.
    let hud = runtime.join("saphirre-mangohud.conf");
    fs::write(&hud, "no_display\n")?;
    let own = fs::read_to_string(folder("XDG_CONFIG_HOME", ".config")?.join("saphirre/console.conf")).unwrap_or_default();
    let (env, args) = settings(&own);

    let mut c = Command::new("gamescope");
    c.args(GAMESCOPE).args(args).arg("--").args(STEAM);
    c.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY").env_remove("QT_QPA_PLATFORM");
    c.envs(STEAM_ENV.iter().copied()).env("MANGOHUD_CONFIGFILE", hud);
    for (name, file, _) in sentinels(&runtime) {
        let _ = fs::remove_file(&file);
        c.env(name, file);
    }
    c.envs(env).stdout(log.try_clone()?).stderr(log);
    Ok(c)
}

/// Turn the computer off or restart it, if that is why Steam closed.
pub fn power_off_if_asked() -> bool {
    let Ok(runtime) = switch::runtime_dir() else { return false };
    for (_, file, what) in sentinels(&runtime) {
        if fs::remove_file(file).is_ok() {
            return Command::new("systemctl").arg(what).status().is_ok_and(|s| s.success());
        }
    }
    false
}

/// Tell people on the desktop why they are there.
pub fn say_it_failed() {
    let from = Instant::now();
    while !switch::notifications_ready() {
        if from.elapsed() > Duration::from_secs(90) {
            return;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    switch::notify("Console mode did not start", "You are back on the desktop. The reason is at the end of ~/.local/state/saphirre/console.log");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_own_settings() {
        let (env, args) = settings("# my TV\nGAMESCOPE_ARGS=-O HDMI-A-1  --hdr-enabled\nDXVK_HDR = 1\n\nnonsense\n=x\n");
        assert_eq!(args, ["-O", "HDMI-A-1", "--hdr-enabled"]);
        assert_eq!(env, [("DXVK_HDR".to_string(), "1".to_string())]);
    }
}
