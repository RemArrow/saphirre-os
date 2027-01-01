//! KDE's lock screen and ours, with the same people, passwords and QML: tests/services/compare.sh lock-window
//!
//! PAM and the users are real. There is no screen: in place of a theme, there is one that writes down every signal and does
//! what a test wants. tests/shell/lock.sh has the real theme, real keys and pictures.
use anyhow::{Context, Result, ensure};
// The C++ part of the window gets into this program as well, and wants these.
use {cxx_qt as _, cxx_qt_lib as _};
use saphirre_kde::testing::{Random, World};
use saphirre_lock_worker::{Message, pair, read, tell};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard, Once, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

const KDE: &str = "/usr/lib/kscreenlocker_greet";
const OURS: &str = "/work/target/release/saphirre-lock-window";
const WORKER: &str = "/work/target/release/saphirre-lock-worker";
const PASSWORD: &str = "pä ss\"wo:rd\\ 東京🔐";
/// Without the two seconds after a wrong password
const QUICK: &str = "auth required pam_unix.so nodelay nullok\n";
const ABSENT: &str = "auth required questions.so unavailable\n";

fn sh(script: &str) -> Result<String> {
    let out = Command::new("sh").args(["-c", script]).stdin(Stdio::null()).output()?;
    ensure!(out.status.success(), "{script}: {}", String::from_utf8_lossy(&out.stderr));
    Ok(String::from_utf8(out.stdout)?)
}

fn until<T>(what: &str, mut get: impl FnMut() -> Option<T>) -> Result<T> {
    let start = Instant::now();
    loop {
        if let Some(got) = get() { return Ok(got); }
        ensure!(start.elapsed() < Duration::from_secs(30), "nothing after 30 seconds: {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// ben's password has expired, carl's account is locked, and dora has no password.
fn prepare() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // In memory: outside of here, nobody could delete files of theirs.
        sh("mkdir /run/home; for u in anna ben carl dora; do useradd -m -d /run/home/$u $u; done").unwrap();
        let mut child = Command::new("chpasswd").stdin(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(["anna", "ben", "carl"].map(|u| format!("{u}:{PASSWORD}\n")).concat().as_bytes()).unwrap();
        assert!(child.wait().unwrap().success());
        sh("chage -d 0 ben; passwd -l carl; passwd -d dora").unwrap();
        sh("gcc -shared -fPIC -o /usr/lib/security/questions.so /src/crates/lock-window/tests/questions.c").unwrap();
    });
}

/// What PAM does for passwords and for fingers. Nothing means the files that come with the system. All programs read the
/// same files, so there is one test at a time.
fn rules(password: &str, finger: &str) -> Result<MutexGuard<'static, ()>> {
    static TURN: Mutex<()> = Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    prepare();
    let _ = fs::remove_file("/run/fine");
    for (name, text) in [("kde", password), ("kde-fingerprint", finger)] {
        let file = format!("/etc/pam.d/{name}");
        if text.is_empty() { let _ = fs::remove_file(file); } else { fs::write(file, text)?; }
    }
    forgive()?;
    Ok(turn)
}

/// Nobody has typed a wrong password so far. The first login makes these files.
fn forgive() -> Result<()> {
    sh("mkdir -p /run/faillock; for u in anna ben carl dora; do install -o $u -m600 /dev/null /run/faillock/$u; done").map(drop)
}

fn number(who: &str, what: &str) -> Result<u32> { Ok(sh(&format!("id -{what} {who}"))?.trim().parse()?) }

fn become_user(command: &mut Command, who: &str) -> Result<()> {
    command.uid(number(who, "u")?).gid(number(who, "g")?).env("USER", who).env("LOGNAME", who);
    Ok(())
}

/// One conversation with KDE's worker
fn their_talk(service: &str, who: &str, answers: &[&str]) -> Result<Vec<String>> {
    let mut command = Command::new("python3");
    become_user(command.args(["/src/crates/lock-window/tests/peer.py", service, who]), who)?;
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    child.stdin.take().context("no input")?.write_all(&serde_json::to_vec(answers)?)?;
    let out = child.wait_with_output()?;
    Ok(serde_json::from_slice(&out.stdout)?)
}

fn our_talk(service: &str, who: &str, answers: &[&str]) -> Result<Vec<String>> {
    let (fd, other) = pair()?;
    let mut command = Command::new(WORKER);
    become_user(command.args([&std::process::id().to_string(), service]), who)?;
    let mut child = command.stdin(other).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    // It has the other end.
    drop(command);
    let (mut said, mut answers) = (Vec::new(), answers.iter());
    loop {
        let Ok(data) = read(&fd, true) else { said.push("died".into()); break };
        let text = String::from_utf8(data.to_vec())?;
        match Message::parse(&data).with_context(|| format!("odd message {text}"))? {
            Message::Delay(micros) => {
                // PAM tells how long to wait also if no module wants that.
                ensure!(micros == 0 || (500_000..4_000_000).contains(&micros), "waits for {micros}");
                said.push(if micros == 0 { "delay of nothing" } else { "delay" }.into());
            }
            Message::Secret(_) | Message::Question(_) => {
                said.push(text);
                tell(&fd, format!("a{}", answers.next().context("one question too many")?).as_bytes(), false)?;
            }
            Message::Info(_) | Message::Error(_) => said.push(text),
            Message::Success | Message::Failed | Message::Unavailable => { said.push(text); break }
        }
    }
    child.wait()?;
    Ok(said)
}

