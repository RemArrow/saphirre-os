//! KDE's plasmalogin and ours, with the same users, settings and passwords: tests/services/compare.sh login
//!
//! PAM and the users are real, systemd is not: there is a made-up one that writes down what it's asked for. The login screen
//! and the sessions are scripts that say what they got. Terminals only exist in the virtual machines of tests/vm.
use anyhow::{Context, Result, ensure};
use rustix::thread::{Uid, set_thread_res_uid};
use saphirre_kde::testing::{Random, World, interface};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, Permissions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, Once};
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::Connection;
use zbus::blocking::fdo::DBusProxy;
use zbus::interface;
use zbus::zvariant::OwnedObjectPath;

const KDE: &str = "/usr/bin/plasmalogin";
const OURS: &str = "/work/target/release/saphirre-login";
const NAME: &str = "org.freedesktop.DisplayManager";
const SEAT: &str = "/org/freedesktop/DisplayManager/Seat0";
const LOGIND: &str = "org.freedesktop.login1";
const PASSWORD: &str = "pä ss\"wo:rd";

fn sh(script: &str) -> Result<String> {
    let out = Command::new("sh").args(["-c", script]).stdin(Stdio::null()).output()?;
    ensure!(out.status.success(), "{script}: {}", String::from_utf8_lossy(&out.stderr));
    Ok(String::from_utf8(out.stdout)?)
}

