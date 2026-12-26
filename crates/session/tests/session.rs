//! The whole program with stand-ins for Plasma, gamescope and Steam. The desktop is started in KDE's way here, since that
//! doesn't need systemd. For ours, see compare.rs.
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, Output};
use std::time::{Duration, Instant};

struct Pretend {
    dir: PathBuf,
}

/// Each stand-in writes down that it was started and waits for a file to appear.
const PROGRAMS: &[(&str, &str)] = &[
    ("startplasma-wayland", "echo desktop >> $T/seen; until [ -e $T/logout ]; do sleep 0.05; done; rm $T/logout"),
    ("gamescope", "echo console >> $T/seen; echo \"$@\" > $T/gamescope-args; while [ \"$1\" != -- ]; do shift; done; shift; \"$@\""),
    (
        "steam",
        "if [ \"$1\" = -shutdown ]; then touch $T/steam-closes; exit; fi
         [ ! -e $T/steam-broken ] || exit 1
         [ ! -e $T/steam-poweroff ] || { touch $STEAMOS_STEAM_SHUTDOWN_SENTINEL; exit; }
         until [ -e $T/steam-closes ]; do sleep 0.05; done; rm $T/steam-closes",
    ),
    (
        "busctl",
        "case \"$*\" in
           *' logout') [ -e $T/cancel ] || touch $T/logout;;
           *Notify*) echo \"notice: $*\" >> $T/seen;;
           *status*org.freedesktop.Notifications) ;;
           *) exit 1;;
         esac",
    ),
    ("systemctl", "case \"$*\" in *is-active*) ;; *) echo \"systemctl $*\" >> $T/seen;; esac"),
];

impl Pretend {
    fn new(name: &str) -> Self {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("session-{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::create_dir_all(dir.join(".config")).unwrap();
        fs::write(dir.join(".config/startkderc"), "[General]\nsystemdBoot=false\n").unwrap();
        for (name, text) in PROGRAMS {
            let file = dir.join("bin").join(name);
            fs::write(&file, format!("#!/bin/bash\nT={}\n{text}\n", dir.display())).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        Self { dir }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_saphirre-session"));
        c.args(args)
            .env("PATH", format!("{}:/usr/bin", self.dir.join("bin").display()))
            .env("XDG_RUNTIME_DIR", &self.dir)
            .env("HOME", &self.dir)
            .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nowhere")
            .env_remove("XDG_STATE_HOME")
            .env_remove("XDG_CONFIG_HOME");
        c
    }

    fn start(&self, mode: &str) -> Child {
        self.command(&[mode]).spawn().unwrap()
    }

    fn switch(&self, to: &str) -> Output {
        self.command(&["switch", to]).output().unwrap()
    }

    fn touch(&self, file: &str) {
        fs::write(self.dir.join(file), "").unwrap();
    }

    fn seen(&self) -> Vec<String> {
        fs::read_to_string(self.dir.join("seen")).unwrap_or_default().lines().map(String::from).collect()
    }

    fn wait_for(&self, want: &[&str]) {
        let from = Instant::now();
        while self.seen() != want {
            assert!(from.elapsed() < Duration::from_secs(15), "wanted {want:?}, got {:?}", self.seen());
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}

fn ends(mut child: Child) {
    let from = Instant::now();
    while child.try_wait().unwrap().is_none() {
        assert!(from.elapsed() < Duration::from_secs(15), "the session did not end");
        std::thread::sleep(Duration::from_millis(30));
    }
}

#[test]
fn there_and_back_and_log_out() {
    let p = Pretend::new("round");
    let session = p.start("desktop");
    p.wait_for(&["desktop"]);
    let same = p.switch("desktop");
    assert!(!same.status.success() && String::from_utf8_lossy(&same.stderr).contains("already is the desktop"));
    assert!(p.switch("console").status.success());
    p.wait_for(&["desktop", "console"]);
    assert!(fs::read_to_string(p.dir.join("gamescope-args")).unwrap().ends_with("-- steam -gamepadui -steamos3 -steampal -steamdeck\n"));
    // The name Steam uses for the desktop.
    assert!(p.switch("plasma").status.success());
    p.wait_for(&["desktop", "console", "desktop"]);
    p.touch("logout");
    ends(session);
    assert_eq!(p.seen().len(), 3);
    assert!(!p.dir.join("saphirre-session").exists());
}

#[test]
fn broken_console_mode_ends_on_the_desktop() {
    let p = Pretend::new("broken");
    p.touch("steam-broken");
    let session = p.start("console");
    let from = Instant::now();
    while p.seen().len() < 4 {
        assert!(from.elapsed() < Duration::from_secs(15), "{:?}", p.seen());
        std::thread::sleep(Duration::from_millis(30));
    }
    let mut seen = p.seen();
    let notice = seen.iter().position(|l| l.starts_with("notice")).map(|i| seen.remove(i)).unwrap();
    assert_eq!(seen, ["console", "console", "desktop"]);
    assert!(notice.contains("Console mode did not start"), "{notice}");
    p.touch("logout");
    ends(session);
}

#[test]
fn steam_turns_the_computer_off() {
    let p = Pretend::new("poweroff");
    p.touch("steam-poweroff");
    ends(p.start("console"));
    assert_eq!(p.seen(), ["console", "systemctl poweroff"]);
}

#[test]
fn a_cancelled_logout_is_forgotten() {
    let p = Pretend::new("cancel");
    p.touch("cancel");
    let session = p.start("desktop");
    p.wait_for(&["desktop"]);
    assert!(p.switch("console").status.success());
    std::thread::sleep(Duration::from_secs(5));
    p.touch("logout"); // an ordinary one, later
    ends(session);
    assert_eq!(p.seen(), ["desktop"]);
}

#[test]
fn ends_when_the_login_screen_says_so() {
    let p = Pretend::new("term");
    let session = p.start("console");
    p.wait_for(&["console"]);
    let pid = session.id().to_string();
    assert!(Command::new("kill").arg(&pid).status().unwrap().success());
    ends(session);
    assert_eq!(p.seen(), ["console"]);
}