#[test]
#[ignore = "needs KDE's program: tests/services/compare.sh"]
fn same_talks() -> Result<()> {
    let long = "x".repeat(20_000);
    let system = [("anna", PASSWORD), ("anna", "wrong"), ("anna", ""), ("anna", "ſ\u{301}𝄞"), ("anna", &long), ("ben", PASSWORD), ("carl", PASSWORD)];
    let compare = |what: &str, service: &str, who: &str, answers: &[&str]| -> Result<()> {
        let (theirs, ours) = (their_talk(service, who, answers)?, our_talk(service, who, answers)?);
        println!("{what}: {}", ours.join(" | "));
        ensure!(theirs == ours, "{what} for {who}: KDE's {theirs:?}, ours {ours:?}");
        Ok(())
    };
    {
        let _turn = rules("", "")?;
        for (who, password) in system {
            forgive()?;
            compare("the system's rules", "kde", who, &[password])?;
        }
        compare("no password", "kde", "dora", &[])?;
        compare("no reader", "kde-fingerprint", "anna", &[])?;
        compare("no such service", "kde-face", "anna", &[])?;
        // The third wrong one locks the account. PAM counts for both programs together, so each has a turn of its own.
        let too_many = |talk: fn(&str, &str, &[&str]) -> Result<Vec<String>>| -> Result<Vec<_>> {
            forgive()?;
            ["wrong", "wrong", "wrong", PASSWORD].iter().map(|p| talk("kde", "anna", &[p])).collect()
        };
        let (theirs, ours) = (too_many(their_talk)?, too_many(our_talk)?);
        ensure!(theirs == ours, "too many: KDE's {theirs:?}, ours {ours:?}");
        ensure!(ours[3].iter().any(|l| l.contains("locked due to 3 failed logins")) && ours[3].last().is_some_and(|l| l == "no"), "{ours:?}");
    }
    let two = "auth required questions.so two\n";
    for (what, rules_for_all, answers) in [
        ("two questions", two, &["東京", "56"][..]),
        ("two wrong answers", two, &["Kyoto", "56"]),
        ("three questions", &format!("{two}{QUICK}"), &["東京", "56", PASSWORD]),
        ("the last one wrong", &format!("{two}{QUICK}"), &["東京", "56", "wrong"]),
        ("only an error", "auth required questions.so error\n", &[]),
        ("absent", ABSENT, &[]),
        ("absent after a while", "auth required questions.so slow unavailable\n", &[]),
        ("no such module", "auth required nothing-like-this.so\n", &[]),
        ("no rules", "account required pam_permit.so\n", &[]),
        ("crash", &format!("{QUICK}auth required questions.so crash\n"), &[PASSWORD]),
        ("everybody", "auth required pam_permit.so\n", &[]),
    ] {
        let _turn = rules(rules_for_all, rules_for_all)?;
        for service in ["kde", "kde-fingerprint"] { compare(&format!("{what}, {service}"), service, "anna", answers)?; }
    }
    Ok(())
}

const THEME: &str = r#"import QtQuick
import org.kde.kscreenlocker as Lock
Item {
    id: root
    property bool locked: false
    property bool viewVisible: false
    // Themes ask again and again, because KDE's worker may not be there yet.
    property bool on: false
    property int round: 0
    function say(...what) { console.warn("» " + what.join(" ")) }
    function heard(name, value) { say("main", name, value); step(name, value) }
    function step(name, value) {
        SCRIPT
    }
    onLockedChanged: { say("lock locked", locked); step("locked", locked) }
    onViewVisibleChanged: { say("lock visible", viewVisible); step("visible", viewVisible) }
    Timer { interval: 100; repeat: true; triggeredOnStart: true; running: root.on; onTriggered: authenticator.startAuthenticating() }
    Item {
        objectName: "onScreenDisplay"
        property var osdValue; property var osdMaxValue; property var osdAdditionalText; property var showingProgress; property var icon
        function show() { root.say("display", osdValue, osdMaxValue, osdAdditionalText, showingProgress, icon) }
    }
    Repeater {
        id: list
        model: Lock.AuthenticatorModel
        delegate: Item {
            required property int type
            required property string iconName
            required property bool passwordField
            required property bool expectingPrompt
            required property string tooltip
            required property bool showPrompt
            required property bool functional
            // QML fills in the names in any order.
            property bool complete: false
            onFunctionalChanged: if (complete) root.say("list functional", type, functional)
            Component.onCompleted: { complete = true; root.say("list", type, iconName, passwordField, expectingPrompt, tooltip, showPrompt, functional) }
        }
    }
    Connections {
        target: authenticator
        function onStateChanged() { heard("state", authenticator.state) }
        function onBusyChanged() { heard("busy", authenticator.busy) }
        function onInPasswordDelayChanged() { say("waits", authenticator.inPasswordDelay) }
        function onPromptChanged() { heard("prompt", authenticator.prompt) }
        function onPromptForSecretChanged() { heard("secret", authenticator.promptForSecret) }
        function onInfoMessageChanged() { heard("info", authenticator.infoMessage) }
        function onErrorMessageChanged() { heard("error", authenticator.errorMessage) }
        function onHadPromptChanged() { heard("had", authenticator.hadPrompt) }
        function onAuthenticatorChanged() { heard("authenticator", authenticator.authenticator) }
        function onSucceeded() { heard("succeeded", authenticator.unlocked) }
        function onAuthenticatorTypesChanged() { say("finger types", authenticator.authenticatorTypes); step("types", authenticator.authenticatorTypes) }
        function onFailed(kind, who) { if (kind) say("finger failed", kind, who.authenticatorType, who.available); else heard("failed", who.authenticatorType) }
        function onLoginFailedDelayStarted(kind, who, time) { (kind ? say : heard)(kind ? "finger delay" : "delay", [who.authenticatorType, time > 500000, who.inPasswordDelay]) }
        function onNoninteractiveInfo(kind, who) { say("finger info", kind, who.infoMessage) }
        function onNoninteractiveError(kind, who) { say("finger error", kind, who.errorMessage) }
    }
    Component.onCompleted: step("begin", 0)
}
"#;

