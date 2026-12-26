// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Our password agent next to KDE's. Only for tests/services/compare.sh, which sets everything up. Each has a screen of its
//! own, and gets the same requests, the same keys and the same answers from the program that checks passwords.
//! Different on purpose: what an action is called comes in the person's language. People are in the order that polkit gives
//! them; in KDE's it is random, unless a variable fixes it. If polkit names nobody, it gets an answer. In the first
//! window of KDE's, the controls speak English. It shows no ID for actions that polkit doesn't list.
use anyhow::{Context, Result, ensure};
use saphirre_kde::testing::{Random, World};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::*;
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use zbus::blocking::{Connection, connection};
use zbus::message::Header;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
use zbus::interface;

const PROGRAMS: [&str; 2] = ["/usr/lib/polkit-kde-authentication-agent-1", "/run/ours/polkit-agent"];
const NAME: &str = "org.kde.polkit-kde-authentication-agent-1";
const AGENT: &str = "org.freedesktop.PolicyKit1.AuthenticationAgent";
const PATH: &str = "/org/kde/PolicyKit1/AuthenticationAgent";
const SIZE: (u16, u16) = (800, 500);
const PARENTS: [Window; 2] = [0x20_0000, 0x20_0001];

type Log = Arc<Mutex<Vec<String>>>;
type Action = (String, String, String, String, String, String, u32, u32, u32, HashMap<String, String>);

/// polkit, as far as an agent sees it.
struct Authority {
    log: Log,
    agent: Arc<Mutex<Option<String>>>,
    /// How often it doesn't want one.
    refuse: Arc<AtomicUsize>,
}

fn actions() -> Vec<Action> {
    let action = |id: &str, what: &str, vendor: &str, url: &str| (id.into(), what.into(), "message".into(), vendor.into(), url.into(), "icon".into(), 0, 0, 0, HashMap::new());
    vec![
        action("org.example.install", "Install <b>software</b> & more", "Example", "https://example.org/a?b=c"),
        action("org.example.time", "Die Uhr stellen", "", ""),
        action("org.example.disk", "A description that is so long that it needs far more room than the window has, whatever the font is, and goes on and on", "Größe & Co", "example"),
    ]
}

#[interface(name = "org.freedesktop.PolicyKit1.Authority")]
impl Authority {
    fn register_authentication_agent(&self, #[zbus(header)] header: Header<'_>, subject: (String, HashMap<String, OwnedValue>), locale: String, path: String) -> zbus::fdo::Result<()> {
        if self.refuse.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1)).is_ok() {
            return Err(zbus::fdo::Error::Failed("not yet".into()));
        }
        self.log.lock().unwrap().push(format!("registered {} {:?} {locale} {path}", subject.0, subject.1));
        *self.agent.lock().unwrap() = header.sender().map(ToString::to_string);
        Ok(())
    }

    fn unregister_authentication_agent(&self, _subject: (String, HashMap<String, OwnedValue>), _path: String) {}

    fn enumerate_actions(&self, _locale: String) -> Vec<Action> { actions() }

    #[zbus(property)]
    fn backend_name(&self) -> &str { "js" }

    #[zbus(property)]
    fn backend_version(&self) -> &str { "128" }

    #[zbus(property)]
    fn backend_features(&self) -> u32 { 1 }
}

struct Login;

#[interface(name = "org.freedesktop.login1.Manager")]
impl Login {
    fn get_session(&self, name: String) -> OwnedObjectPath {
        assert_eq!(name, "auto");
        ObjectPath::from_static_str_unchecked("/org/freedesktop/login1/session/_37").into()
    }
}

struct Session;

#[interface(name = "org.freedesktop.login1.Session")]
impl Session {
    #[zbus(property)]
    fn id(&self) -> &str { "7" }
}