fn until<T>(what: &str, mut get: impl FnMut() -> Option<T>) -> Result<T> {
    let start = Instant::now();
    loop {
        if let Some(got) = get() {
            return Ok(got);
        }
        ensure!(start.elapsed() < Duration::from_secs(25), "nothing after 25 seconds: {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// anna has more groups, ben's password has expired, and carl's folder doesn't exist.
fn users() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        sh("groupadd -f players; useradd -m -G players,video anna; useradd -m ben; useradd -M carl").unwrap();
        let mut child = Command::new("chpasswd").stdin(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(["anna", "ben", "carl"].map(|u| format!("{u}:{PASSWORD}\n")).concat().as_bytes()).unwrap();
        assert!(child.wait().unwrap().success());
        sh("chage -d 0 ben").unwrap();
    });
}

#[derive(Clone, Default)]
struct Known {
    /// Number, user, what opened it, state
    sessions: Vec<(String, String, String, String)>,
    is_shutting_down: bool,
    /// What it was asked to do
    calls: Vec<String>,
}

struct Manager(Arc<Mutex<Known>>);

fn path(kind: &str, name: &str) -> OwnedObjectPath { format!("/org/freedesktop/login1/{kind}/{name}").try_into().expect("path") }

#[interface(name = "org.freedesktop.login1.Manager")]
impl Manager {
    fn list_seats(&self) -> Vec<(String, OwnedObjectPath)> { vec![("seat0".into(), path("seat", "seat0"))] }

    fn get_seat(&self, name: &str) -> OwnedObjectPath { path("seat", name) }

    fn get_session(&self, name: &str) -> OwnedObjectPath { path("session", name) }

    fn list_sessions(&self) -> Vec<(String, u32, String, String, OwnedObjectPath)> {
        self.0.lock().unwrap().sessions.iter().map(|(id, user, ..)| (id.clone(), 1000, user.clone(), "seat0".into(), path("session", id))).collect()
    }

    fn unlock_session(&self, id: &str) { self.0.lock().unwrap().calls.push(format!("unlock {id}")); }

    fn activate_session(&self, id: &str) { self.0.lock().unwrap().calls.push(format!("activate {id}")); }

    #[zbus(property)]
    fn preparing_for_shutdown(&self) -> bool { self.0.lock().unwrap().is_shutting_down }

    #[zbus(signal)]
    async fn secure_attention_key(to: &zbus::object_server::SignalEmitter<'_>, seat: &str, path: OwnedObjectPath) -> zbus::Result<()>;
}

struct OneSeat(bool);

#[interface(name = "org.freedesktop.login1.Seat")]
impl OneSeat {
    #[zbus(property)]
    fn can_graphical(&self) -> bool { self.0 }

    #[zbus(property, name = "CanTTY")]
    fn can_tty(&self) -> bool { false }
}

struct OneSession {
    known: Arc<Mutex<Known>>,
    id: String,
}

#[interface(name = "org.freedesktop.login1.Session")]
impl OneSession {
    #[zbus(property)]
    fn service(&self) -> String { self.known.lock().unwrap().sessions.iter().find(|s| s.0 == self.id).map(|s| s.2.clone()).unwrap_or_default() }

    #[zbus(property)]
    fn state(&self) -> String { self.known.lock().unwrap().sessions.iter().find(|s| s.0 == self.id).map(|s| s.3.clone()).unwrap_or_default() }

    #[zbus(property)]
    fn seat(&self) -> (String, OwnedObjectPath) { ("seat0".into(), path("seat", "seat0")) }

    #[zbus(property, name = "TTY")]
    fn tty(&self) -> &str { "" }

    #[zbus(property, name = "VTNr")]
    fn number(&self) -> u32 { 0 }

    #[zbus(signal, name = "Activated")]
    async fn activated(to: &zbus::object_server::SignalEmitter<'_>) -> zbus::Result<()>;

    fn activate(&self) { self.known.lock().unwrap().calls.push(format!("activate {}", self.id)); }
}

/// The computer with one of the two programs
struct Computer {
    world: World,
    daemon: Child,
    bus: Connection,
    known: Arc<Mutex<Known>>,
    logind: Connection,
    /// The files in `seen` that somebody has read
    read: BTreeSet<String>,
}

const SCRIPT: &str = "#!/bin/sh
# Says who and where it is, and ends when somebody wants it: with a number from a file, or with SIGTERM.
kind=$1; F=FOLDER/seen/$kind-$$
{ id; pwd; echo umask $(umask); echo args \"$@\"; echo stdin $(readlink /proc/$$/fd/0); grep -E '^Sig(Blk|Ign)|^NoNew|^Cap(Eff|Prm|Inh|Amb)|^Groups' /proc/$$/status; ps -o sid= -p $$ | grep -qw $$ && echo leader; env | sort; } > $F.new
echo to the log >&2
mv $F.new $F
trap 'echo closed > $F.end; exit 0' TERM
while [ ! -e FOLDER/$kind-ends ]; do sleep 0.02; done
exit $(cat FOLDER/$kind-ends)
";

impl Computer {
    /// `settings` are for /etc/plasmalogin.conf, `sessions` are files in the folder for sessions.
    fn new(program: &str, settings: &str, sessions: &[(&str, &str)]) -> Result<Self> {
        users();
        let world = World::new("Europe/Berlin")?;
        fs::set_permissions(&world.folder, Permissions::from_mode(0o755))?;
        for folder in ["seen", "data/wayland-sessions"] {
            fs::create_dir_all(world.folder.join(folder))?;
        }
        fs::set_permissions(world.folder.join("seen"), Permissions::from_mode(0o1777))?;
        let folder = world.folder.to_string_lossy().into_owned();
        world.write("script", &SCRIPT.replace("FOLDER", &folder))?;
        fs::set_permissions(world.folder.join("script"), Permissions::from_mode(0o755))?;
        for (name, text) in sessions {
            world.write(&format!("data/wayland-sessions/{name}.desktop"), &text.replace("SCRIPT", &format!("{folder}/script session")))?;
        }
        fs::write("/etc/plasmalogin.conf", settings)?;
        // Nothing may stay from the one before.
        sh("rm -rf /run/plasmalogin /run/faillock /home/*/.local /var/lib/plasmalogin/.local; mkdir -m711 /run/plasmalogin")?;

        let (known, logind) = (Arc::new(Mutex::new(Known::default())), world.system.connect()?);
        logind.object_server().at("/org/freedesktop/login1", Manager(known.clone()))?;
        logind.object_server().at("/org/freedesktop/login1/seat/seat0", OneSeat(true))?;
        for id in ["a", "b"] {
            logind.object_server().at(path("session", id), OneSession { known: known.clone(), id: id.into() })?;
        }
        logind.request_name(LOGIND)?;
        let mut computer = Self { bus: world.system.connect()?, daemon: Command::new("true").spawn()?, world, known, logind, read: BTreeSet::new() };
        computer.start(program)?;
        Ok(computer)
    }

    fn start(&mut self, program: &str) -> Result<()> {
        self.daemon.wait()?;
        let world = &self.world;
        // systemd starts it without any groups.
        let mut command = world.command(&format!("/usr/bin/setpriv --clear-groups {program}"));
        command.env("PLASMALOGIN_GREETER_EXEC", format!("{} greeter", world.folder.join("script").display()));
        command.env("XDG_DATA_DIRS", format!("{}:/usr/share", world.folder.join("data").display())).env("LANG", "C.UTF-8").env_remove("LD_PRELOAD");
        self.daemon = command.stdout(Stdio::null()).stderr(File::options().create(true).append(true).open(world.folder.join("log"))?).spawn()?;
        let names = DBusProxy::new(&self.bus)?;
        until("the daemon", || names.name_has_owner(NAME.try_into().ok()?).ok()?.then_some(()))
    }

    fn log(&self) -> String { self.world.read("log").unwrap_or_default() }

    /// The next login screen or session that starts. Without what is different each time.
    fn next(&mut self, kind: &str) -> Result<Seen> {
        let folder = self.world.folder.join("seen");
        let start = Instant::now();
        let name = loop {
            let new = fs::read_dir(&folder)?.flatten().map(|f| f.file_name().to_string_lossy().into_owned()).find(|n| n.starts_with(kind) && !n.contains('.') && !self.read.contains(n));
            if let Some(name) = new {
                break name;
            }
            ensure!(start.elapsed() < Duration::from_secs(25), "no {kind} starts: {}", self.log());
            thread::sleep(Duration::from_millis(10));
        };
        self.read.insert(name.clone());
        let text = fs::read_to_string(folder.join(&name))?;
        let variables: BTreeMap<_, _> = text.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.to_owned(), v.to_owned())).collect();
        // Their names are different on purpose. So are the numbers of processes.
        let lines = text.lines().filter(|l| !["SDDM_SOCKET=", "INVOCATION_ID=", "SYSTEMD_EXEC_PID="].iter().any(|n| l.starts_with(n)));
        let text = lines.collect::<Vec<_>>().join("\n").replace(&*self.world.folder.to_string_lossy(), "WORLD");
        Ok(Seen { file: folder.join(name), text, variables })
    }

    /// Tells all of this kind to end.
    fn end(&self, kind: &str, code: i32) -> Result<()> { self.world.write(&format!("{kind}-ends"), &code.to_string()) }

    fn end_no_more(&self, kind: &str) -> Result<()> { Ok(fs::remove_file(self.world.folder.join(format!("{kind}-ends")))?) }

    fn calls(&self) -> Vec<String> { std::mem::take(&mut self.known.lock().unwrap().calls) }

    fn quit(&mut self) -> Result<Duration> {
        let start = Instant::now();
        sh(&format!("kill {}", self.daemon.id()))?;
        until("the end", || self.daemon.try_wait().ok().flatten())?;
        Ok(start.elapsed())
    }
}

impl Drop for Computer {
    fn drop(&mut self) {
        let _ = fs::write(self.world.folder.join("session-ends"), "0");
        let _ = fs::write(self.world.folder.join("greeter-ends"), "0");
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

struct Seen {
    file: PathBuf,
    text: String,
    variables: BTreeMap<String, String>,
}

impl Seen {
    fn is_running(&self) -> bool {
        let id = self.file.to_string_lossy().rsplit('-').next().map(str::to_owned).unwrap_or_default();
        // A process that nobody has waited for is gone as well.
        fs::read_to_string(format!("/proc/{id}/stat")).is_ok_and(|s| !s.contains(") Z "))
    }

    fn was_closed(&self) -> bool { self.file.with_extension("end").exists() }

    /// Connects as this user, the way that the login screen does.
    fn connect_as(&self, user: &str) -> Result<Window> {
        let (user, socket) = (sh(&format!("id -u {user}"))?.trim().parse()?, self.variables.get("SDDM_SOCKET").context("no socket")?.clone());
        let stream = thread::spawn(move || -> Result<UnixStream> {
            let user = Uid::from_raw(user);
            // Only this thread
            set_thread_res_uid(None::<Uid>, Some(user), None::<Uid>)?;
            Ok(UnixStream::connect(socket)?)
        }).join().expect("no panic")?;
        stream.set_read_timeout(Some(Duration::from_secs(20)))?;
        Ok(Window(stream))
    }

    fn connect(&self) -> Result<Window> {
        let mut window = self.connect_as("plasmalogin")?;
        window.0.write_all(&0u32.to_be_bytes())?;
        Ok(window)
    }
}

/// What somebody types into
struct Window(UnixStream);

fn text(text: &str) -> Vec<u8> {
    let letters: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
    [&(letters.len() as u32).to_be_bytes()[..], &letters].concat()
}

impl Window {
    fn log_in(&mut self, user: &str, password: &str, session: &str) -> Result<()> {
        Ok(self.0.write_all(&[&1u32.to_be_bytes()[..], &text(user), &text(password), &1u32.to_be_bytes(), &text(session)].concat())?)
    }

    /// The next answer. Nothing if there is none for a moment.
    fn answer(&mut self) -> Result<Option<String>> {
        let mut number = [0; 4];
        match self.0.read_exact(&mut number) {
            Err(e) if [ErrorKind::WouldBlock, ErrorKind::TimedOut, ErrorKind::UnexpectedEof, ErrorKind::ConnectionReset].contains(&e.kind()) => return Ok(None),
            other => other?,
        }
        Ok(Some(match u32::from_be_bytes(number) {
            0 => "welcome".into(),
            1 => "refused".into(),
            _ => {
                self.0.read_exact(&mut number)?;
                let mut letters = vec![0; u32::from_be_bytes(number) as usize];
                self.0.read_exact(&mut letters)?;
                String::from_utf16(&letters.as_chunks().0.iter().map(|l| u16::from_be_bytes(*l)).collect::<Vec<_>>())?
            }
        }))
    }

    /// All answers, until it has decided and is silent for a moment. PAM takes its time after a wrong password.
    fn answers(&mut self) -> Result<Vec<String>> {
        let mut all = Vec::new();
        while let Some(one) = self.answer()? {
            all.push(one);
            if ["welcome", "refused"].contains(&&*all[all.len() - 1]) {
                break;
            }
        }
        self.0.set_read_timeout(Some(Duration::from_millis(400)))?;
        while let Some(one) = self.answer()? {
            all.push(one);
        }
        self.0.set_read_timeout(Some(Duration::from_secs(20)))?;
        Ok(all)
    }
}

const PLASMA: (&str, &str) = ("plasma", "[Desktop Entry]\nName=Plasma\nExec=SCRIPT\nDesktopNames=KDE\nType=Application\n");

/// A whole evening: a wrong password, a right one, the end of the session, and the login screen again.
fn evening(program: &str) -> Result<Vec<String>> {
    let mut computer = Computer::new(program, "", &[PLASMA])?;
    let mut out = Vec::new();
    for object in ["/org/freedesktop/DisplayManager", SEAT] {
        // Only the parts that belong to it. Qt has a signal of its own in there.
        // The seat is there once systemd has told about it, a moment after the name.
        let all = until(object, || interface(&computer.bus, NAME, object).ok())?;
        out.extend(all.into_iter().filter(|l| l.starts_with(NAME)));
    }
    let screen = computer.next("greeter")?;
    out.push(screen.text.clone());
    let mut window = screen.connect()?;
    window.log_in("anna", "wrong", "plasma.desktop")?;
    // KDE's says "refused" more than once.
    out.push(format!("{}", window.answers()?.contains(&"refused".into())));
    window.log_in("nobody-is-called-like-this", PASSWORD, "plasma.desktop")?;
    out.push(format!("{}", window.answers()?.contains(&"refused".into())));
    window.log_in("anna", PASSWORD, "plasma.desktop")?;
    out.push(format!("{:?}", window.answers()?));
    let session = computer.next("session")?;
    out.push(session.text.clone());
    let start = Instant::now();
    until("the login screen goes", || (!screen.is_running()).then_some(()))?;
    // Five seconds after the session began, which was a moment before this test saw it.
    let stay = start.elapsed().as_secs_f64();
    out.push(if (3.5..=6.).contains(&stay) { "the login screen stays for about 5 s".into() } else { format!("the login screen stays for {stay:.1} s") });
    computer.end("session", 0)?;
    until("the session ends", || (!session.is_running()).then_some(()))?;
    out.push(computer.next("greeter")?.text);
    out.push(sh("cd /home/anna; find .local/share/plasmalogin -printf '%M %u %g %p\n' | sort; cat .local/share/plasmalogin/*.log")?);
    Ok(out)
}

#[test]
#[ignore = "needs KDE's program: tests/services/compare.sh"]
fn same_evening() -> Result<()> {
    let (theirs, ours) = (evening(KDE)?, evening(OURS)?);
    for (theirs, ours) in theirs.iter().zip(&ours) {
        ensure!(theirs == ours, "KDE's:\n{theirs}\n\nours:\n{ours}");
    }
    ensure!(theirs.len() == ours.len());
    println!("{}", ours.join("\n"));
    Ok(())
}

/// Settings and sessions of all kinds, and what the first person gets.
fn morning(program: &str, settings: &str, sessions: &[(&str, &str)]) -> Result<Vec<String>> {
    let mut computer = Computer::new(program, settings, sessions)?;
    // Whichever comes
    let (kind, seen) = until("somebody", || {
        let kind = fs::read_dir(computer.world.folder.join("seen")).ok()?.flatten().map(|f| f.file_name().to_string_lossy().into_owned()).find(|n| !n.contains('.'))?;
        let kind = if kind.starts_with("greeter") { "greeter" } else { "session" };
        Some((kind, computer.next(kind).ok()?))
    })?;
    let mut out = vec![kind.into(), seen.text.clone()];
    if kind == "greeter" {
        seen.connect()?.log_in("anna", PASSWORD, "one.desktop")?;
        out.push(computer.next("session")?.text);
    }
    computer.end("session", 0)?;
    out.push(computer.next("greeter")?.text);
    out.push(sh("cd /home/anna; find . -name '*.log' -printf '%M %u %g %p\n' | sort")?);
    Ok(out)
}

#[test]
#[ignore = "needs KDE's program: tests/services/compare.sh"]
fn same_settings() -> Result<()> {
    let seed = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let count = 6;
    let mut random = Random(seed);
    for round in 0..count {
        let mut settings = String::new();
        let mut add = |line: String, random: &mut Random| if random.below(3) > 0 { settings += &line };
        add(format!("[Users]\nDefaultPath={}\n", random.one(&["/usr/bin", "/usr/local/bin:/usr/bin", "/usr/bin:/opt/more"])), &mut random);
        add(format!("[Wayland]\nSessionLogFile={}\n", random.one(&["session.log", ".cache/deep/in/there.log", ".local/x.log"])), &mut random);
        for group in ["[Autologin]", "[Autologin][seat0]", "[Autologin][seat1]"] {
            let user = random.one(&["anna", "anna", ""]);
            let session = random.one(&["one", "one.desktop", "two", "missing"]);
            add(format!("{group}\nUser={user}\nSession={session}\n"), &mut random);
        }
        let names = random.one(&["DesktopNames=KDE\n", "DesktopNames=Two\n"]);
        let one = format!("[Desktop Entry]\nName=One\nName[de]=Eins\nExec=SCRIPT {}\n{names}", random.one(&["", "--fast", "a b  c", "x=y"]));
        let two = "[Desktop Entry]\nName=Two\nExec=SCRIPT second\nDesktopNames=Two\n";
        let sessions = [("one", &*one), ("two", two)];
        let (theirs, ours) = (morning(KDE, &settings, &sessions)?, morning(OURS, &settings, &sessions)?);
        ensure!(theirs == ours, "round {round} of seed {seed}: {settings}\n{one}\nKDE's:\n{}\n\nours:\n{}", theirs.join("\n"), ours.join("\n"));
    }
    println!("{count} rounds are the same");
    Ok(())
}

/// KDE's takes a session that ends with 1 for a wrong password, and nobody sees a login screen again.
#[test]
#[ignore = "tests/services/compare.sh"]
fn own_bad_end() -> Result<()> {
    for code in [0, 1, 2, 3, 4, 5, 143] {
        let mut computer = Computer::new(OURS, "", &[PLASMA])?;
        computer.next("greeter")?.connect()?.log_in("anna", PASSWORD, "plasma")?;
        computer.next("session")?;
        computer.end("session", code)?;
        computer.next("greeter").with_context(|| format!("after {code}"))?;
    }
    Ok(())
}

#[test]
#[ignore = "tests/services/compare.sh"]
fn own_reasons() -> Result<()> {
    let mut computer = Computer::new(OURS, "", &[PLASMA])?;
    let screen = computer.next("greeter")?;
    let mut window = screen.connect()?;
    let mut try_as = |user: &str, password: &str, session: &str| -> Result<Vec<String>> {
        window.log_in(user, password, session)?;
        window.answers()
    };
    // What comes last is what people see.
    let expired = try_as("ben", PASSWORD, "plasma.desktop")?;
    ensure!(expired.contains(&"refused".into()) && expired.last().is_some_and(|l| l.contains("expired")), "{expired:?}");
    for (user, session) in [("plasmalogin", "plasma.desktop"), ("", "plasma.desktop"), ("anna", "missing.desktop"), ("anna", "../../../script"), ("anna", "")] {
        ensure!(try_as(user, PASSWORD, session)? == ["refused"], "{user} {session}");
    }
    for _ in 0..3 {
        ensure!(try_as("anna", "wrong", "plasma.desktop")?[0] == "refused");
    }
    let locked = try_as("anna", PASSWORD, "plasma.desktop")?;
    ensure!(locked.contains(&"refused".into()) && locked[locked.len() - 2].contains("locked"), "{locked:?}");
    sh("faillock --user anna --reset")?;
    // His folder isn't there. The next login screen says so.
    ensure!(try_as("carl", PASSWORD, "plasma.desktop")? == ["welcome"]);
    let said = computer.next("greeter")?.connect()?.answers()?;
    ensure!(said.len() == 1 && said[0].contains("doesn't start"), "{said:?}");
    println!("{expired:?} {locked:?} {said:?}");
    Ok(())
}

/// Somebody who comes back to their session, and somebody who wants to log in next to it
#[test]
#[ignore = "tests/services/compare.sh"]
fn own_switching() -> Result<()> {
    let mut computer = Computer::new(OURS, "", &[PLASMA])?;
    let first = computer.next("greeter")?;
    let session = |id: &str, user: &str, service: &str, state: &str| (id.to_owned(), user.to_owned(), service.to_owned(), state.to_owned());
    let switch = |computer: &Computer| computer.bus.call_method(Some(NAME), SEAT, Some("org.freedesktop.DisplayManager.Seat"), "SwitchToGreeter", &());
    // One that is there already
    computer.known.lock().unwrap().sessions = vec![session("b", "plasmalogin", "plasmalogin-greeter", "online")];
    switch(&computer)?;
    until("the old one", || (computer.calls() == ["activate b"]).then_some(()))?;
    // Another one
    computer.known.lock().unwrap().sessions = vec![session("a", "anna", "plasmalogin", "online"), session("b", "plasmalogin", "plasmalogin-greeter", "closing")];
    let object = computer.logind.object_server().interface::<_, Manager>("/org/freedesktop/login1")?;
    async_io::block_on(Manager::secure_attention_key(object.signal_emitter(), "seat0", path("seat", "seat0")))?;
    let second = computer.next("greeter")?;
    let mut window = second.connect()?;
    window.log_in("anna", "wrong", "plasma.desktop")?;
    ensure!(window.answers()?[0] == "refused" && computer.calls().is_empty());
    window.log_in("anna", PASSWORD, "plasma.desktop")?;
    ensure!(window.answers()? == ["welcome"]);
    ensure!(computer.calls() == ["unlock a", "activate a"]);
    until("the second one goes", || (!second.is_running()).then_some(()))?;
    thread::sleep(Duration::from_millis(500));
    ensure!(first.is_running() && fs::read_dir(computer.world.folder.join("seen"))?.flatten().all(|f| !f.file_name().to_string_lossy().starts_with("session")));
    // A program in that session can ask as often as it wants.
    computer.known.lock().unwrap().sessions = vec![session("b", "plasmalogin", "plasmalogin-greeter", "online")];
    for _ in 0..200 {
        switch(&computer)?;
    }
    until("all of them", || computer.calls().is_empty().then_some(()))?;
    ensure!(computer.daemon.try_wait()?.is_none());
    Ok(())
}

/// The end closes everybody's session, and a new start doesn't log in without a password again.
#[test]
#[ignore = "tests/services/compare.sh"]
fn own_restart() -> Result<()> {
    let mut computer = Computer::new(OURS, "[Autologin]\nUser=anna\nSession=plasma\nRelogin=false\n", &[PLASMA])?;
    let session = computer.next("session")?;
    let took = computer.quit()?;
    ensure!(session.was_closed() && !session.is_running() && took < Duration::from_secs(3), "{took:?}");
    computer.start(OURS)?;
    let screen = computer.next("greeter")?;
    let took = computer.quit()?;
    ensure!(screen.was_closed() && took < Duration::from_secs(3), "{took:?}");
    ensure!(fs::read_dir("/run/plasmalogin")?.flatten().all(|f| f.file_name() == "seat0"), "a socket is left");
    // With this one, somebody logs in again and again, but not without a pause.
    let mut computer = Computer::new(OURS, "[Autologin]\nUser=anna\nSession=plasma\nRelogin=true\n", &[PLASMA])?;
    computer.next("session")?;
    computer.end("session", 1)?;
    computer.next("greeter")?;
    Ok(())
}

/// While the computer shuts down, there is no new login screen.
#[test]
#[ignore = "tests/services/compare.sh"]
fn own_shutdown() -> Result<()> {
    let mut computer = Computer::new(OURS, "", &[PLASMA])?;
    let screen = computer.next("greeter")?;
    screen.connect()?.log_in("anna", PASSWORD, "plasma")?;
    computer.next("session")?;
    computer.known.lock().unwrap().is_shutting_down = true;
    computer.end("session", 0)?;
    until("the login screen goes", || (!screen.is_running()).then_some(()))?;
    thread::sleep(Duration::from_secs(1));
    ensure!(fs::read_dir(computer.world.folder.join("seen"))?.flatten().filter(|f| f.path().extension().is_none()).count() == 2);
    computer.quit().map(drop)
}

/// A login screen that can't start is tried a few times, and then we give up with an error.
#[test]
#[ignore = "tests/services/compare.sh"]
fn own_no_screen() -> Result<()> {
    let mut computer = Computer::new(OURS, "", &[PLASMA])?;
    computer.end("greeter", 1)?;
    let start = Instant::now();
    let status = until("the end", || computer.daemon.try_wait().ok().flatten())?;
    let count = fs::read_dir(computer.world.folder.join("seen"))?.count();
    ensure!(status.code() == Some(1) && count == 5 && start.elapsed() > Duration::from_secs(8), "{status} after {count} and {:?}: {}", start.elapsed(), computer.log());
    // One that crashes later comes back.
    computer.end_no_more("greeter")?;
    while computer.read.len() < 5 {
        computer.next("greeter")?;
    }
    computer.start(OURS)?;
    let id = computer.next("greeter")?.file.to_string_lossy().rsplit('-').next().unwrap_or_default().to_owned();
    sh(&format!("kill -KILL {id}"))?;
    computer.next("greeter").map(drop)
}

/// Only the login screen can talk to us, and it can't do any harm.
#[test]
#[ignore = "tests/services/compare.sh"]
fn own_strangers() -> Result<()> {
    let mut computer = Computer::new(OURS, "", &[PLASMA])?;
    let screen = computer.next("greeter")?;
    ensure!(screen.connect_as("anna").is_err());
    let mut root = screen.connect_as("root")?;
    let _ = root.log_in("anna", PASSWORD, "plasma");
    ensure!(root.answer()?.is_none());
    let mut random = Random(7);
    for _ in 0..200 {
        let mut window = screen.connect_as("plasmalogin")?;
        let bytes: Vec<u8> = (0..random.below(300)).map(|_| if random.below(2) == 0 { 0 } else { random.below(256) as u8 }).collect();
        let _ = window.0.write_all(&[&[0, 0, 0, random.below(3) as u8], &*bytes].concat());
    }
    let mut window = screen.connect_as("plasmalogin")?;
    let _ = window.0.write_all(&vec![0xff; 1 << 20]);
    drop(window);
    let mut window = screen.connect()?;
    // Two at once, in pieces
    let login = [&1u32.to_be_bytes()[..], &text("anna"), &text(PASSWORD), &1u32.to_be_bytes(), &text("plasma")].concat();
    for byte in login.iter().chain(&login) {
        window.0.write_all(&[*byte])?;
    }
    let mut answers = window.answers()?;
    answers.sort();
    ensure!(answers == ["refused", "welcome"], "{answers:?}");
    computer.next("session").map(drop)
}

/// Many people, one after the other. Nothing may be left of them.
#[test]
#[ignore = "tests/services/compare.sh"]
fn own_many() -> Result<()> {
    let mut computer = Computer::new(OURS, "", &[PLASMA])?;
    let id = computer.daemon.id();
    let files = || fs::read_dir(format!("/proc/{id}/fd")).map_or(0, Iterator::count);
    let children = || sh(&format!("ps --ppid {id} -o pid= | wc -l")).unwrap_or_default().trim().to_owned();
    let mut before = None;
    for _ in 0..15 {
        let screen = computer.next("greeter")?;
        // The last one has ended before the next one starts.
        let now = (files(), children());
        ensure!(before.get_or_insert_with(|| now.clone()) == &now, "{before:?} {now:?}");
        screen.connect()?.log_in("anna", PASSWORD, "plasma")?;
        computer.next("session")?;
        computer.end("session", 0)?;
        until("the login screen goes", || (!screen.is_running()).then_some(()))?;
        computer.end_no_more("session")?;
    }
    Ok(())
}

#[test]
#[ignore = "needs KDE's program: tests/services/compare.sh"]
fn cost() -> Result<()> {
    for program in [KDE, OURS] {
        let mut computer = Computer::new(program, "", &[PLASMA])?;
        let start = Instant::now();
        let screen = computer.next("greeter")?;
        let first = start.elapsed();
        let start = Instant::now();
        screen.connect()?.log_in("anna", PASSWORD, "plasma")?;
        computer.next("session")?;
        let login = start.elapsed();
        until("the login screen goes", || (!screen.is_running()).then_some(()))?;
        let own = |id: u32| -> Result<u64> {
            let memory = fs::read_to_string(format!("/proc/{id}/smaps_rollup"))?;
            Ok(memory.lines().filter(|l| l.starts_with("Private")).filter_map(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).sum())
        };
        let helper = sh(&format!("ps --ppid {} -o pid= | tail -1", computer.daemon.id()))?.trim().parse()?;
        println!("{program}: {} kB, and {} kB for a session; {first:?} until the login screen, {login:?} until the session", own(computer.daemon.id())?, own(helper)?);
    }
    Ok(())
}

/// A terminal matters to PAM already during authentication and account checks.
#[test]
#[ignore = "tests/services/compare.sh"]
fn own_terminal_at_authentication() -> Result<()> {
    use saphirre_login::words::{Kind, Order};
    // Stop after authentication, before opening the terminal. No users or real terminals needed.
    fs::write("/etc/pam.d/plasmalogin", "auth required pam_exec.so log=/run/terminal /usr/bin/env\nauth required pam_permit.so\naccount required pam_permit.so\n")?;
    let order = Order { kind: Kind::Password, user: "example".into(), password: String::new().into(), command: None,
        variables: BTreeMap::from([("XDG_VTNR".into(), "8".into())]), namespaces: Vec::new(), log: String::new() };
    let (mut ours, theirs) = UnixStream::pair()?;
    let mut child = Command::new(OURS).arg("open").stdin(Stdio::from(std::os::fd::OwnedFd::from(theirs))).spawn()?;
    writeln!(ours, "{}", serde_json::to_string(&order)?)?;
    ensure!(child.wait()?.success());
    let got = fs::read_to_string("/run/terminal")?;
    ensure!(got.lines().any(|l| l == "PAM_TTY=/dev/tty8"), "{got}");
    Ok(())
}

/// The groups have to be in place for PAM, too. KDE sets them only in the child.
#[test]
#[ignore = "tests/services/compare.sh"]
fn own_groups() -> Result<()> {
    let mut computer = Computer::new(OURS, "", &[PLASMA])?;
    let mut window = computer.next("greeter")?.connect()?;
    sh("echo 'session required pam_exec.so type=open_session log=/run/groups /usr/bin/id -Gn' >> /etc/pam.d/plasmalogin")?;
    window.log_in("anna", PASSWORD, "plasma")?;
    computer.next("session")?;
    let groups = fs::read_to_string("/run/groups")?;
    ensure!(groups.contains("players") && groups.contains("video"), "{groups}");
    Ok(())
}

/// The session scripts end in an unquoted exec. The command must keep its arguments.
#[test]
#[ignore = "tests/services/compare.sh"]
fn own_command() -> Result<()> {
    let mut computer = Computer::new(OURS, "", &[("one", "[Desktop Entry]\nName=One\nExec=SCRIPT \"two words\" 50%%\n")])?;
    computer.next("greeter")?.connect()?.log_in("anna", PASSWORD, "one")?;
    let session = computer.next("session")?;
    ensure!(session.text.contains("args session two words 50%\n"), "{}", session.text);
    Ok(())
}

#[test]
#[ignore = "tests/services/compare.sh"]
fn own_cancel_shutdown() -> Result<()> {
    let mut computer = Computer::new(OURS, "", &[PLASMA])?;
    let first = computer.next("greeter")?;
    computer.known.lock().unwrap().is_shutting_down = true;
    computer.end("greeter", 0)?;
    until("first ends", || (!first.is_running()).then_some(()))?;
    thread::sleep(Duration::from_millis(500));
    computer.end_no_more("greeter")?;
    computer.known.lock().unwrap().is_shutting_down = false;
    computer.next("greeter").map(drop)
}

#[test]
#[ignore = "tests/services/compare.sh"]
fn own_logind_restart() -> Result<()> {
    // The graphics card appears while logind is away. No session has to open.
    let world = World::new("Europe/Berlin")?;
    let logind = world.system.connect()?;
    logind.object_server().at("/org/freedesktop/login1", Manager(Arc::default()))?;
    let path = "/org/freedesktop/login1/seat/seat0";
    logind.object_server().at(path, OneSeat(false))?;
    logind.request_name(LOGIND)?;
    let mut daemon = world.command(OURS).spawn()?;
    let check = || -> Result<()> {
        let names = DBusProxy::new(&logind)?;
        until("the daemon", || names.name_has_owner(NAME.try_into().ok()?).ok()?.then_some(()))?;
        let manager = zbus::blocking::Proxy::new(&logind, NAME, "/org/freedesktop/DisplayManager", "org.freedesktop.DBus.Properties")?;
        let seats = || -> Result<Vec<OwnedObjectPath>> { Ok(manager.call::<_, _, zbus::zvariant::OwnedValue>("Get", &(NAME, "Seats"))?.try_into()?) };
        ensure!(seats()?.is_empty());
        logind.release_name(LOGIND)?;
        let seat = logind.object_server().interface::<_, OneSeat>(path)?;
        seat.get_mut().0 = true;
        logind.request_name(LOGIND)?;
        thread::sleep(Duration::from_secs(1));
        ensure!(seats()?.len() == 1, "no seat after logind came back");
        seat.get_mut().0 = false;
        async_io::block_on(seat.get().can_graphical_changed(seat.signal_emitter()))?;
        thread::sleep(Duration::from_millis(500));
        ensure!(seats()?.is_empty());
        Ok(())
    };
    let result = check();
    let _ = daemon.kill();
    daemon.wait()?;
    result
}

/// Waiting at the login screen doesn't make a session that crashes a long one.
#[test]
#[ignore = "tests/services/compare.sh"]
fn own_short_session() -> Result<()> {
    let mut computer = Computer::new(OURS, "", &[PLASMA])?;
    let mut window = computer.next("greeter")?.connect()?;
    fs::write("/etc/plasmalogin.conf", "[Autologin]\nUser=anna\nSession=plasma\nRelogin=true\n")?;
    thread::sleep(Duration::from_secs(21));
    window.log_in("anna", PASSWORD, "plasma")?;
    computer.next("session")?;
    computer.end("session", 1)?;
    computer.next("greeter")?;
    ensure!(computer.read.len() == 3 && fs::read_dir(computer.world.folder.join("seen"))?.flatten().filter(|f| f.path().extension().is_none()).count() == 3);
    Ok(())
}