/// Wakes up at once and answers questions, one after the other. The next line says with what. Not in the signal itself:
/// there, KDE's doesn't take an answer yet.
const ANSWERS: &str = r#"
        if (name === "visible") on = true
        if (name === "succeeded") Qt.quit()
        if ((name === "secret" || name === "prompt") && value !== "") Qt.callLater(authenticator.respond, answers[Math.min(round++, answers.length - 1)])
        const answers = ["#;

fn answers(all: &[&str]) -> String {
    let (before, line) = ANSWERS.rsplit_once('\n').unwrap_or_default();
    // The list has to be there before somebody needs it.
    format!("{line}{}]{before}", all.iter().map(|a| serde_json::to_string(a).unwrap_or_default()).collect::<Vec<_>>().join(", "))
}

#[derive(Clone, Copy)]
struct Scene<'a> {
    who: &'a str,
    options: &'a str,
    settings: &'a str,
    /// What the theme does
    script: &'a str,
}

const SCENE: Scene = Scene { who: "anna", options: "--immediateLock", settings: "", script: "" };

struct Screen {
    world: World,
    child: Child,
}

impl Screen {
    fn new(program: &str, scene: Scene) -> Result<Self> { Self::with(program, scene, |_| Ok(())) }

    /// With something that happens before the program starts
    fn with(program: &str, scene: Scene, before: impl FnOnce(&World) -> Result<()>) -> Result<Self> {
        let world = World::new("Europe/Berlin")?;
        let theme = "home/.local/share/plasma/shells/test";
        fs::create_dir_all(world.folder.join(theme).join("contents/lockscreen"))?;
        world.write(&format!("{theme}/metadata.json"), r#"{"KPackageStructure": "Plasma/Shell", "KPlugin": {"Id": "test", "Name": "Test"}, "X-Plasma-APIVersion": "2"}"#)?;
        world.write(&format!("{theme}/contents/lockscreen/LockScreen.qml"), &THEME.replace("SCRIPT", scene.script))?;
        world.write(&format!("{theme}/contents/lockscreen/config.xml"), "<kcfg><kcfgfile name=\"\"/><group name=\"General\">\
            <entry name=\"clock\" type=\"Bool\"><default>true</default></entry><entry name=\"words\" type=\"String\"><default>none</default></entry></group></kcfg>")?;
        world.write("config/plasmashellrc", "[Shell]\nShellPackage=test\n")?;
        world.write("config/kscreenlockerrc", &format!("[Greeter]\nWallpaperPlugin=org.kde.color\n{}", scene.settings))?;
        before(&world)?;
        sh(&format!("chown -R {}: {}", scene.who, world.folder.display()))?;
        let mut command = world.command(format!("{program} {}", scene.options).trim());
        become_user(&mut command, scene.who)?;
        command.env_remove("LD_PRELOAD").env("QT_QPA_PLATFORM", "offscreen").env("QT_QUICK_BACKEND", "software").env("QT_MESSAGE_PATTERN", "%{message}");
        let child = command.stdin(Stdio::null()).stdout(File::create(world.folder.join("out"))?).stderr(File::create(world.folder.join("log"))?).spawn()?;
        Ok(Self { world, child })
    }

    fn log(&self) -> String { String::from_utf8_lossy(&fs::read(self.world.folder.join("log")).unwrap_or_default()).into_owned() }

    /// What the theme has heard about this
    fn said(&self, about: &str) -> Vec<String> {
        self.log().lines().filter_map(|l| l.strip_prefix("» ")).filter(|l| l.starts_with(about)).map(String::from).collect()
    }

    fn wait_for(&self, what: &str) -> Result<()> { self.wait_again(what, 1) }

    fn wait_again(&self, what: &str, times: usize) -> Result<()> {
        until(what, || (self.said(what).len() >= times).then_some(())).with_context(|| self.log())
    }

    fn signal(&self, name: &str) -> Result<()> { sh(&format!("kill -{name} {}", self.child.id())).map(drop) }

    fn is_running(&mut self) -> bool { matches!(self.child.try_wait(), Ok(None)) }

    fn end(&mut self) -> Result<i32> {
        let status = until("the end", || self.child.try_wait().ok().flatten()).with_context(|| self.log())?;
        Ok(status.code().unwrap_or_else(|| -status.signal().unwrap_or_default()))
    }

    fn workers(&self) -> Vec<u32> {
        sh(&format!("ps --ppid {} -o pid=", self.child.id())).unwrap_or_default().split_whitespace().filter_map(|p| p.parse().ok()).collect()
    }

    /// Everything that a compositor and a theme get to know
    fn all(&mut self) -> Result<Vec<String>> {
        let code = self.end()?;
        let out = self.world.read("out").unwrap_or_default();
        let time: Option<u64> = out.strip_prefix("Locked at ").and_then(|t| t.strip_suffix('\n')?.parse().ok());
        ensure!(time.is_some_and(|t| t > 1_700_000_000), "says {out:?}");
        let mut all = vec![format!("ends with {code}")];
        for about in ["lock", "main", "finger", "list", "display", "names"] { all.extend(self.said(about)); }
        all.push(self.world.read("state/kscreenlockerrc").unwrap_or_default());
        Ok(all)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The same lines? Only the reader may have said less so far when the right password ends the program.
fn is_same(theirs: &[String], ours: &[String]) -> bool {
    let split = |all: &[String]| all.iter().cloned().partition::<Vec<_>, _>(|l| l.starts_with("finger"));
    let ((a, theirs), (b, ours)) = (split(theirs), split(ours));
    theirs == ours && (a == b || ours[0] == "ends with 0" && (a.starts_with(&b) || b.starts_with(&a)))
}

/// Both in the same scene. Gives back what they have heard.
fn compare(what: &str, scene: Scene, meanwhile: impl Fn(&mut Screen) -> Result<()>) -> Result<Vec<String>> {
    let run = |program: &str| -> Result<Vec<String>> {
        forgive()?;
        let mut screen = Screen::new(program, scene)?;
        meanwhile(&mut screen).with_context(|| format!("{what}, {program}: {}", screen.log()))?;
        screen.all().with_context(|| format!("{what}, {program}"))
    };
    let (theirs, ours) = (run(KDE)?, run(OURS)?);
    ensure!(is_same(&theirs, &ours), "{what}: KDE's:\n{}\n\nours:\n{}", theirs.join("\n"), ours.join("\n"));
    println!("{what}: {} lines are the same, {}", ours.len(), ours[0]);
    Ok(ours)
}

#[test]
#[ignore = "needs KDE's program: tests/services/compare.sh"]
fn same_evenings() -> Result<()> {
    let nothing = |_: &mut Screen| Ok(());
    {
        let _turn = rules("", ABSENT)?;
        let evening = answers(&["wrong", "", PASSWORD]);
        let lines = compare("an evening", Scene { script: &evening, ..SCENE }, nothing)?;
        println!("{}", lines.join("\n"));
        compare("an expired password", Scene { who: "ben", script: &evening, ..SCENE }, nothing)?;
        compare("nobody needs a password", Scene { who: "dora", script: &evening, ..SCENE }, nothing)?;
        // Three wrong ones lock the account, and then the right one is wrong as well.
        let locked = format!("if (name === 'failed' && round > 3) on = false\n{}", answers(&["wrong", "wrong", "wrong", PASSWORD]));
        let lines = compare("a locked account", Scene { script: &locked, ..SCENE }, |s| { s.wait_again("main failed", 4)?; s.signal("TERM") })?;
        ensure!(lines.iter().any(|l| l.contains("locked due to 3 failed logins")) && lines[0] == "ends with 1", "{lines:?}");
        let locked = format!("if (name === 'failed') on = false\n{evening}");
        compare("a locked user", Scene { who: "carl", script: &locked, ..SCENE }, |s| { s.wait_for("main failed")?; s.signal("TERM") })?;
    }
    for (what, password, given) in [
        ("two questions", "auth required questions.so two\n".to_owned(), &["東京", "0", "東京", "56"][..]),
        ("three questions", format!("auth required questions.so two\n{QUICK}"), &["東京", "56", "wrong", "東京", "56", PASSWORD]),
        ("everybody", "auth required pam_permit.so\n".into(), &[]),
    ] {
        let _turn = rules(&password, ABSENT)?;
        compare(what, Scene { script: &answers(given), ..SCENE }, nothing)?;
    }
    {
        // Two names with one number, and each has a password. PAM's own helper only knows the first one of normal users, and
        // then nobody gets in with either program. It works for root.
        let _turn = rules(QUICK, ABSENT)?;
        sh("useradd -M -o -u $(id -u anna) emma; useradd -M -o -u 0 toor; printf 'emma:other\\ntoor:other\\n' | chpasswd")?;
        let (theirs, ours) = (their_talk("kde", "emma", &["other"])?, our_talk("kde", "emma", &["other"])?);
        ensure!(theirs == ours && ours.iter().all(|l| l != "yes"), "KDE's {theirs:?}, ours {ours:?}");
        compare("a second name", Scene { who: "toor", script: &answers(&[PASSWORD, "other"]), ..SCENE }, nothing)?;
        sh("sed -i '/^emma:/d; /^toor:/d' /etc/passwd /etc/shadow")?;
    }
    // A finger while the password is asked for
    let _turn = rules(QUICK, "auth required questions.so finger\n")?;
    fs::write("/run/fine", "")?;
    let script = "if (name === 'visible') on = true\nif (name === 'succeeded') { authenticator.stopAuthenticating(); Qt.quit() }";
    compare("a finger", Scene { script, ..SCENE }, nothing)?;
    Ok(())
}

/// The compositor starts and stops it in all of these ways.
#[test]
#[ignore = "needs KDE's program: tests/services/compare.sh"]
fn same_orders() -> Result<()> {
    let _turn = rules(QUICK, ABSENT)?;
    let right = answers(&[PASSWORD]);
    let nothing = |_: &mut Screen| Ok(());
    let wait = |s: &mut Screen| s.wait_for("lock visible");
    compare("SIGTERM", SCENE, |s| { wait(s)?; s.signal("TERM") })?;
    compare("SIGTERM while PAM asks", Scene { script: "if (name === 'visible') on = true", ..SCENE }, |s| { s.wait_for("main had true")?; s.signal("TERM") })?;
    for options in ["--nolock", "--graceTime 600000", "--nolock --graceTime 600000", "--from-the-future --nolock"] {
        // It says that the screen is locked for real when the compositor wants it.
        let lines = compare(options, Scene { options, ..SCENE }, |s| {
            wait(s)?;
            ensure!(s.said("lock locked").is_empty(), "locked too early");
            s.signal("USR1")?;
            s.wait_for("lock locked true")?;
            s.signal("TERM")
        })?;
        ensure!(lines[0] == "ends with 1", "{lines:?}");
        // The right password counts, too.
        compare(options, Scene { options, script: &right, ..SCENE }, nothing)?;
    }
    for options in ["", "--graceTime 1500", "--graceTime 0", "--graceTime=700", "--graceTime -5", "--graceTime 1500 --immediateLock", "--testing --shell test"] {
        // With 0, KDE's needs a moment. Nobody sees that.
        compare(options, Scene { options, ..SCENE }, |s| { s.wait_for("lock locked true")?; wait(s)?; s.signal("TERM") })?;
    }
    // Only PAM opens it.
    let quits = "if (name === 'visible') { on = true; Qt.quit(); Qt.exit(0) }\nif (name === 'secret' && value) { Qt.quit(); authenticator.unlocked = true; Qt.quit() }";
    compare("a theme that wants to end", Scene { script: quits, ..SCENE }, |s| {
        s.wait_for("main had true")?;
        thread::sleep(Duration::from_millis(500));
        ensure!(s.is_running(), "it's gone");
        s.signal("TERM")
    })?;
    Ok(())
}

/// Names, types and texts that themes find
#[test]
#[ignore = "needs KDE's program: tests/services/compare.sh"]
fn same_names() -> Result<()> {
    let _turn = rules(QUICK, ABSENT)?;
    sh("localedef -i de_DE -f UTF-8 de_DE.UTF-8; usermod -c 'Anna Example,,555' anna")?;
    let script = r#"if (name !== "visible") return
        const list = (what, thing) => { for (const k of Object.keys(thing).sort()) say("names", what, k, typeof thing[k], typeof thing[k] === "function" ? "" : thing[k]) }
        const all = (what, thing) => { const keys = []; for (const k in thing) keys.push(k); for (const k of keys.sort()) say("names", what, k, typeof thing[k]) }
        all("authenticator", authenticator); all("config", config)
        list("one", { user: kscreenlocker_userName, picture: kscreenlocker_userImage, clock: config.clock, words: config.words,
            paper: wallpaper.pluginName, colour: wallpaper.configuration.Color, fits: wallpaper.width === width && wallpaper.parent === root,
            regular: Lock.Authenticators.Regular, finger: Lock.Authenticators.Fingerprint, card: Lock.Authenticators.Smartcard, face: Lock.Authenticators.Face,
            key: Lock.Authenticators.Universal2Factor, old: [Lock.Authenticator.None, Lock.Authenticator.Fingerprint, Lock.Authenticator.Smartcard, Lock.Authenticator.Face],
            idle: Lock.Authenticators.Idle, busy: Lock.Authenticators.Authenticating, count: list.count, chosen: authenticator.authenticator,
            state: authenticator.state, had: authenticator.hadPrompt, types: authenticator.authenticatorTypes, unlocked: authenticator.unlocked,
            program: Qt.application.name, version: Qt.application.version, domain: Qt.application.domain,
            text: i18nd("kscreenlocker_greet", "Unlocking failed"), own: i18n("Password") })
        all("screen", Qt.createQmlObject("import QtQuick; import org.kde.kscreenlocker 1.0; ActiveScreenMonitor { lockscreenState: LockscreenState; window: root.Window.window }", root))
        const request = new XMLHttpRequest()
        request.onreadystatechange = () => { if (request.readyState === 4) say("names web", request.status, request.responseText.length) }
        request.open("GET", "http://127.0.0.1:9/"); request.send()"#;
    let everything = "[Authenticators]\nFingerprint=true\nSmartcard=true\nFace=true\nUniversal2Factor=true\n";
    let paper = "[Greeter][Wallpaper][org.kde.color][General]\nColor=10,20,30\n[Greeter][LnF][General]\nwords=many\n";
    for settings in ["", everything, "[UI]\nShowPromptInRegularAuthenticator=true\n[Authenticators]\nFace=true\n", paper] {
        for language in ["en_US", "de"] {
            let see = |program: &str| -> Result<Vec<String>> {
                let mut screen = Screen::with(program, Scene { settings, script, ..SCENE }, |w| {
                    w.write("config/plasma-localerc", &format!("[Translations]\nLANGUAGE={language}\n"))
                })?;
                screen.wait_for("names web")?;
                screen.signal("TERM")?;
                screen.all()
            };
            let (theirs, ours) = (see(KDE)?, see(OURS)?);
            let (a, b): (BTreeSet<_>, BTreeSet<_>) = (theirs.iter().collect(), ours.iter().collect());
            ensure!(a == b, "{settings} only KDE's:\n{:#?}\nonly ours:\n{:#?}", a.difference(&b).collect::<Vec<_>>(), b.difference(&a).collect::<Vec<_>>());
            println!("{} names are the same", a.len());
        }
    }
    Ok(())
}

/// Volume and brightness, as the panel says them
#[test]
#[ignore = "needs KDE's program: tests/services/compare.sh"]
fn same_display() -> Result<()> {
    let _turn = rules(QUICK, ABSENT)?;
    let lines = compare("volume", SCENE, |s| {
        s.wait_for("lock visible")?;
        let bus = s.world.session.connect()?;
        bus.request_name("org.kde.plasmashell")?;
        let (path, interface) = ("/org/kde/osdService", "org.kde.osdService");
        bus.emit_signal(None::<&str>, path, interface, "osdProgress", &("audio-volume-high", 40i32, 150i32, "Speakers"))?;
        bus.emit_signal(None::<&str>, path, interface, "osdText", &("input-keyboard", "Deutsch"))?;
        s.wait_again("display", 2)?;
        s.signal("TERM")
    })?;
    ensure!(lines.iter().any(|l| l == "display 40 150 Speakers true audio-volume-high"), "{lines:?}");
    Ok(())
}

/// The method that somebody has used the last time, and others that they choose
#[test]
#[ignore = "needs KDE's program: tests/services/compare.sh"]
fn same_methods() -> Result<()> {
    let _turn = rules(QUICK, ABSENT)?;
    fs::write("/etc/pam.d/kde-smartcard", "auth required questions.so two\n")?;
    fs::write("/etc/pam.d/kde-face", "auth required questions.so slow\n")?;
    let settings = "[Authenticators]\nSmartcard=true\nFace=true\nFingerprint=true\n";
    for remembered in ["", "Smartcard", "Face", "Universal2Factor", "NoSuchAuthenticator"] {
        let script = answers(&match remembered { "Smartcard" => vec!["東京", "56"], _ => vec![PASSWORD] });
        let see = |program: &str| -> Result<Vec<String>> {
            let mut screen = Screen::with(program, Scene { settings, script: &script, ..SCENE }, |w| {
                w.write("state/kscreenlockerrc", &if remembered.is_empty() { String::new() } else { format!("[Greeter]\nAuthenticator={remembered}\n") })
            })?;
            screen.all()
        };
        let (theirs, ours) = (see(KDE)?, see(OURS)?);
        ensure!(is_same(&theirs, &ours), "{remembered}: KDE's:\n{}\n\nours:\n{}", theirs.join("\n"), ours.join("\n"));
        println!("{remembered}: {}", ours[ours.len() - 1].trim().replace('\n', " "));
    }
    // Somebody starts with the password, and takes the card instead.
    let script = |takes: &str| format!("if (name === 'secret' && value && authenticator.authenticator === 0) {{ {takes}; return }}\n{}", answers(&["東京", "56"]));
    let mut seen = Vec::new();
    for program in [KDE, OURS] {
        let lines = Screen::new(program, Scene { settings, script: &script("Qt.callLater(() => authenticator.authenticator = 2)"), ..SCENE })?.all()?;
        // Ours doesn't wait for the theme to ask again, so it says earlier that it's busy.
        seen.push(lines.into_iter().filter(|l| !l.starts_with("main busy") && !l.starts_with("main state")).collect::<Vec<_>>());
    }
    ensure!(is_same(&seen[0], &seen[1]), "KDE's:\n{}\n\nours:\n{}", seen[0].join("\n"), seen[1].join("\n"));
    ensure!(seen[1][0] == "ends with 0" && seen[1].iter().any(|l| l.contains("Authenticator=Smartcard")), "{:?}", seen[1]);
    // KDE's crashes if a theme does it while it still hears about the question.
    let lines = Screen::new(OURS, Scene { settings, script: &script("authenticator.authenticator = 2"), ..SCENE })?.all()?;
    ensure!(lines[0] == "ends with 0", "{lines:?}");
    Ok(())
}

/// Whoever knows the password gets in, also where KDE's keeps them out.
#[test]
#[ignore = "tests/services/compare.sh"]
fn own_ways_in() -> Result<()> {
    let right = answers(&[PASSWORD]);
    {
        // It takes a while until PAM asks, and somebody has typed already. KDE's loses that.
        let _turn = rules(&format!("auth required questions.so slow\n{QUICK}"), ABSENT)?;
        let early = format!("if (name === 'visible') {{ authenticator.startAuthenticating(); authenticator.respond({}) }}", serde_json::to_string(PASSWORD)?);
        let mut screen = Screen::new(OURS, Scene { script: &early, ..SCENE })?;
        // This theme doesn't end the program by itself either.
        ensure!(screen.end()? == 0);
        // The question has its answer, so nobody has to hear it.
        ensure!(screen.said("main had true").len() == 1 && screen.said("main secret P").is_empty(), "{}", screen.log());
        // But not a password that was wrong before
        let late = "if (name === 'visible') { on = true; authenticator.respond('wrong') }\nif (name === 'failed') on = true";
        let mut screen = Screen::new(OURS, Scene { script: late, ..SCENE })?;
        screen.wait_for("main failed")?;
        thread::sleep(Duration::from_secs(2));
        ensure!(screen.is_running() && screen.said("main failed").len() == 1, "{}", screen.log());
    }
    {
        // A yes, and before the program is gone the lid closes. What was locked after the yes stays locked.
        let _turn = rules(QUICK, ABSENT)?;
        let stays = format!("if (name === 'visible') {{ on = true; authenticator.startAuthenticating() }}\nif (name === 'secret' && value) authenticator.respond({})", serde_json::to_string(PASSWORD)?);
        let mut screen = Screen::new(OURS, Scene { script: &stays, ..SCENE })?;
        screen.wait_for("main succeeded")?;
        screen.signal("USR1")?;
        let code = screen.end()?;
        ensure!(code == 1, "{code}: {}", screen.log());
    }
    {
        // The lid closes while PAM still thinks about the right password.
        let _turn = rules(&format!("{QUICK}auth required questions.so slow\n"), ABSENT)?;
        let once = format!("if (name === 'visible') authenticator.startAuthenticating()\nif (name === 'secret' && value) authenticator.respond({})", serde_json::to_string(PASSWORD)?);
        let mut screen = Screen::new(OURS, Scene { script: &once, ..SCENE })?;
        screen.wait_for("main secret P")?;
        thread::sleep(Duration::from_millis(200));
        screen.signal("USR1")?;
        thread::sleep(Duration::from_millis(1500));
        ensure!(screen.is_running() && screen.said("main succeeded").is_empty(), "{}", screen.log());
    }
    {
        // PAM says no without a question, and then it's fine again. KDE's gives up after a few times.
        let _turn = rules("auth required questions.so error\n", ABSENT)?;
        let mut screen = Screen::new(OURS, Scene { script: &right, ..SCENE })?;
        screen.wait_again("main failed", 7)?;
        let start = Instant::now();
        screen.wait_again("main failed", 9)?;
        ensure!(start.elapsed() > Duration::from_millis(1500), "it doesn't take a break");
        fs::write("/etc/pam.d/kde", QUICK)?;
        ensure!(screen.end()? == 0);
    }
    {
        // Something kills the worker while it waits for the password.
        let _turn = rules(QUICK, ABSENT)?;
        let script = r#"if (name === "visible") on = true
            if (name === "succeeded") Qt.quit()
            if (name === "secret" && value && ++round > 3) authenticator.respond(PASSWORD)"#.replace("PASSWORD", &serde_json::to_string(PASSWORD)?);
        let mut screen = Screen::new(OURS, Scene { script: &script, ..SCENE })?;
        for round in 1..=3 {
            screen.wait_again("main had true", 1)?;
            until("a question", || (screen.said("main secret P").len() >= round).then_some(()))?;
            for worker in screen.workers() { sh(&format!("kill -KILL {worker}"))?; }
            screen.wait_again("main failed", round)?;
        }
        ensure!(screen.end()? == 0);
    }
    {
        // An update replaces both programs, and the settings can't be written.
        let _turn = rules(QUICK, ABSENT)?;
        sh("rm -rf /run/copy; install -Dm755 /work/target/release/saphirre-lock-window /run/copy/lock-window; install -m755 /work/target/release/saphirre-lock-worker /run/copy/lock-worker")?;
        let wakes = right.replace("name === \"visible\"", "name === \"locked\"");
        let mut screen = Screen::with("/run/copy/lock-window", Scene { options: "--nolock", script: &wakes, ..SCENE }, |w| {
            sh(&format!("mount -t tmpfs -o size=4k,mode=1777 full {0}/state; ! cat /dev/zero > {0}/state/much 2>/dev/null", w.folder.display())).map(drop)
        })?;
        screen.wait_for("lock visible")?;
        sh("rm /run/copy/*; echo '#!/bin/false' > /run/copy/lock-worker; chmod 755 /run/copy/lock-worker")?;
        screen.signal("USR1")?;
        let code = screen.end()?;
        sh(&format!("umount {}/state", screen.world.folder.display()))?;
        ensure!(code == 0, "{code}: {}", screen.log());
    }
    Ok(())
}

/// A finger reader that doesn't work, and one that somebody has chosen
#[test]
#[ignore = "tests/services/compare.sh"]
fn own_readers() -> Result<()> {
    let _turn = rules(QUICK, ABSENT)?;
    let settings = "[Authenticators]\nFingerprint=true\n";
    // Without a reader, nothing happens to the password.
    let see = |program: &str| -> Result<Vec<String>> {
        let mut screen = Screen::new(program, Scene { settings, script: "if (name === 'visible') on = true", ..SCENE })?;
        screen.wait_for("finger types 0")?;
        screen.wait_for("main had true")?;
        thread::sleep(Duration::from_millis(2300));
        screen.signal("TERM")?;
        screen.all()
    };
    let (theirs, ours) = (see(KDE)?, see(OURS)?);
    ensure!(theirs == ours && !ours.iter().any(|l| l.contains("functional")), "KDE's:\n{}\n\nours:\n{}", theirs.join("\n"), ours.join("\n"));
    // Whoever has chosen it goes back to the password. With KDE's, a theme without a list keeps them out.
    let mut screen = Screen::with(OURS, Scene { settings, script: &answers(&[PASSWORD]), ..SCENE }, |w| w.write("state/kscreenlockerrc", "[Greeter]\nAuthenticator=Fingerprint\n"))?;
    let lines = screen.all()?;
    ensure!(lines[0] == "ends with 0" && lines.contains(&"list functional 1 false".into()) && lines.contains(&"main authenticator 0".into()), "{lines:?}");
    // One that needs longer to say no than KDE thinks: five times, and then it's gone.
    fs::write("/etc/pam.d/kde-fingerprint", "auth required pam_deny.so\n")?;
    let mut screen = Screen::new(OURS, Scene { settings, script: "if (name === 'visible') on = true", ..SCENE })?;
    until("the reader goes", || screen.said("finger failed").iter().any(|l| l.ends_with("false")).then_some(()))?;
    thread::sleep(Duration::from_millis(2500));
    let failed = screen.said("finger failed");
    ensure!((4..=5).contains(&failed.len()) && screen.is_running() && screen.workers().len() == 1, "{failed:?}");
    Ok(())
}

/// The theme does everything in any order. Without the right password, nothing opens the screen, and with it everything does.
#[test]
#[ignore = "tests/services/compare.sh"]
fn own_random() -> Result<()> {
    let _turn = rules(QUICK, "auth required questions.so finger\n")?;
    fs::write("/etc/pam.d/kde-smartcard", "auth required questions.so two\n")?;
    fs::write("/etc/pam.d/kde-face", "auth required questions.so slow unavailable\n")?;
    let seed = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut random = Random(seed);
    let settings = "[Authenticators]\nFingerprint=true\nSmartcard=true\nFace=true\n";
    for round in 0..12 {
        let (start, at_once) = (random.below(1 << 30), random.below(2));
        let script = format!(r#"
        const next = n => {{ round = (round * 1103515245 + 12345) % 2147483648; return Math.floor(round / 65536) % n }}
        const act = () => [() => authenticator.startAuthenticating(), () => authenticator.stopAuthenticating(), () => authenticator.cancel(),
            () => authenticator.respond("wrong"), () => authenticator.respond(""), () => authenticator.authenticator = next(5), () => Qt.quit(),
            () => authenticator.respond("東京"), () => Qt.exit(0), () => authenticator.startAuthenticating()][next(10)]()
        if (name === "begin") {{ round = {start}; if ({at_once}) for (let i = 0; i < 5; ++i) act() }}
        if (done) {{
            if (name === "failed" || name === "authenticator") {{ authenticator.authenticator = 0; authenticator.startAuthenticating() }}
            if (name === "secret" && value && authenticator.authenticator === 0) authenticator.respond({password})
            return
        }}
        if (name === "visible") clock.start()
        if (name === "tick" || next(3) === 0) act()"#, password = serde_json::to_string(PASSWORD)?);
        let more = r#"property bool done: false
    Timer { id: clock; interval: 17; repeat: true; property int count: 0; onTriggered: {
        if (++count < 200) { root.step("tick", 0); return }
        stop(); console.warn("» done"); root.done = true; authenticator.stopAuthenticating(); authenticator.authenticator = 0; root.on = true } }
    property int round: 0"#;
        let mut screen = Screen::with(OURS, Scene { settings, script: &script, ..SCENE }, |w| {
            let file = "home/.local/share/plasma/shells/test/contents/lockscreen/LockScreen.qml";
            let text = w.read(file).context("no theme")?;
            w.write(file, &text.replace("property int round: 0", more))
        })?;
        until("nothing opens it", || (!screen.said("done").is_empty() || !screen.is_running()).then_some(()))?;
        ensure!(screen.is_running(), "round {round} of seed {seed} ends too early: {}", screen.log());
        ensure!(screen.end()? == 0, "round {round} of seed {seed}: {}", screen.log());
        ensure!(screen.said("main succeeded").len() == 1);
    }
    println!("12 rounds with {seed}");
    Ok(())
}

/// Nobody else of the same user can look into the two programs, and no password stays where others see it.
#[test]
#[ignore = "needs KDE's program: tests/services/compare.sh"]
fn own_secrets() -> Result<()> {
    let _turn = rules(QUICK, ABSENT)?;
    for program in [KDE, OURS] {
        let screen = Screen::new(program, Scene { script: "if (name === 'visible') on = true", ..SCENE })?;
        screen.wait_for("main had true")?;
        let workers = screen.workers();
        ensure!(!workers.is_empty());
        for id in workers.iter().chain([&screen.child.id()]) {
            // Linux gives the files of such a program to root.
            ensure!(fs::metadata(format!("/proc/{id}/mem"))?.uid() == 0, "{program}: others can read {id}");
        }
        if program == OURS {
            ensure!(workers.len() == 1, "the reader that isn't there is still running");
            let files = sh(&format!("ls -l /proc/{}/fd | grep -c socket", workers[0]))?;
            ensure!(files.trim() == "1", "{files}");
            ensure!(sh(&format!("tr '\\0' ' ' < /proc/{}/cmdline", workers[0]))?.trim() == format!("lock-worker {} kde", screen.child.id()));
        }
        // They go with the window, also if that crashes.
        sh(&format!("kill -KILL {}", screen.child.id()))?;
        until("the workers go", || workers.iter().all(|w| !fs::read_to_string(format!("/proc/{w}/stat")).is_ok_and(|s| !s.contains(") Z "))).then_some(()))?;
    }
    // Whoever starts the worker by hand gets nothing from it.
    let _ = our_talk("kde", "anna", &[PASSWORD])?;
    for arguments in [&["1", "kde"][..], &["x", "kde"], &[], &[&std::process::id().to_string(), "sudo"]] {
        ensure!(!Command::new(WORKER).args(arguments).stdin(Stdio::null()).stderr(Stdio::null()).status()?.success(), "{arguments:?}");
    }
    Ok(())
}

/// Themes with mistakes. The plain one takes over, and nothing opens the screen.
#[test]
#[ignore = "tests/services/compare.sh"]
fn own_broken_themes() -> Result<()> {
    let _turn = rules(QUICK, ABSENT)?;
    for theme in ["", "import QtQuick\nItem {", "import QtQuick\nimport not.there\nItem {}", "import QtQuick\nQtObject {}", "import QtQuick\nItem { required property int x }"] {
        let mut screen = Screen::with(OURS, SCENE, |w| w.write("home/.local/share/plasma/shells/test/contents/lockscreen/LockScreen.qml", theme))?;
        until("the plain one", || screen.log().contains("Using built-in lock screen").then_some(()))?;
        until("the line", || screen.world.read("out").is_some_and(|o| o.starts_with("Locked at ")).then_some(()))?;
        thread::sleep(Duration::from_millis(300));
        ensure!(screen.is_running() && !screen.log().contains("Fallback.qml"), "{theme}: {}", screen.log());
        screen.signal("TERM")?;
        ensure!(screen.end()? == 1);
    }
    // A theme that isn't there, and wallpapers that aren't
    for (file, text) in [("config/plasmashellrc", "[Shell]\nShellPackage=not-there\n"), ("config/kscreenlockerrc", "[Greeter]\nWallpaperPlugin=not-there\n")] {
        let mut screen = Screen::with(OURS, SCENE, |w| w.write(file, text))?;
        until("the line", || screen.world.read("out").is_some_and(|o| o.starts_with("Locked at ")).then_some(()))?;
        thread::sleep(Duration::from_millis(500));
        ensure!(screen.is_running(), "{}", screen.log());
        screen.signal("TERM")?;
        ensure!(screen.end()? == 1);
    }
    Ok(())
}

/// Without the theme, which needs the same in both. tests/shell/lock.sh measures with it.
#[test]
#[ignore = "needs KDE's program: tests/services/compare.sh"]
fn cost() -> Result<()> {
    let _turn = rules(QUICK, "")?;
    let own = |id: u32| -> Result<u64> {
        let memory = fs::read_to_string(format!("/proc/{id}/smaps_rollup"))?;
        Ok(memory.lines().filter(|l| l.starts_with("Private")).filter_map(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).sum())
    };
    for program in [KDE, OURS, KDE, OURS] {
        let start = Instant::now();
        let mut screen = Screen::new(program, Scene { script: "if (name === 'visible') on = true", ..SCENE })?;
        until("the line", || screen.world.read("out").is_some_and(|o| o.ends_with('\n')).then_some(()))?;
        let covered = start.elapsed();
        screen.wait_for("main had true")?;
        let asks = start.elapsed();
        thread::sleep(Duration::from_secs(1));
        let workers = screen.workers().into_iter().map(own).collect::<Result<Vec<_>>>()?;
        println!("{program}: {covered:.2?} until the line, {asks:.2?} until PAM asks, {} kB, workers {workers:?} kB", own(screen.child.id())?);
        screen.signal("TERM")?;
        screen.end()?;
    }
    Ok(())
}