/// What the program that checks passwords does in one conversation.
#[derive(Clone, Debug)]
enum Step {
    Say(&'static str),
    Ask(&'static str),
    /// Until the test goes on, so that it can see the window in the meantime.
    Think,
    /// Right if every answer was.
    Judge,
    End(&'static str),
}

struct Plan {
    /// One for every conversation, the last one again and again.
    conversations: Vec<Vec<Step>>,
    started: usize,
    log: Log,
    open: Arc<AtomicUsize>,
    thinking: Arc<AtomicBool>,
}

/// By cookie.
fn plans() -> &'static Mutex<HashMap<String, Plan>> {
    static ALL: OnceLock<Mutex<HashMap<String, Plan>>> = OnceLock::new();
    ALL.get_or_init(Mutex::default)
}

/// Everything answers at the one place where agents look.
fn helper() -> Result<()> {
    static ONCE: OnceLock<Result<(), String>> = OnceLock::new();
    let start = || -> Result<()> {
        std::fs::create_dir_all("/run/polkit")?;
        std::fs::create_dir_all("/run/systemd/users")?;
        // KDE's looks here for the session of its user, whom it knows from the name of its control group.
        let group = std::fs::read_to_string("/proc/self/cgroup")?;
        let user = group.split("user-").nth(1).and_then(|g| g.split('.').next()).unwrap_or("0");
        std::fs::write(format!("/run/systemd/users/{user}"), "STATE=active\nDISPLAY=7\n")?;
        // Without a real one there are no translations.
        ensure!(Command::new("localedef").args(["-i", "en_US", "-f", "UTF-8", "en_US.UTF-8"]).status()?.success(), "no locale");
        std::fs::create_dir_all("/run/ours")?;
        for name in ["polkit-agent", "polkit-window"] {
            std::fs::copy(format!("/work/target/release/saphirre-{name}"), format!("/run/ours/{name}"))?;
        }
        let mut people = std::fs::OpenOptions::new().append(true).open("/etc/passwd")?;
        writeln!(people, "ada:x:1000:1000:Ada Löve & <i>Co</i>,Room 1,123:/home/ada:/bin/bash\nplain:x:1001:1001::/home/plain:/bin/bash")?;
        let listener = UnixListener::bind("/run/polkit/agent-helper.socket")?;
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                thread::spawn(move || converse(stream));
            }
        });
        Ok(())
    };
    ONCE.get_or_init(|| start().map_err(|e| format!("{e:#}"))).clone().map_err(anyhow::Error::msg)
}

fn converse(mut stream: UnixStream) -> Result<()> {
    let mut lines = BufReader::new(stream.try_clone()?).lines();
    let mut read = || lines.next().and_then(Result::ok);
    let (Some(login), Some(cookie)) = (read(), read()) else { return Ok(()) };
    let (steps, log, open, thinking) = {
        let mut all = plans().lock().unwrap();
        let plan = all.get_mut(&cookie).context("unknown cookie")?;
        plan.started += 1;
        (plan.conversations[plan.started.min(plan.conversations.len()) - 1].clone(), plan.log.clone(), plan.open.clone(), plan.thinking.clone())
    };
    open.fetch_add(1, Ordering::Relaxed);
    let result = answer(&mut stream, steps, read, &thinking, |text| log.lock().unwrap().push(text), &login);
    // Until the agent hangs up, too.
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = std::io::copy(&mut stream, &mut std::io::sink());
    open.fetch_sub(1, Ordering::Relaxed);
    result
}

fn answer(stream: &mut UnixStream, steps: Vec<Step>, mut read: impl FnMut() -> Option<String>, thinking: &AtomicBool, note: impl Fn(String), login: &str) -> Result<()> {
    // At once, like polkit's own. Its library gives up when it finds half a line.
    let mut say = |text: &str| stream.write_all(format!("{text}\n").as_bytes());
    note(format!("check {login}"));
    let mut right = true;
    for step in steps {
        match step {
            Step::Say(text) => say(text)?,
            Step::Ask(text) => {
                say(text)?;
                let Some(answer) = read() else { return Ok(()) };
                right &= answer == "right";
                note(format!("answer {answer:?}"));
            }
            Step::Think => {
                thinking.store(true, Ordering::Relaxed);
                while thinking.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(5));
                }
            }
            Step::Judge => say(if right { "SUCCESS" } else { "FAILURE" })?,
            Step::End("") => {}
            Step::End(text) => say(text)?,
        }
    }
    Ok(())
}

struct Side {
    world: World,
    /// Of the agent and of polkit.
    session: Connection,
    system: Connection,
    agent: Arc<Mutex<Option<String>>>,
    refuse: Arc<AtomicUsize>,
    log: Log,
    /// Checks that have not ended.
    open: Arc<AtomicUsize>,
    /// The program that checks waits for the test.
    thinking: Arc<AtomicBool>,
    /// Requests without an answer.
    waiting: Arc<AtomicUsize>,
    server: Child,
    x: RustConnection,
    root: Window,
    /// Which key makes which letter.
    keys: HashMap<u32, u8>,
}

impl Drop for Side {
    fn drop(&mut self) {
        self.world.stop();
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

fn wait<T>(what: &str, mut ready: impl FnMut() -> Result<Option<T>>) -> Result<T> {
    let start = Instant::now();
    loop {
        if let Some(out) = ready()? {
            return Ok(out);
        }
        ensure!(start.elapsed() < Duration::from_secs(15), "waited for {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

impl Side {
    fn start(program: &str, language: &str, preload: &str) -> Result<Self> {
        helper()?;
        let mut world = World::new("UTC")?;
        // Nothing blinks, so that pictures can be the same.
        world.write("config/kdeglobals", "[KDE]\nCursorBlinkRate=0\n")?;
        // One at a time, or two try the same number, and one removes the other's socket.
        static STARTING: Mutex<()> = Mutex::new(());
        let starting = STARTING.lock().unwrap();
        let mut server = Command::new("Xvfb").args(["-displayfd", "1", "-screen", "0", &format!("{}x{}x24", SIZE.0, SIZE.1), "-nolisten", "tcp", "-noreset"]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let mut number = String::new();
        BufReader::new(server.stdout.take().context("no output")?).read_line(&mut number)?;
        drop(starting);
        let display = format!(":{}", number.trim());
        let (x, screen) = x11rb::connect(Some(&display))?;
        let root = x.setup().roots[screen].root;
        // Of programs that need a password. The first connection gets the same numbers on both.
        for parent in PARENTS {
            ensure!(x.generate_id()? == parent, "the windows have other numbers");
            x.create_window(0, parent, root, 0, 0, 9, 9, 0, WindowClass::INPUT_OUTPUT, 0, &CreateWindowAux::new())?.check()?;
        }
        let (first, last) = (x.setup().min_keycode, x.setup().max_keycode);
        let map = x.get_keyboard_mapping(first, last - first + 1)?.reply()?;
        let keys = map.keysyms.chunks(map.keysyms_per_keycode.into()).zip(first..).map(|(k, code)| (k[0], code)).collect();
        world.variables = [("DISPLAY", &*display), ("QT_QPA_PLATFORM", "xcb"), ("QT_QUICK_BACKEND", "software"), ("LANG", "en_US.UTF-8"), ("LANGUAGE", language), ("QT_HASH_SEED", "0"), ("LD_PRELOAD", preload)].map(|(k, v)| (k.into(), v.into())).into();
        let (log, agent, refuse) = (Log::default(), Arc::default(), Arc::default());
        let system = connection::Builder::address(&*world.system.address)?
            .serve_at("/org/freedesktop/PolicyKit1/Authority", Authority { log: log.clone(), agent: Arc::clone(&agent), refuse: Arc::clone(&refuse) })?
            .serve_at("/org/freedesktop/login1", Login)?
            .serve_at("/org/freedesktop/login1/session/_37", Session)?
            .name("org.freedesktop.PolicyKit1")?
            .name("org.freedesktop.login1")?
            .build()?;
        let session = world.start(program, NAME)?;
        wait("the agent", || Ok(agent.lock().unwrap().clone()))?;
        Ok(Self { world, session, system, agent, refuse, log, open: Arc::default(), thinking: Arc::default(), waiting: Arc::default(), server, x, root, keys })
    }

    /// Ask for the password. The answer lands in the log.
    fn request(&self, action: &str, message: &str, cookie: &str, people: &[(&str, u32)]) {
        let (bus, to, log) = (self.system.clone(), self.agent.lock().unwrap().clone().unwrap_or_default(), self.log.clone());
        let body = (action.to_owned(), message.to_owned(), "icon".to_owned(), HashMap::from([("polkit.caller-pid".to_owned(), "1".to_owned())]), cookie.to_owned(),
            people.iter().map(|(kind, id)| ((*kind).to_owned(), HashMap::from([(if *kind == "unix-group" { "gid" } else { "uid" }.to_owned(), Value::from(*id).try_to_owned().unwrap())]))).collect::<Vec<(String, HashMap<String, OwnedValue>)>>());
        let waiting = self.waiting.clone();
        waiting.fetch_add(1, Ordering::Relaxed);
        thread::spawn(move || {
            let reply = bus.call_method(Some(&*to), PATH, Some(AGENT), "BeginAuthentication", &body);
            log.lock().unwrap().push(match reply {
                Ok(_) => "reply: done".into(),
                Err(zbus::Error::MethodError(name, text, _)) => format!("reply: {name} {text:?}"),
                Err(e) => format!("reply: {e}"),
            });
            waiting.fetch_sub(1, Ordering::Relaxed);
        });
    }

    fn plan(&self, cookie: &str, conversations: Vec<Vec<Step>>) { plans().lock().unwrap().insert(cookie.into(), Plan { conversations, started: 0, log: self.log.clone(), open: self.open.clone(), thinking: self.thinking.clone() }); }

    fn ask_for_password(&self, cookie: &str) { self.plan(cookie, vec![vec![Step::Ask("PAM_PROMPT_ECHO_OFF Password: "), Step::Judge]]); }

    fn windows(&self) -> Result<Vec<Window>> {
        let all = self.x.query_tree(self.root)?.reply()?.children;
        Ok(all.into_iter().filter(|w| {
            let looks = self.x.get_window_attributes(*w).ok().and_then(|c| c.reply().ok());
            looks.is_some_and(|a| a.map_state == MapState::VIEWABLE && a.class == WindowClass::INPUT_OUTPUT)
        }).collect())
    }

    fn picture(&self) -> Result<Vec<u8>> { Ok(self.x.get_image(ImageFormat::Z_PIXMAP, self.root, 0, 0, SIZE.0, SIZE.1, !0)?.reply()?.data) }

    /// For people who want to know what it looks like.
    fn save(&self, name: &str) -> Result<()> {
        let mut file = std::fs::File::create(format!("/work/agent-{name}.ppm"))?;
        writeln!(file, "P6 {} {} 255", SIZE.0, SIZE.1)?;
        let points: Vec<u8> = self.picture()?.chunks(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
        Ok(file.write_all(&points)?)
    }

    fn focus(&self) -> Result<()> {
        if let Some(w) = self.windows()?.last() {
            self.x.set_input_focus(InputFocus::PARENT, *w, x11rb::CURRENT_TIME)?;
        }
        Ok(self.x.flush()?)
    }

    fn press(&self, key: u32, with_shift: bool) -> Result<()> {
        let code = |k: u32| self.keys.get(&k).copied().context("no such key");
        let event = |kind: u8, code: u8| -> Result<()> { Ok(self.x.xtest_fake_input(kind, code, 0, self.root, 0, 0, 0)?.check()?) };
        if with_shift {
            event(KEY_PRESS_EVENT, code(0xffe1)?)?;
        }
        event(KEY_PRESS_EVENT, code(key)?)?;
        event(KEY_RELEASE_EVENT, code(key)?)?;
        if with_shift {
            event(KEY_RELEASE_EVENT, code(0xffe1)?)?;
        }
        Ok(())
    }

    fn write(&self, text: &str) -> Result<()> { text.chars().try_for_each(|c| self.press(c.into(), false)) }
}

const ENTER: u32 = 0xff0d;
const TAB: u32 = 0xff09;
const ESCAPE: u32 = 0xff1b;
const DOWN: u32 = 0xff54;
const UP: u32 = 0xff52;
const SPACE: u32 = 0x20;

impl Step {
    fn some(r: &mut Random) -> Vec<Self> {
        let say = |r: &mut Random| Self::Say(r.one(&["PAM_TEXT_INFO Put your finger on the sensor", "PAM_ERROR_MSG Gesperrt f\\303\\274r 10\\tMinuten", "PAM_TEXT_INFO <b>\\\"a\\\\b\\\"</b>\\nsecond line", "PAM_ERROR_MSG "]));
        let mut out: Vec<Self> = (0..r.one(&[0, 0, 0, 1, 2])).map(|_| say(r)).collect();
        for _ in 0..r.one(&[1, 1, 1, 1, 1, 2, 0]) {
            out.push(Self::Ask(r.one(&["PAM_PROMPT_ECHO_OFF Password: ", "PAM_PROMPT_ECHO_ON Code\\072"])));
            if r.below(4) == 0 {
                out.push(say(r));
            }
        }
        if r.below(3) == 0 {
            out.push(Self::Think);
        }
        out.push(r.one(&[Self::Judge, Self::Judge, Self::Judge, Self::Judge, Self::Judge, Self::End("FAILURE"), Self::End(""), Self::End("Nonsense"), Self::End("SUCCESS")]));
        out
    }
}

#[derive(Clone, Copy, Debug)]
enum Act {
    Wrong,
    Right,
    Empty,
    Escape,
    Close,
    /// polkit doesn't want to know any more.
    Withdraw,
    WithdrawOther,
    /// Another program needs a password, too.
    Another,
    /// With the mouse, on the same place.
    Click(i16, i16),
    Key(u32),
    /// The way back.
    ShiftTab,
    /// A program says which window it is.
    Parent(&'static str),
    Token,
    /// The program that checks has thought about it.
    GoOn,
}

impl Act {
    fn parent(r: &mut Random) -> Self { Self::Parent(r.one(&["2097152", "0x200000", "", "nonsense", "77"])) }

    fn some(r: &mut Random) -> Vec<Self> {
        let click = Self::Click(r.below(640) as i16, r.below(200) as i16);
        let key = Self::Key(r.one(&[TAB, SPACE, DOWN, UP, 'x'.into()]));
        // Another person, with the link above the password.
        let switch: Vec<Self> = [Self::ShiftTab, Self::Key(SPACE)].into_iter().chain((0..=r.below(3)).map(|_| Self::Key(DOWN))).chain([Self::Key(ENTER)]).collect();
        if r.below(5) == 0 {
            return switch;
        }
        let parent = Self::parent(r);
        vec![r.one(&[Self::Wrong, Self::Wrong, Self::Wrong, Self::Wrong, Self::Right, Self::Right, Self::Right, Self::Empty, Self::Escape, Self::Close, Self::Withdraw, Self::WithdrawOther, Self::Another, click, click, key, key, key, Self::ShiftTab, parent, Self::Token])]
    }

    fn act(self, side: &Side, cookie: &str, action: &str) -> Result<()> {
        let agent = side.agent.lock().unwrap().clone().unwrap_or_default();
        let withdraw = |cookie: &str| {
            let reply = side.system.call_method(Some(&*agent), PATH, Some(AGENT), "CancelAuthentication", &cookie);
            // The cookies aren't the same.
            side.log.lock().unwrap().push(format!("reply: withdrawn {:?}", reply.map(drop).map_err(|e| e.to_string().replace("ours", "").replace("theirs", ""))));
        };
        let hint = |method: &str, what: &str| side.session.call_method(Some(NAME), "/org/kde/Polkit1AuthAgent", Some("org.kde.Polkit1AuthAgent"), method, &(action, what)).map(drop);
        match self {
            Self::Wrong => side.write("wrong").and_then(|()| side.press(ENTER, false))?,
            Self::Right => side.write("right").and_then(|()| side.press(ENTER, false))?,
            Self::Empty => side.press(ENTER, false)?,
            Self::Escape => side.press(ESCAPE, false)?,
            Self::Close => {
                let atom = |name: &str| -> Result<Atom> { Ok(side.x.intern_atom(false, name.as_bytes())?.reply()?.atom) };
                if let Some(w) = side.windows()?.first() {
                    let event = ClientMessageEvent::new(32, *w, atom("WM_PROTOCOLS")?, [atom("WM_DELETE_WINDOW")?, 0, 0, 0, 0]);
                    side.x.send_event(false, *w, EventMask::NO_EVENT, event)?.check()?;
                }
            }
            Self::Withdraw => withdraw(cookie),
            Self::WithdrawOther => withdraw("nobody"),
            Self::Another => side.request("org.example.time", "Another one", "another", &[("unix-user", 0)]),
            Self::Click(x, y) => {
                // The pointer goes into a corner afterwards.
                for (kind, detail, x, y) in [(MOTION_NOTIFY_EVENT, 0, x, y), (BUTTON_PRESS_EVENT, 1, x, y), (BUTTON_RELEASE_EVENT, 1, x, y), (MOTION_NOTIFY_EVENT, 0, SIZE.0 as i16 - 1, SIZE.1 as i16 - 1)] {
                    side.x.xtest_fake_input(kind, detail, 0, side.root, x, y, 0)?.check()?;
                }
            }
            Self::Key(key) => side.press(key, false)?,
            Self::ShiftTab => side.press(TAB, true)?,
            Self::Parent(handle) => {
                hint("setWindowHandleForAction", handle)?;
                side.session.call_method(Some(NAME), "/org/kde/Polkit1AuthAgent", Some("org.kde.Polkit1AuthAgent"), "setWIdForAction", &("org.example.disk", u64::from(PARENTS[1])))?;
            }
            Self::Token => hint("setActivationTokenForAction", "token")?,
            Self::GoOn => side.thinking.store(false, Ordering::Relaxed),
        }
        Ok(())
    }
}

/// All there is to see: what was said, the windows with their properties, and the screen.
#[derive(PartialEq)]
struct Look {
    checks: Vec<String>,
    replies: Vec<String>,
    windows: Vec<String>,
    picture: Vec<u8>,
}

impl Look {
    fn at(side: &Side) -> Result<Self> {
        let log = side.log.lock().unwrap().clone();
        let (mut replies, checks): (Vec<_>, Vec<_>) = log.into_iter().partition(|l| l.starts_with("reply"));
        // They come on different ways.
        replies.sort();
        let mut windows = Vec::new();
        for w in side.windows()? {
            // It can be gone already.
            let (Ok(g), Ok(all)) = (side.x.get_geometry(w)?.reply(), side.x.list_properties(w)?.reply()) else { continue };
            let mut about = vec![format!("{}x{} at {},{}", g.width, g.height, g.x, g.y)];
            for a in all.atoms {
                let Ok(name) = side.x.get_atom_name(a)?.reply() else { continue };
                let name = String::from_utf8(name.name)?;
                if matches!(&*name, "_NET_WM_PID" | "WM_CLIENT_LEADER" | "_NET_WM_USER_TIME" | "_NET_WM_USER_TIME_WINDOW" | "_NET_WM_SYNC_REQUEST_COUNTER" | "WM_COMMAND" | "WM_HINTS" | "WM_PROTOCOLS" | "SM_CLIENT_ID" | "WM_CLASS") {
                    continue;
                }
                let Ok(p) = side.x.get_property(false, w, a, AtomEnum::ANY, 0, 200)?.reply() else { continue };
                // The first of the hints says whether the place was chosen by a person, which changes with the moment.
                let skip = if name == "WM_NORMAL_HINTS" { 4 } else { 0 };
                about.push(format!("{name}={:?}", String::from_utf8_lossy(p.value.get(skip..).unwrap_or_default())));
            }
            about[1..].sort();
            windows.push(about.join(" "));
        }
        Ok(Self { checks, replies, windows, picture: side.picture()? })
    }

    fn over(&self) -> bool { self.windows.is_empty() && self.replies.iter().any(|l| l == "reply: done" || l.contains("Error.Failed")) }

    fn difference(&self, ours: &Self) -> Option<String> {
        if self.checks != ours.checks {
            return Some(format!("checks {:#?} {:?}, ours {:#?} {:?}", self.checks, self.replies, ours.checks, ours.replies));
        }
        if self.replies != ours.replies {
            return Some(format!("replies {:#?}, ours {:#?}", self.replies, ours.replies));
        }
        if self.windows != ours.windows {
            return Some(format!("windows {:#?}, ours {:#?}", self.windows, ours.windows));
        }
        let points = self.picture.chunks(4).zip(ours.picture.chunks(4)).filter(|(a, b)| a != b).count();
        (points > 0).then(|| format!("{points} points of the picture"))
    }
}

/// Wait until nothing moves any more.
fn quiet(sides: &[Side; 2]) -> Result<[Look; 2]> {
    let look = || -> Result<[Look; 2]> { Ok([Look::at(&sides[0])?, Look::at(&sides[1])?]) };
    let start = Instant::now();
    let (mut last, mut since) = (look()?, Instant::now());
    loop {
        thread::sleep(Duration::from_millis(40));
        let now = look()?;
        if now != last {
            (last, since) = (now, Instant::now());
        }
        // If they aren't the same yet, one may only be slower.
        let enough = if last[0].difference(&last[1]).is_none() { 350 } else { 2500 };
        if since.elapsed() > Duration::from_millis(enough) || start.elapsed() > Duration::from_secs(20) {
            return Ok(last);
        }
    }
}

fn both<T: Send>(work: impl Fn(usize) -> Result<T> + Sync) -> Result<[T; 2]> {
    let (a, b) = thread::scope(|s| {
        let a = s.spawn(|| work(0));
        (a.join(), work(1))
    });
    Ok([a.map_err(|_| anyhow::anyhow!("KDE's side ended"))?.context("KDE's")?, b.context("ours")?])
}

static REQUESTS: AtomicUsize = AtomicUsize::new(0);
const WHO: [&str; 2] = ["theirs", "ours"];

/// A few requests, one after the other. Returns how many things people did.
fn one_computer(seed: u64) -> Result<usize> {
    let mut r = Random(seed * 7919 + 3);
    (0..5).for_each(|_| _ = r.below(2));
    let language = ["", "de", "fr", "ja", "pt_BR"][seed as usize % 5];
    // Then KDE's has the translations for its first window, too.
    let sides = both(|n| Side::start(PROGRAMS[n], language, ["libKirigami.so.6", ""][n]))?;
    let (mut done, mut story) = (0, Vec::new());
    for _ in 0..4 {
        let conversations: Vec<_> = (0..1 + r.below(4)).map(|_| Step::some(&mut r)).collect();
        let people: Vec<(&str, u32)> = r.one(&[vec![("unix-user", 0)], vec![("unix-user", 1000)], vec![("unix-user", 0), ("unix-user", 1000), ("unix-user", 1000), ("unix-user", 1001)], vec![("unix-user", 1000), ("unix-user", 1001)], vec![("unix-user", 0), ("unix-user", 1000), ("unix-group", 10), ("unix-user", 4242)]]);
        let action = r.one(&["org.example.install", "org.example.time", "org.example.disk"]);
        let message = r.one(&["Authentication is required to install software", "Größe <b>ändern</b> & mehr", "A message that is so long that it doesn't fit into one line, and not into two lines either, because it explains at length what a program wants to do and why it should be allowed to", ""]);
        let number = REQUESTS.fetch_add(1, Ordering::Relaxed);
        let cookies = WHO.map(|w| format!("{w}-{number}"));
        story.push(format!("{action} for {people:?}: {conversations:?}"));
        let parent = (r.below(2) == 0).then(|| Act::parent(&mut r));
        story.push(format!("{parent:?}"));
        for (side, cookie) in sides.iter().zip(&cookies) {
            parent.map_or(Ok(()), |p| p.act(side, cookie, action))?;
            side.log.lock().unwrap().clear();
            side.plan(cookie, conversations.clone());
            side.request(action, message, cookie, &people);
        }
        for (side, who) in sides.iter().zip(WHO) {
            let there = || Ok((!side.windows()?.is_empty() || side.log.lock().unwrap().iter().any(|l| l.starts_with("reply"))).then_some(()));
            wait("the window", there).with_context(|| format!("{who} {:?} after {story:#?} {}", side.log.lock().unwrap(), side.world.read("log").unwrap_or_default()))?;
        }
        let mut plan = Vec::new();
        for _ in 0..16 {
            for side in &sides {
                side.focus()?;
            }
            let looks = quiet(&sides)?;
            if let Some(what) = looks[0].difference(&looks[1]) {
                for (side, who) in sides.iter().zip(WHO) {
                    side.save(&format!("{who}-{seed}"))?;
                }
                anyhow::bail!("{}\nafter {story:#?}\ntheirs said: {}\nours said: {}", what, sides[0].world.read("log").unwrap_or_default(), sides[1].world.read("log").unwrap_or_default());
            }
            if looks[0].over() {
                break;
            }
            if sides[0].thinking.load(Ordering::Relaxed) && r.below(3) > 0 {
                plan = vec![Act::GoOn];
            } else if plan.is_empty() {
                plan = Act::some(&mut r);
            }
            let act = plan.remove(0);
            story.push(format!("{act:?}"));
            done += 1;
            both(|n| act.act(&sides[n], &cookies[n], action))?;
        }
        // Whatever is still open.
        for (side, cookie) in sides.iter().zip(&cookies) {
            Act::Withdraw.act(side, cookie, action)?;
            wait("the end", || Ok((side.windows()?.is_empty() && side.waiting.load(Ordering::Relaxed) == 0).then_some(())))?;
        }
        wait("the end of all checks", || {
            sides.iter().for_each(|s| s.thinking.store(false, Ordering::Relaxed));
            Ok((sides[1].open.load(Ordering::Relaxed) == 0).then_some(()))
        })?;
        story.clear();
    }
    Ok(done)
}

#[test]
#[ignore = "needs KDE's program"]
fn same_windows() -> Result<()> {
    let (next, done, bad) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    let count = 40;
    thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    if n >= count {
                        break;
                    }
                    match one_computer(n as u64) {
                        Ok(d) => _ = done.fetch_add(d, Ordering::Relaxed),
                        Err(e) => {
                            bad.fetch_add(1, Ordering::Relaxed);
                            println!("computer {n}: {e:#}");
                        }
                    }
                }
            });
        }
    });
    println!("{} things done on {count} computers: {} differ", done.into_inner(), bad.load(Ordering::Relaxed));
    ensure!(bad.into_inner() == 0, "not the same");
    Ok(())
}

/// polkit goes away while somebody types, and has trouble when it comes back. Only ours.
#[test]
#[ignore = "needs the finished system"]
fn polkit_comes_and_goes() -> Result<()> {
    let side = Side::start(PROGRAMS[1], "", "")?;
    let is_there = |yes: bool| wait("the window", || Ok((side.windows()?.is_empty() != yes && side.waiting.load(Ordering::Relaxed) == usize::from(yes)).then_some(())));
    let ask = |cookie: &str| {
        side.ask_for_password(cookie);
        side.request("org.example.time", "", cookie, &[("unix-user", 0), ("unix-user", 1000), ("unix-user", 0)]);
        is_there(true)
    };
    ask("goes-1")?;
    side.system.release_name("org.freedesktop.PolicyKit1")?;
    is_there(false)?;
    side.refuse.store(2, Ordering::Relaxed);
    side.system.request_name("org.freedesktop.PolicyKit1")?;
    wait("another registration", || Ok((side.log.lock().unwrap().iter().filter(|l| l.starts_with("registered")).count() == 2).then_some(())))?;
    ask("goes-2")?;
    // Whoever is fast answers before the question, and only one of the answers counts.
    side.plan("goes-3", vec![vec![Step::Think, Step::Ask("PAM_PROMPT_ECHO_OFF Password: "), Step::Ask("PAM_PROMPT_ECHO_OFF Another: "), Step::Judge]]);
    Act::Withdraw.act(&side, "goes-2", "")?;
    is_there(false)?;
    side.request("org.example.time", "", "goes-3", &[("unix-user", 0)]);
    is_there(true)?;
    side.focus()?;
    thread::sleep(Duration::from_millis(500));
    Act::Right.act(&side, "", "")?;
    (0..3).try_for_each(|_| Act::Empty.act(&side, "", ""))?;
    thread::sleep(Duration::from_millis(300));
    side.thinking.store(false, Ordering::Relaxed);
    let answers = |n: usize| {
        wait("the answer", || Ok((side.log.lock().unwrap().iter().filter(|l| l.starts_with("answer \"right\"")).count() == n).then_some(())))
            .with_context(|| format!("{n}: {:#?}\n{}", side.log.lock().unwrap(), side.world.read("log").unwrap_or_default()))
    };
    answers(1)?;
    // The window shakes for 600 ms, and takes no letters in the meantime.
    thread::sleep(Duration::from_secs(1));
    Act::Right.act(&side, "", "")?;
    answers(2)?;
    is_there(false)?;
    ensure!(!side.log.lock().unwrap().iter().any(|l| l.starts_with("answer \"\"")), "an answer that nobody gave");
    Ok(())
}

/// polkit starts again, and a second agent takes over.
#[test]
#[ignore = "needs KDE's program"]
fn stays_in_charge() -> Result<()> {
    let story = both(|n| {
        let mut side = Side::start(PROGRAMS[n], "", "")?;
        let mut told = Vec::new();
        let registered = |side: &Side| side.log.lock().unwrap().iter().filter(|l| l.starts_with("registered")).count();
        told.push(format!("{:?}", side.log.lock().unwrap()));
        side.system.release_name("org.freedesktop.PolicyKit1")?;
        thread::sleep(Duration::from_millis(300));
        side.system.request_name("org.freedesktop.PolicyKit1")?;
        wait("another registration", || Ok((registered(&side) == 2).then_some(())))?;
        let first = side.agent.lock().unwrap().clone();
        let mut second = side.world.command(PROGRAMS[n]).stderr(Stdio::null()).spawn()?;
        wait("the second agent", || Ok((registered(&side) == 3).then_some(())))?;
        told.push(format!("another one: {}", first != *side.agent.lock().unwrap()));
        wait("the end of the first", || Ok((!side.world.running()).then_some(())))?;
        told.push(format!("ends with {}", side.world.end().split(' ').take(1).collect::<Vec<_>>().join(" ")));
        let interfaces = |path: &str| saphirre_kde::testing::interface(&side.session, NAME, path);
        told.push(format!("{:#?}", interfaces("/org/kde/Polkit1AuthAgent")?));
        let cookie = format!("{}-unknown", WHO[n]);
        side.ask_for_password(&cookie);
        side.request("org.example.unknown", "", &cookie, &[("unix-user", 0)]);
        wait("a window", || Ok((!side.windows()?.is_empty()).then_some(())))?;
        Act::Withdraw.act(&side, &cookie, "")?;
        wait("its end", || Ok((side.waiting.load(Ordering::Relaxed) == 0).then_some(())))?;
        if n == 1 {
            side.request("org.example.time", "", "nobody", &[]);
            wait("an answer", || Ok(side.log.lock().unwrap().iter().any(|l| l.contains("No user to authenticate as.")).then_some(())))?;
        }
        let _ = second.kill();
        let _ = second.wait();
        Ok(told)
    })?;
    println!("{:#?}", story[0]);
    ensure!(story[0] == story[1], "ours: {:#?}", story[1]);
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn cost() -> Result<()> {
    let mut all = Vec::new();
    for (program, who) in PROGRAMS.iter().zip(WHO) {
        let side = Side::start(program, "", "")?;
        thread::sleep(Duration::from_secs(2));
        let (own, with_libraries, time) = side.world.cost()?;
        let cookie = format!("{who}-cost");
        side.ask_for_password(&cookie);
        let start = Instant::now();
        side.request("org.example.install", "Something", &cookie, &[("unix-user", 0)]);
        wait("the window", || Ok((!side.windows()?.is_empty()).then_some(())))?;
        println!("{who}: {own} kB of its own, {with_libraries} kB with libraries, {time} ms on the processor; a window after {} ms", start.elapsed().as_millis());
        all.push(own);
    }
    ensure!(all[1] < all[0], "ours needs more");
    Ok(())
}
