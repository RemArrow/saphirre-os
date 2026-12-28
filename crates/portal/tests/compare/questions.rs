// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The windows of both, on a screen that nobody sees. tests/services/quick.cpp is loaded into them: it writes down what
//! people see, and uses the mouse and the keyboard.
use super::*;
use saphirre_kde::plain::plain as unformatted;
use serde_json::{Value as Json, json};
use std::os::unix::fs::PermissionsExt;
use zbus::Message;

const LIBRARIES: &str = "/tmp/clock.so:/tmp/quick.so";
/// The first one is in the menu.
pub const PROGRAMS: [&str; 4] = ["org.example.Known", "org.example.Unknown", "", "org.example.<b>Odd</b>"];
const WARNING: &str = "Only allow if you know which application made the request.";
const NAMES: [&str; 5] = ["Stick", "A <b>bold</b> & <a href=\"file:///x\">linked</a> one", "Größe 日本", "a", "One that is so long that it needs more room than the window has in a single line, whatever the font is, and goes on"];

struct Shell(Heard);

#[interface(name = "org.kde.PlasmaShell")]
impl Shell {
    #[zbus(name = "setWallpaper")]
    fn set_wallpaper(&self, plugin: &str, what: HashMap<String, OwnedValue>, screen: u32) {
        let what: BTreeMap<_, _> = what.iter().map(|(k, v)| (k, sorted(v))).collect();
        self.0.lock().expect("heard").push(format!("{plugin} {what:?} {screen}"));
    }
}

/// The service that knows people
struct Account([String; 3]);

#[interface(name = "org.freedesktop.Accounts.User")]
impl Account {
    #[zbus(property)]
    fn user_name(&self) -> &str { &self.0[0] }
    #[zbus(property)]
    fn real_name(&self) -> &str { &self.0[1] }
    #[zbus(property)]
    fn icon_file(&self) -> &str { &self.0[2] }
}

fn library() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let flags = Command::new("pkg-config").args(["--cflags", "--libs", "Qt6Quick", "Qt6Test"]).output().expect("pkg-config");
        let flags = String::from_utf8_lossy(&flags.stdout).into_owned();
        let built = Command::new("g++").args(["-std=c++20", "-O1", "-shared", "-fPIC", "-o", "/tmp/quick.so", "/src/tests/services/quick.cpp"]).args(flags.split_whitespace()).status();
        assert!(built.is_ok_and(|b| b.success()), "no library");
    });
}

pub struct Desk {
    pub side: Side,
    _more: [Connection; 2],
}

impl Desk {
    pub fn new(which: [&'static str; 2], prepare: impl Fn(&World) -> Result<()>) -> Result<Self> {
        library();
        let mut more = None;
        let more_of_it = Mutex::new(&mut more);
        let side = Side::with(which, LIBRARIES, |w| {
            fs::create_dir_all(w.folder.join("home/.local/share/applications"))?;
            w.write("home/.local/share/applications/org.example.Known.desktop", "[Desktop Entry]\nType=Application\nName=A & <i>B</i>\nExec=true\n")?;
            let session = connection::Builder::address(&*w.session.address)?.serve_at("/PlasmaShell", Shell(Heard::default()))?.name("org.kde.plasmashell")?.build()?;
            let system = connection::Builder::address(&*w.system.address)?.serve_at("/org/freedesktop/Accounts/User0", Account(Default::default()))?.name("org.freedesktop.Accounts")?.build()?;
            **more_of_it.lock().expect("more") = Some([session, system]);
            prepare(w)
        })?;
        Ok(Self { side, _more: more.context("nothing")? })
    }

    fn shell(&self) -> Result<Vec<String>> { Ok(std::mem::take(&mut *self._more[0].object_server().interface::<_, Shell>("/PlasmaShell")?.get().0.lock().expect("heard"))) }

    pub fn file(&self, name: &str) -> std::path::PathBuf { self.side.world.folder.join("home").join(name) }

    /// Without what it says to the compositor
    pub fn log(&self) -> String { self.side.world.read("log").unwrap_or_default().lines().filter(|l| !l.starts_with('[') && !l.starts_with(" [")).collect::<Vec<_>>().join("\n") }

    /// A mistake in QML only says so, and the window goes on without what comes after it. Pictures may be missing.
    pub fn no_mistakes(&self) -> Result<()> {
        let log = self.log();
        let mistakes: Vec<_> = log.lines().filter(|l| l.contains("/Saphirre/Portal/") && !l.contains("QML QQuickImage")).collect();
        ensure!(mistakes.is_empty(), "{mistakes:#?}");
        Ok(())
    }

    pub fn begin(&self, part: &str, member: &str, body: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> Result<Receiver<String>> {
        let reply = self.send(part, member, body)?;
        let (sender, answer) = channel();
        thread::spawn(move || {
            let _ = sender.send(reply.recv().ok().flatten().map_or_else(|| "nothing".into(), |r| {
                let text = r.body().deserialize::<zbus::zvariant::Structure>().map(|s| s.fields().iter().map(sorted).collect::<Vec<_>>().join(", ")).unwrap_or_default();
                r.header().error_name().map(ToString::to_string).unwrap_or(text)
            }));
        });
        Ok(answer)
    }

    /// The same with the answer as it is, if there is one
    pub fn send(&self, part: &str, member: &str, body: &(impl serde::Serialize + zbus::zvariant::DynamicType)) -> Result<Receiver<Option<Message>>> {
        let _ = fs::remove_file(self.file("asked"));
        let _ = fs::remove_file(self.file("say"));
        let call = Message::method_call(PATH, member)?.destination(self.side.name)?.interface(format!("{PORTAL}.{part}"))?.build(body)?;
        let id = call.primary_header().serial_num();
        let mut answers = MessageIterator::from(&self.side.bus);
        self.side.bus.send(&call)?;
        let (sender, answer) = channel();
        thread::spawn(move || {
            let _ = sender.send(answers.find_map(|m| m.ok().filter(|m| m.header().reply_serial() == Some(id))));
        });
        Ok(answer)
    }

    /// What people see, for the time number `n`
    pub fn window(&self, n: usize) -> Result<Json> {
        let start = Instant::now();
        loop {
            let all = fs::read_to_string(self.file("asked")).unwrap_or_default();
            if let Some(line) = all.split_inclusive('\n').nth(n).filter(|l| l.ends_with('\n')) {
                return Ok(serde_json::from_str(line)?);
            }
            ensure!(start.elapsed() < Duration::from_secs(20), "no window {n}, {all:?}: {}", self.log());
            thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn act(&self, steps: &Json) -> Result<()> {
        fs::write(self.file("say.new"), steps.to_string())?;
        Ok(fs::rename(self.file("say.new"), self.file("say"))?)
    }

    /// What people see, and the answer when they have done this
    pub fn ask(&self, part: &str, member: &str, body: &(impl serde::Serialize + zbus::zvariant::DynamicType), steps: &Json) -> Result<(Json, String)> {
        let answer = self.begin(part, member, body)?;
        let window = self.window(0)?;
        self.act(steps)?;
        let answer = answer.recv_timeout(Duration::from_secs(20)).with_context(|| format!("no answer after {steps}: {} {}", fs::read_to_string(self.file("asked")).unwrap_or_default(), self.log()))?;
        let asked = fs::read_to_string(self.file("asked"))?;
        ensure!(!asked.contains("impossible"), "{asked}");
        Ok((window, answer))
    }
}

pub fn list(window: &Json, key: &str) -> Vec<String> { window[key].as_array().into_iter().flatten().map(|t| t.as_str().map_or_else(|| t.to_string(), str::to_owned)).collect() }

/// Both say the same. Only ours always says who asks, and never takes what a program says for formatting.
pub fn compare([kde, ours]: [&Json; 2], program: &str, only_ours: &[&str]) -> Result<()> {
    // Labels next to something to tick are texts of their own in KDE's.
    let words = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = |t: &str| words(&unformatted(&t.replace("<nl/>", "<br>")));
    let all = |w: &Json| {
        let ticks = w["ticks"].as_array().into_iter().flatten().filter_map(|t| t[0].as_str().map(str::to_owned));
        list(w, "texts").into_iter().chain(ticks).filter(|t| !words(t).is_empty()).collect::<BTreeSet<_>>()
    };
    let (theirs, own) = (all(kde), all(ours));
    let who = if program.is_empty() { WARNING } else { program };
    ensure!(own.contains(who), "nobody knows who asks: {own:?}");
    // What was formatting in KDE's is a part of the text in ours, unless KDE's has made it safe.
    let is_same = |kde: &str, ours: &str| {
        // KDE's writes the name of a file with other letters.
        let kde = kde.replace("‘<tt>", "‘").replace("</tt>’", "’");
        line(&kde) == line(ours) || line(&kde) == words(ours)
    };
    ensure!(
        theirs.iter().all(|t| line(t).is_empty() || own.iter().any(|o| is_same(t, o))) && own.iter().all(|o| o == who || only_ours.contains(&&**o) || theirs.iter().any(|t| is_same(t, o))),
        "texts: KDE {theirs:#?}, ours {own:#?}"
    );
    let ticks = |w: &Json| w["ticks"].as_array().into_iter().flatten().map(|t| t[1].clone()).collect::<Vec<_>>();
    let buttons = |w: &Json| list(w, "buttons").into_iter().collect::<BTreeSet<_>>();
    ensure!(buttons(kde) == buttons(ours), "buttons: KDE {:?}, ours {:?}", kde["buttons"], ours["buttons"]);
    ensure!(ticks(kde) == ticks(ours) && kde["picks"] == ours["picks"] && kde["fields"] == ours["fields"] && kde["title"].as_str().map(line) == ours["title"].as_str().map(line), "KDE {kde:#}, ours {ours:#}");
    // Our heading knows how to break a line, and has no formatting.
    ensure!(list(ours, "formatted").is_empty(), "formatted: {}", ours["formatted"]);
    Ok(())
}

fn desks(prepare: impl Fn(&World) -> Result<()> + Sync) -> Result<[Desk; 2]> { both(|p| Desk::new(p, &prepare)) }

pub fn both_desks<T: Send>(desks: &[Desk; 2], what: impl Fn(&Desk) -> Result<T> + Sync) -> Result<[T; 2]> {
    thread::scope(|s| {
        let [a, b] = desks.each_ref().map(|desk| s.spawn({ let what = &what; move || what(desk) }));
        let both = [a.join().expect("KDE's").context("KDE's")?, b.join().expect("ours").context("ours")?];
        desks[1].no_mistakes()?;
        Ok(both)
    })
}

/// How somebody closes a window. The word is what the button for no says.
pub fn no(random: &mut Random, word: &str) -> Json { random.one(&[json!([["click", word, "Cancel"]]), json!([["key", "escape"]]), json!([["close"]])]) }

pub fn handle(n: u64) -> OwnedObjectPath { OwnedObjectPath::try_from(request(n)).expect("path") }

fn value<'a>(what: impl Into<Value<'a>>) -> OwnedValue { what.into().try_to_owned().expect("value") }

type Options = BTreeMap<&'static str, OwnedValue>;

/// Each has them by a chance of three in four.
fn some(random: &mut Random, all: &[(&'static str, OwnedValue)]) -> Options { all.iter().filter(|_| random.below(4) > 0).map(|(k, v)| (*k, v.try_clone().expect("value"))).collect() }

#[test]
#[ignore = "needs KDE's program"]
fn same_wallpapers() -> Result<()> {
    let desks = desks(|_| Ok(()))?;
    let mut random = Random(21);
    let (mut windows, mut set) = (0, 0);
    // KDE's writes the address with fewer signs in it.
    let decoded = |t: String| t.replace("%20", " ").replace("%C3%BC", "ü");
    for n in 0..60 {
        let program = random.one(&PROGRAMS);
        let address = random.one(&["file:///usr/share/wallpapers/a.png", "file:///usr/share/wallpapers/a%20b%C3%BC.png", "https://example.org/a.jpg", ""]);
        let place = random.one(&["background", "lockscreen", "both", "both", "elsewhere"]);
        let mut options = some(&mut random, &[("set-on", value(place)), ("set-on", value(place))]);
        let shown = random.one(&[None, Some(true), Some(true), Some(false)]);
        options.extend(shown.map(|s| ("show-preview", value(s))));
        let answers = ["background", "lockscreen", "both"].contains(&place) && options.contains_key("set-on");
        let body = (handle(n), program, "", address, &options);
        let yes = random.below(3) > 0;
        let steps = if yes { json!([["click", "Allow", "OK"]]) } else { no(&mut random, "Deny") };
        // KDE's goes on without an address, says that this went wrong, and then what somebody says.
        let is_nothing = address.is_empty() && answers;
        let results = both_desks(&desks, |d| {
            let answer = if answers && shown != Some(false) && !(is_nothing && d.side.name == OURS[1]) {
                d.ask("Wallpaper", "SetWallpaperURI", &body, &steps)?
            } else {
                (Json::Null, d.begin("Wallpaper", "SetWallpaperURI", &body)?.recv_timeout(Duration::from_secs(5))?)
            };
            thread::sleep(Duration::from_millis(30));
            Ok((answer, d.shell()?.into_iter().map(decoded).collect::<Vec<_>>(), d.side.world.read("config/kscreenlockerrc").map(decoded)))
        })?;
        let [((kde, a), a_set, a_lock), ((ours, b), b_set, b_lock)] = &results;
        // The names of its buttons get lost in KDE's: "QQC2 is not defined".
        let mut kde = kde.clone();
        if kde["buttons"] == json!(["OK", "Cancel"]) {
            kde["buttons"] = json!(["Allow", "Deny"]);
        }
        if is_nothing {
            ensure!(b == "uint32 2" && b_set.is_empty(), "nothing to show: {b} {b_set:?}");
            both_desks(&desks, |d| Ok(fs::remove_file(d.side.world.folder.join("config/kscreenlockerrc")).ok()))?;
            continue;
        }
        ensure!(a == b && a_set == b_set && a_lock == b_lock, "{program} {address} {options:?} {steps}: {results:#?}");
        set += a_set.len();
        if !kde.is_null() {
            ensure!(!address.starts_with("https") || list(ours, "texts").iter().any(|t| t == address), "no address");
            compare([&kde, ours], program, &[address, "file:///usr/share/wallpapers/a%20b%C3%BC.png"]).with_context(|| format!("{program} {options:?}"))?;
            windows += 1;
        }
    }
    println!("60 wallpapers, {windows} windows and {set} new pictures are the same");
    ensure!(windows > 20 && set > 10);
    Ok(())
}

/// The files of two icons, and something that isn't one
fn icon(random: &mut Random) -> OwnedValue {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64" fill="red"/></svg>"#;
    let bytes = |b: &[u8]| Value::from(zbus::zvariant::Structure::from(("bytes", Value::from(b.to_vec()))));
    value(match random.below(4) {
        0 => bytes(&fs::read("/usr/share/icons/hicolor/64x64/apps/kwin.png").unwrap_or_default()),
        1 => bytes(b"nothing"),
        _ => bytes(svg.as_bytes()),
    })
}

#[test]
#[ignore = "needs KDE's program"]
fn same_launchers() -> Result<()> {
    let desks = desks(|_| Ok(()))?;
    let mut random = Random(22);
    for id in ["org.gnome.Software", "org.kde.discover", "org.example.Known", ""] {
        let [a, b] = both_desks(&desks, |d| Ok(d.side.call(PATH, &format!("{PORTAL}.DynamicLauncher"), "RequestInstallToken", &(id, Options::new()))))?;
        ensure!(a == b, "{id}: KDE {a}, ours {b}");
    }
    let mut renamed = 0;
    for n in 0..40 {
        let (program, name) = (random.one(&PROGRAMS), random.one(&NAMES));
        let kind = value(random.one(&[1u32, 2, 2, 3]));
        let options = some(&mut random, &[("modal", value(n % 2 == 0)), ("launcher_type", kind), ("target", value("https://example.org/a?b=c&d")), ("editable_name", value(n % 5 > 0)), ("editable_icon", value(n % 3 == 0))]);
        let can_rename = n % 5 > 0 || !options.contains_key("editable_name");
        let body = (handle(n), program, "", name, icon(&mut random), &options);
        let other = random.one(&NAMES);
        let changes = random.below(2) == 0 && can_rename;
        let steps = match random.below(4) {
            0 => no(&mut random, "Cancel"),
            _ if changes => json!([["click", "Edit Info…"], ["type", 0, other], ["click", "Create"]]),
            _ => json!([["click", "Create"]]),
        };
        renamed += u32::from(steps.to_string().contains("type"));
        let [(mut kde, a), (mut ours, b)] = both_desks(&desks, |d| d.ask("DynamicLauncher", "PrepareInstall", &body, &steps))?;
        // Kirigami's link is a button.
        let target = options.contains_key("target").then_some("https://example.org/a?b=c&d");
        if let (Some(target), Some(buttons)) = (target, kde["buttons"].as_array_mut()) {
            buttons.retain(|b| b != target);
        }
        // KDE's shows it, but what somebody changes there is lost.
        let is_fixed = !can_rename && !(n % 3 == 0 && options.contains_key("editable_icon"));
        if let (true, Some(buttons)) = (is_fixed, kde["buttons"].as_array_mut()) {
            buttons.retain(|b| b != "Edit Info…");
        }
        if let (Some(target), Some(texts)) = (target, ours["texts"].as_array_mut()) {
            ensure!(texts.iter().any(|t| t == target), "no address: {texts:?}");
            texts.retain(|t| t != target);
        }
        if let (Some(target), Some(texts)) = (target, kde["texts"].as_array_mut()) {
            texts.retain(|t| t != target);
        }
        compare([&kde, &ours], program, &[]).with_context(|| format!("{program} {name} {options:?}"))?;
        ensure!(a == b && kde["modal"] == ours["modal"], "{program} {options:?} {steps}: KDE {a}, ours {b}");
    }
    println!("40 launchers are the same, {renamed} with another name");
    ensure!(renamed > 5);
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_letters() -> Result<()> {
    let mut random = Random(23);
    let mut sent = 0;
    // Thunderbird wants something else.
    for client in ["mail", "org.mozilla.thunderbird"] {
        let desks = desks(|w| {
            let program = w.folder.join("home/bin/letters");
            fs::create_dir_all(w.folder.join("home/bin"))?;
            fs::write(&program, format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > {0}/home/new; mv {0}/home/new {0}/home/letter\n", w.folder.display()))?;
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755))?;
            w.write(&format!("home/.local/share/applications/{client}.desktop"), &format!("[Desktop Entry]\nType=Application\nName=Mail\nExec={} %u\nMimeType=x-scheme-handler/mailto;\n", program.display()))?;
            w.write("config/mimeapps.list", &format!("[Default Applications]\nx-scheme-handler/mailto={client}.desktop\n"))
        })?;
        for n in 0..12 {
            let texts = |random: &mut Random| value((0..random.below(4)).map(|_| random.one(&["a@example.org", "b,c'd@example.org", "ü & <b>x</b>%41@example.org"])).collect::<Vec<_>>());
            let [to, cc, bcc] = [(); 3].map(|()| texts(&mut random));
            let files = value((0..random.below(3)).map(|_| random.one(&["/tmp/a.txt", "/tmp/b c.txt", "/tmp/it's, ü.txt"])).collect::<Vec<_>>());
            let mut options = some(&mut random, &[
                ("addresses", to), ("cc", cc), ("bcc", bcc), ("attachments", files), ("subject", value("Größe & <b>co</b> 100%")), ("body", value("Two\nlines, 'one' \"two\" &amp; %20 <i>x</i>")),
            ]);
            if random.below(3) == 0 {
                options.insert("address", value("old@example.org"));
            }
            let results = both_desks(&desks, |d| {
                let _ = fs::remove_file(d.file("letter"));
                let answer = d.begin("Email", "ComposeEmail", &(handle(n), "org.example.Known", "", &options))?.recv_timeout(Duration::from_secs(20)).with_context(|| format!("no answer for {client}: {}", d.log()))?;
                let start = Instant::now();
                while !d.file("letter").exists() {
                    ensure!(start.elapsed() < Duration::from_secs(10), "no letter: {answer} {}", d.log());
                    thread::sleep(Duration::from_millis(10));
                }
                Ok((answer, fs::read_to_string(d.file("letter")).ok()))
            })?;
            ensure!(results[0] == results[1], "{client} {options:?}: {results:#?}");
            ensure!(results[1].0.starts_with("uint32 0"), "{results:?}");
            sent += 1;
        }
    }
    println!("{sent} letters are the same");
    // KDE's takes some signs in the name of a file for something else, and never says a word if Thunderbird isn't
    // where it looks for it.
    let ours = Desk::new(OURS, |w| {
        w.write("home/thunder", "#!/bin/sh\n")?;
        fs::set_permissions(w.folder.join("home/thunder"), fs::Permissions::from_mode(0o755))?;
        w.write("home/.local/share/applications/thunderbird.desktop", &format!("[Desktop Entry]\nType=Application\nName=Mail\nExec={}/home/thunder %u\nMimeType=x-scheme-handler/mailto;\n", w.folder.display()))?;
        w.write("config/mimeapps.list", "[Default Applications]\nx-scheme-handler/mailto=thunderbird.desktop\n")
    })?;
    let said = ours.begin("Email", "ComposeEmail", &(handle(1), "", "", Options::new()))?.recv_timeout(Duration::from_secs(20))?;
    ensure!(said == "uint32 2, {}", "{said}");
    let ours = Desk::new(OURS, |w| {
        w.write("home/letters", &format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > {0}/home/new; mv {0}/home/new {0}/home/letter\n", w.folder.display()))?;
        fs::set_permissions(w.folder.join("home/letters"), fs::Permissions::from_mode(0o755))?;
        w.write("home/.local/share/applications/mail.desktop", &format!("[Desktop Entry]\nType=Application\nName=Mail\nExec={}/home/letters %u\nMimeType=x-scheme-handler/mailto;\n", w.folder.display()))?;
        w.write("config/mimeapps.list", "[Default Applications]\nx-scheme-handler/mailto=mail.desktop\n")
    })?;
    let options = BTreeMap::from([("attachments", value(vec!["/tmp/50%41.txt", "/tmp/a#b?c.txt"]))]);
    ours.begin("Email", "ComposeEmail", &(handle(1), "", "", &options))?.recv_timeout(Duration::from_secs(20))?;
    thread::sleep(Duration::from_millis(300));
    let letter = fs::read_to_string(ours.file("letter")).unwrap_or_default();
    ensure!(letter.contains("50%252541.txt") && letter.contains("a%2523b%253Fc.txt"), "odd names: {letter:?}");
    Ok(())
}

type OneChoice = (String, String, Vec<(String, String)>, String);

#[test]
#[ignore = "needs KDE's program"]
fn same_questions_of_the_front_half() -> Result<()> {
    let desks = desks(|_| Ok(()))?;
    let mut random = Random(24);
    let (mut picked, mut ticked) = (0, 0);
    for n in 0..50 {
        let program = random.one(&PROGRAMS);
        let [title, subtitle, body] = [(); 3].map(|()| random.one(&["Allow A to use the camera?", "It wants <b>everything</b> & more", "", "Two\nlines", NAMES[4]]));
        let mut choices: Vec<OneChoice> = Vec::new();
        for i in 0..random.below(5) {
            let label = random.one(&["Something", "With <b>signs</b>", "Größe"]);
            let all: Vec<_> = (0..random.below(4)).map(|k| (format!("k{k}"), format!("{} {k}", random.one(&["One", "<i>Two</i>"])))).collect();
            let chosen = if all.is_empty() { random.one(&["true", "false", "", "x"]).to_owned() } else { random.one(&["k0", "k1", "", "x"]).to_owned() };
            choices.push((format!("c{}", (i * 7) % 5), label.into(), all, chosen));
        }
        let (no_label, yes_label) = (value(random.one(&["No", "Never & ever", ""])), value(random.one(&["Yes", "Give it"])));
        let options = some(&mut random, &[("modal", value(n % 2 == 0)), ("deny_label", no_label), ("grant_label", yes_label), ("icon", value("camera-web")), ("choices", value(choices.clone()))]);
        let label = |key: &str, usual: &str| options.get(key).and_then(|l| l.downcast_ref::<String>().ok()).filter(|l| !l.is_empty()).unwrap_or_else(|| usual.into());
        let mut steps = Vec::new();
        if options.contains_key("choices") {
            let (ticks, picks): (Vec<_>, Vec<_>) = choices.iter().partition(|c| c.2.is_empty());
            for i in (0..ticks.len()).filter(|_| random.below(2) == 0) {
                steps.push(json!(["tick", i]));
                ticked += 1;
            }
            for (i, all) in picks.iter().enumerate() {
                if random.below(2) == 0 {
                    continue;
                }
                steps.push(json!(["pick", i, random.below(all.2.len() as u64)]));
                picked += 1;
            }
        }
        let last = if random.below(3) > 0 { json!([["click", label("grant_label", "OK")]]) } else { no(&mut random, &label("deny_label", "Cancel")) };
        steps.extend(last.as_array().cloned().unwrap_or_default());
        let title = if title.is_empty() { "Request device access" } else { title };
        let body = (handle(n), program, "", title, subtitle, body, &options);
        let results = both_desks(&desks, |d| d.ask("Access", "AccessDialog", &body, &json!(steps)))?;
        ensure!(results[0].1 == results[1].1 && results[0].0["modal"] == results[1].0["modal"], "{body:?} {steps:?}: {results:#?}");
        compare([&results[0].0, &results[1].0], program, &[]).with_context(|| format!("{body:?}"))?;
    }
    println!("50 questions are the same, {ticked} times with something ticked and {picked} times with something picked");
    ensure!(picked > 10 && ticked > 10);
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_people() -> Result<()> {
    let desks = desks(|w| {
        fs::copy("/usr/share/icons/hicolor/64x64/apps/kwin.png", w.folder.join("home/face it.png")).map(drop).or_else(|_| w.write("home/face it.png", "x").map_err(std::io::Error::other))?;
        Ok(())
    })?;
    let mut random = Random(25);
    for n in 0..30 {
        // This window has no text for a program that nobody knows, and KDE's leaves a gap.
        let program = random.one(&[PROGRAMS[0], PROGRAMS[1], PROGRAMS[3]]);
        let reason = value(random.one(&["", "Because <b>I</b> say & so", "Two\nlines", NAMES[4]]));
        let options = some(&mut random, &[("reason", reason)]);
        let (login, name, has_picture) = (random.one(&["ada", "b_c"]), random.one(&["Ada Löve", "", "<b>Ada</b> & Co"]), random.below(2) == 0);
        let body = (handle(n), program, "", &options);
        let steps = if random.below(3) > 0 { json!([["click", "Share"]]) } else { no(&mut random, "Cancel") };
        let results = both_desks(&desks, |d| {
            let picture = if has_picture { d.file("face it.png").to_string_lossy().into_owned() } else { "/nowhere".into() };
            d._more[1].object_server().interface::<_, Account>("/org/freedesktop/Accounts/User0")?.get_mut().0 = [login.into(), name.into(), picture];
            let (window, answer) = d.ask("Account", "GetUserInformation", &body, &steps)?;
            Ok((window, answer.replace(&*d.side.world.folder.to_string_lossy(), "FOLDER").replace("%20", " ")))
        })?;
        ensure!(results[0].1 == results[1].1, "{body:?} {steps}: {results:#?}");
        compare([&results[0].0, &results[1].0], program, &[]).with_context(|| format!("{body:?}"))?;
    }
    println!("30 times the same people");
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_devices() -> Result<()> {
    let desks = desks(|_| Ok(()))?;
    let mut random = Random(26);
    let (mut removed, mut several) = (0, 0);
    for n in 0..40 {
        let program = random.one(&PROGRAMS);
        let devices: Vec<(String, Options, Options)> = (0..=random.below(4)).map(|i| {
            // Without any of these, KDE's shows an empty line.
            let mut known = some(&mut random, &[("ID_MODEL_FROM_DATABASE", value(format!("Model {i}"))), ("ID_VENDOR_FROM_DATABASE", value("Maker")), ("ID_VENDOR_ENC", value("A\\x20\\x26\\x20B")), ("ID_MODEL_ENC", value(format!("Stick\\x20{i}")))]);
            known.insert("ID_MODEL_ID", value(format!("000{i}")));
            let about = BTreeMap::from([("properties", value(known.iter().map(|(k, v)| ((*k).to_owned(), v.try_clone().expect("value"))).collect::<HashMap<_, _>>())), ("readable", value(true))]);
            (format!("device{i}"), about, some(&mut random, &[("writable", value(i % 2 == 0))]))
        }).collect();
        let mut steps = Vec::new();
        let before = removed;
        for left in (1..devices.len()).rev() {
            if random.below(3) > 0 {
                steps.push(json!(["press", "list-remove", random.below(left as u64 + 1)]));
                steps.push(json!(["wait", 50]));
                removed += 1;
            }
        }
        several += u32::from(removed > before + 1);
        let last = if random.below(4) > 0 { json!([["look"], ["click", "Allow"]]) } else { no(&mut random, "Deny") };
        steps.extend(last.as_array().cloned().unwrap_or_default());
        let body = (handle(n), "", program, &devices, Options::new());
        let results = both_desks(&desks, |d| {
            let (window, answer) = d.ask("Usb", "AcquireDevices", &body, &json!(steps))?;
            Ok((window, answer, if steps.contains(&json!(["look"])) { d.window(1)? } else { Json::Null }))
        })?;
        ensure!(results[0].1 == results[1].1, "{body:?} {steps:?}: {results:#?}");
        compare([&results[0].0, &results[1].0], program, &[]).with_context(|| format!("{body:?}"))?;
        // After some are gone. The question stays what it was in ours.
        if !results[0].2.is_null() {
            let names = |w: &Json| list(w, "texts").into_iter().filter(|t| t.starts_with("Model") || t.starts_with("Stick") || t.starts_with("000")).collect::<Vec<_>>();
            ensure!(names(&results[0].2) == names(&results[1].2), "{steps:?}: {results:#?}");
        }
    }
    println!("40 times the same devices, {removed} taken off the list, {several} times more than one");
    ensure!(removed > 10 && several > 5);
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn same_programs() -> Result<()> {
    const KINDS: [&str; 5] = ["text/plain", "image/png", "x-scheme-handler/https", "application/x-nobody-knows", ""];
    let desks = desks(|w| {
        // Two that are special: one stands for another one, and one has a second name.
        w.write("home/.local/share/applications/org.example.Alias.desktop", "[Desktop Entry]\nType=Application\nName=Alias\nExec=true\nNoDisplay=true\nX-KDE-AliasFor=org.example.Known\nMimeType=image/png;\n")?;
        w.write("home/.local/share/applications/org.example.Full.desktop", "[Desktop Entry]\nType=Application\nName=Short\nX-GNOME-FullName=A long name & more\nGenericName=Zebra viewer\nExec=true\nMimeType=text/plain;image/png;\n")
    })?;
    let mut random = Random(28);
    let (mut chosen, mut kept, mut longest) = (0, 0, 0);
    for n in 0..60 {
        let program = random.one(&PROGRAMS);
        let kind = random.one(&KINDS);
        let choices: Vec<_> = (0..random.below(4)).map(|_| random.one(&["org.example.Known", "org.example.Alias", "org.example.Full", "org.kde.dolphin", "nobody"])).collect();
        let last = value(random.one(&["org.example.Known", "org.example.Full", "nobody"]));
        let (name, address) = (value(random.one(&["a <b>file</b> & more.txt", "x.png"])), value("https://example.org/a?b=c&d"));
        let options = some(&mut random, &[("modal", value(n % 2 == 0)), ("content_type", value(kind)), ("last_choice", last), ("filename", name), ("uri", address)]);
        let has_kind = options.contains_key("content_type") && !kind.is_empty();
        // Without the kind, KDE's forgets them. xdg-desktop-portal always says both.
        let choices = if has_kind { choices } else { vec![] };
        let mut steps = Vec::new();
        // The button is there if one of them fits.
        let shows_all = choices.iter().any(|c| *c != "nobody") && random.below(2) == 0;
        if shows_all {
            steps.push(json!(["click", "Show All Installed Applications"]));
        }
        let word = random.one(&["", "", "", "long", "zebra", "png", "a.txt", "image/", "a", "nothing at all"]);
        if !word.is_empty() {
            steps.extend([json!(["type", 0, word]), json!(["wait", 150])]);
        }
        let keeps = has_kind && random.below(3) == 0;
        if keeps {
            steps.push(json!(["tick", 0]));
        }
        steps.extend([json!(["wait", 600]), json!(["look"])]);
        let body = (handle(n), program, "", &choices, &options);
        // Another program fits, while the window is there.
        let is_news = random.below(4) == 0;
        let first = both_desks(&desks, |d| {
            let answer = d.begin("AppChooser", "ChooseApplication", &body)?;
            let window = d.window(0)?;
            if is_news {
                let said = d.side.call(PATH, &format!("{PORTAL}.AppChooser"), "UpdateChoices", &(handle(n), vec!["org.example.Full", "org.example.Alias"]));
                ensure!(said.is_empty(), "{said}");
                thread::sleep(Duration::from_millis(200));
            }
            d.act(&json!(steps))?;
            Ok((window, d.window(1)?, Mutex::new(answer)))
        })?;
        let [(kde, kde_later, _), (ours, later, _)] = &first;
        // KDE's has a button for a program that isn't here, and one to agree without having picked anything.
        let only = |w: &Json| { let mut w = w.clone(); if let Some(b) = w["buttons"].as_array_mut() { b.retain(|b| b != "Find More in Discover…" && b != "OK") } w["fields"] = Json::Null; w["picks"] = Json::Null; w };
        compare([&only(kde), &only(ours)], program, &[]).with_context(|| format!("{body:?}"))?;
        // KDE's window has room for fewer or more of them.
        let items = |w: &Json| list(w, "items");
        for (kde, ours) in [(kde, ours), (kde_later, later)] {
            let (a, b): (Vec<_>, Vec<_>) = (items(kde).iter().map(|i| unformatted(i)).collect(), items(ours).iter().map(|i| i.replace("<nl/>", "\n")).collect());
            ensure!(a.iter().zip(&b).all(|(a, b)| a == b) && a.is_empty() == b.is_empty() && (a.len().min(b.len()) >= 8 || a.len() == b.len()), "{body:?} {steps:?}: KDE {a:#?}, ours {b:#?}");
            longest = longest.max(a.len().min(b.len()));
        }
        // Whoever types looks for a program at once.
        ensure!(!word.is_empty() || keeps || shows_all || later["focus"].as_str().is_some_and(|f| f.starts_with("SearchField")), "the keyboard goes to {}", later["focus"]);
        let count = items(kde_later).len().min(items(later).len()).min(6);
        let is_yes = count > 0 && random.below(4) > 0;
        let last = if is_yes { json!([["choose", random.below(count as u64)]]) } else { no(&mut random, "Cancel") };
        let answers = both_desks(&desks, |d| {
            let answer = first[usize::from(d.side.name == OURS[1])].2.lock().expect("answer");
            d.act(&last)?;
            let said = answer.recv_timeout(Duration::from_secs(20)).with_context(|| format!("no answer after {last}: {}", d.log()))?;
            let settings = ["config/mimeapps.list", "config/filetypesrc"].map(|f| d.side.world.read(f).unwrap_or_default());
            // One starts from nothing again.
            for f in ["config/mimeapps.list", "config/filetypesrc"] {
                let _ = fs::remove_file(d.side.world.folder.join(f));
            }
            Ok((said, settings))
        })?;
        ensure!(answers[0] == answers[1], "{body:?} {steps:?} {last}: {answers:#?}");
        ensure!(answers[1].0.starts_with(if is_yes { "uint32 0, " } else { "uint32 1, {}" }), "{answers:?}");
        chosen += u32::from(is_yes);
        kept += u32::from(!answers[1].1[0].is_empty());
        ensure!(answers[1].1[0].is_empty() != (is_yes && keeps), "{answers:?}");
        // kbuildsycoca6 runs on its own.
        thread::sleep(Duration::from_millis(if keeps { 1500 } else { 0 }));
    }
    // The front half can have other programs before there is a window.
    let early = both_desks(&desks, |d| {
        let answer = d.begin("AppChooser", "ChooseApplication", &(handle(99), "", "", vec!["org.example.Known"], BTreeMap::from([("content_type", value("text/plain"))])))?;
        let said = d.side.call(PATH, &format!("{PORTAL}.AppChooser"), "UpdateChoices", &(handle(99), vec!["org.example.Full"]));
        ensure!(said.is_empty(), "{said}");
        d.window(0)?;
        d.act(&json!([["wait", 600], ["look"], ["key", "escape"]]))?;
        let items = list(&d.window(1)?, "items");
        answer.recv_timeout(Duration::from_secs(20))?;
        Ok(items)
    })?;
    ensure!(early.iter().all(|items| items.iter().any(|i| i.contains("A long name"))), "{early:#?}");
    println!("60 times the same programs, up to {longest} at once, {chosen} chosen, {kept} for good");
    ensure!(chosen > 20 && kept > 3 && longest >= 8);
    Ok(())
}

/// The compositor takes pictures, and says which colour a point has.
struct Camera {
    heard: Heard,
    /// 0 if it can't
    format: u32,
}

const SIZE: [usize; 2] = [31, 17];

impl Camera {
    fn take(&self, what: &str, options: HashMap<String, OwnedValue>, pipe: BusFd) -> zbus::fdo::Result<HashMap<&'static str, OwnedValue>> {
        let options: BTreeMap<_, _> = options.iter().map(|(k, v)| (k, sorted(v))).collect();
        self.heard.lock().expect("heard").push(format!("{what} {options:?}"));
        if self.format == 0 {
            return Err(zbus::fdo::Error::Failed("not now".into()));
        }
        // KDE's takes it for granted that there is nothing between two lines.
        let ([width, height], stride) = (SIZE, SIZE[0] * 4);
        let (format, mut file) = (self.format, File::from(OwnedFd::from(pipe)));
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(20));
            let mut raw = vec![0xaa; stride * height];
            for (i, point) in raw.chunks_exact_mut(stride).flat_map(|line| line[..width * 4].as_chunks_mut::<4>().0).enumerate() {
                let alpha = if format == 16 { 0xff } else { (i * 7 % 256) as u8 };
                // Darker by how clear it is
                let color = |n: usize| (n * i % (usize::from(alpha) + 1)) as u8;
                *point = [color(3), color(5), color(11), alpha];
            }
            let _ = file.write_all(&raw);
        });
        Ok([("type", value("raw")), ("format", value(self.format)), ("width", value(width as u32)), ("height", value(height as u32)), ("stride", value(stride as u32)), ("scale", value(1.25))].into())
    }
}

#[interface(name = "org.kde.KWin.ScreenShot2")]
impl Camera {
    #[zbus(name = "CaptureWorkspace")]
    fn workspace(&self, options: HashMap<String, OwnedValue>, pipe: BusFd) -> zbus::fdo::Result<HashMap<&'static str, OwnedValue>> { self.take("workspace", options, pipe) }
    #[zbus(name = "CaptureActiveScreen")]
    fn screen(&self, options: HashMap<String, OwnedValue>, pipe: BusFd) -> zbus::fdo::Result<HashMap<&'static str, OwnedValue>> { self.take("screen", options, pipe) }
    #[zbus(name = "CaptureActiveWindow")]
    fn window(&self, options: HashMap<String, OwnedValue>, pipe: BusFd) -> zbus::fdo::Result<HashMap<&'static str, OwnedValue>> { self.take("window", options, pipe) }
}

/// Without a colour, somebody doesn't want to.
struct Picker(Option<u32>);

#[interface(name = "org.kde.kwin.ColorPicker")]
impl Picker {
    #[zbus(name = "pick")]
    fn pick(&self) -> zbus::fdo::Result<((u32,),)> { self.0.map(|c| ((c,),)).ok_or_else(|| zbus::fdo::Error::Failed("somebody doesn't want to".into())) }
}

/// Size, kind and points
type Points = (u32, u32, String, Vec<u8>);

fn read(file: &Path) -> Result<Points> {
    let mut reader = png::Decoder::new(BufReader::new(File::open(file)?)).read_info()?;
    let mut points = vec![0; reader.output_buffer_size().context("too large")?];
    let info = reader.next_frame(&mut points)?;
    Ok((info.width, info.height, format!("{:?}", info.color_type), points))
}

#[test]
#[ignore = "needs KDE's program"]
fn same_screenshots() -> Result<()> {
    let desks = desks(|w| {
        fs::create_dir_all(w.folder.join("home/Some pictures"))?;
        w.write("config/user-dirs.dirs", "XDG_PICTURES_DIR=\"$HOME/Some pictures\"\n")
    })?;
    let mut random = Random(27);
    let cameras = both_desks(&desks, |d| {
        let camera = Camera { heard: Heard::default(), format: 16 };
        Ok(connection::Builder::address(&*d.side.world.session.address)?.serve_at("/org/kde/KWin/ScreenShot2", camera)?.name("org.kde.KWin.ScreenShot2")?.build()?)
    })?;
    // The one that has the compositor's name
    both_desks(&desks, |d| Ok(d.side.others.object_server().at("/ColorPicker", Picker(None))?))?;
    let of = |d: &Desk| &cameras[usize::from(d.side.name == OURS[1])];
    let (mut taken, mut colors) = (0, 0);
    for n in 0..50 {
        let program = random.one(&PROGRAMS);
        let is_interactive = random.below(4) > 0;
        let mut options = some(&mut random, &[("modal", value(n % 2 == 0)), ("permission_store_checked", value(true))]);
        if is_interactive || random.below(2) == 0 {
            options.insert("interactive", value(is_interactive));
        }
        let format = random.one(&[16, 16, 18, 0]);
        let mut steps = Vec::new();
        let area = random.below(3);
        if random.below(3) > 0 {
            steps.push(json!(["pick", 0, area]));
        }
        steps.extend((0..2).filter(|_| random.below(3) == 0).map(|i| json!(["tick", i])));
        // The frame of a window is only for windows.
        let has_borders = steps.contains(&json!(["pick", 0, 2]));
        steps.retain(|s| has_borders || *s != json!(["tick", 1]));
        steps.extend([json!(["click", "Take Screenshot"]), json!(["wait", 300]), json!(["look"])]);
        let yes = random.below(4) > 0 && format != 0;
        steps.extend(if yes { json!([["click", "Allow"]]) } else { no(&mut random, "Deny") }.as_array().cloned().unwrap_or_default());
        let body = (handle(n), program, "", &options);
        let results = both_desks(&desks, |d| {
            d.side.world.set_clock(1_800_000_000 + n as i64)?;
            let camera = of(d).object_server().interface::<_, Camera>("/org/kde/KWin/ScreenShot2")?;
            camera.get_mut().format = format;
            let (window, answer) = if is_interactive {
                d.ask("Screenshot", "Screenshot", &body, &json!(steps))?
            } else {
                (Json::Null, d.begin("Screenshot", "Screenshot", &body)?.recv_timeout(Duration::from_secs(10))?)
            };
            let heard = std::mem::take(&mut *camera.get().heard.lock().expect("heard"));
            let folder = d.file("Some pictures");
            let files = fs::read_dir(&folder)?.map(|f| Ok((f.as_ref().map(|f| f.file_name()).map_err(|e| anyhow::anyhow!("{e}"))?, read(&f?.path())?))).collect::<Result<BTreeMap<_, _>>>()?;
            files.keys().try_for_each(|f| fs::remove_file(folder.join(f)))?;
            Ok((window, answer.replace(&*d.side.world.folder.to_string_lossy(), "FOLDER"), heard, files))
        })?;
        let [(kde, a, a_heard, a_files), (ours, b, b_heard, b_files)] = &results;
        // Where something is half clear, Qt's shortcuts for this processor can be off by one.
        let is_same = |(a, b): (&Points, &Points)| (a.0, a.1, &a.2) == (b.0, b.1, &b.2) && a.3.len() == b.3.len() && a.3.iter().zip(&b.3).all(|(a, b)| a.abs_diff(*b) <= u8::from(format == 18));
        ensure!(a == b && a_heard == b_heard && a_files.keys().eq(b_files.keys()) && a_files.values().zip(b_files.values()).all(is_same), "{body:?} {format} {steps:?}: KDE {a} {a_heard:?} {a_files:?}, ours {b} {b_heard:?} {b_files:?}");
        ensure!(b_heard.len() == 1 && b_files.len() == usize::from(b.starts_with("uint32 0")), "{b} {b_heard:?}");
        taken += b_files.len();
        if is_interactive {
            compare([kde, ours], program, &[]).with_context(|| format!("{body:?}"))?;
        }
        // Colours, too
        let any = random.below(1 << 32) as u32;
        let color = random.one(&[Some(any), Some(0xff_80_01_fe), None]);
        let [a, b] = both_desks(&desks, |d| {
            d.side.others.object_server().interface::<_, Picker>("/ColorPicker")?.get_mut().0 = color;
            Ok(d.begin("Screenshot", "PickColor", &(handle(n), program, "", Options::new()))?.recv_timeout(Duration::from_secs(10))?)
        })?;
        ensure!(a == b, "{color:?}: KDE {a}, ours {b}");
        colors += u32::from(b.starts_with("uint32 0"));
    }
    println!("50 pictures of the screen are the same, {taken} of them files, and {colors} colours");
    ensure!(taken > 15 && colors > 15);
    // Two in the same second. KDE's writes over the first one. And nothing is left where our window had its pictures.
    let ours = &desks[1];
    of(ours).object_server().interface::<_, Camera>("/org/kde/KWin/ScreenShot2")?.get_mut().format = 16;
    let answers = [(); 2].map(|()| ours.begin("Screenshot", "Screenshot", &(handle(1), "", "", Options::new())).and_then(|a| Ok(a.recv_timeout(Duration::from_secs(5))?)));
    ensure!(answers[0].as_ref().ok() != answers[1].as_ref().ok() && fs::read_dir(ours.file("Some pictures"))?.count() == 2, "{answers:?}");
    let trays = || Ok::<_, anyhow::Error>(fs::read_dir(ours.file(""))?.flatten().map(|f| f.path()).filter(|p| p.to_string_lossy().contains("/saphirre-portal-")).collect::<Vec<_>>());
    ensure!(trays()?.is_empty(), "pictures are left");
    // Of several pictures, only the last one is kept while somebody thinks about it.
    let answer = ours.begin("Screenshot", "Screenshot", &(handle(3), "", "", BTreeMap::from([("interactive", value(true))])))?;
    ours.window(0)?;
    let take = [json!(["click", "Take Screenshot"]), json!(["wait", 300])];
    ours.act(&json!([&take[0], &take[1], &take[0], &take[1], &take[0], &take[1], ["look"]]))?;
    ours.window(1)?;
    let left = trays()?.iter().map(|t| Ok(fs::read_dir(t)?.flatten().map(|f| f.file_name()).collect::<Vec<_>>())).collect::<Result<Vec<_>>>()?;
    ensure!(left == [["2.png"]], "{left:?}");
    ours.act(&json!([["key", "escape"]]))?;
    answer.recv_timeout(Duration::from_secs(5))?;
    ensure!(trays()?.is_empty(), "pictures are left");
    Ok(())
}

impl Desk {
    /// Its windows that are there now, as processes. Other tests have some as well.
    fn windows(&self) -> Result<Vec<String>> {
        let process = DBusProxy::new(&self.side.bus)?.get_connection_unix_process_id(self.side.name.try_into()?)?;
        let found = Command::new("pgrep").args(["-x", "-P", &process.to_string(), "portal-window"]).output()?;
        Ok(String::from_utf8_lossy(&found.stdout).split_whitespace().map(str::to_owned).collect())
    }
}

type Begin = Box<dyn Fn(&Desk, u64) -> Result<Receiver<String>> + Sync>;

/// The part, what it says when somebody closes it, and how to ask
fn every_question() -> Vec<(&'static str, &'static str, Begin)> {
    let none = Options::new;
    let set = move || BTreeMap::from([("set-on", value("both"))]);
    let devices = || vec![("device", BTreeMap::<&str, OwnedValue>::new(), BTreeMap::<&str, OwnedValue>::new())];
    vec![
        ("Wallpaper", "uint32 1", Box::new(move |d, n| d.begin("Wallpaper", "SetWallpaperURI", &(handle(n), "a", "", "file:///a", set())))),
        ("DynamicLauncher", "uint32 1, {}", Box::new(move |d, n| d.begin("DynamicLauncher", "PrepareInstall", &(handle(n), "a", "", "Name", icon(&mut Random(1)), none())))),
        ("Access", "org.freedesktop.DBus.Error.Failed", Box::new(move |d, n| d.begin("Access", "AccessDialog", &(handle(n), "a", "", "Title", "", "", none())))),
        ("AppChooser", "uint32 1, {}", Box::new(move |d, n| d.begin("AppChooser", "ChooseApplication", &(handle(n), "a", "", vec!["org.example.Known"], none())))),
        ("Account", "uint32 1, {}", Box::new(move |d, n| d.begin("Account", "GetUserInformation", &(handle(n), "a", "", none())))),
        ("Usb", "uint32 1, {}", Box::new(move |d, n| d.begin("Usb", "AcquireDevices", &(handle(n), "", "a", devices(), none())))),
    ]
}

/// Whatever happens, there is one answer, and the window goes.
#[test]
#[ignore = "needs KDE's program"]
fn every_question_ends() -> Result<()> {
    let desks = desks(|_| Ok(()))?;
    let soon = Duration::from_secs(10);
    let ours = &desks[1];
    let gone = || -> Result<()> {
        let start = Instant::now();
        while !ours.windows()?.is_empty() {
            ensure!(start.elapsed() < Duration::from_secs(5), "a window stays");
            thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    };
    for (i, (part, closed, ask)) in every_question().iter().enumerate() {
        let n = 100 * i as u64;
        // The program doesn't want to know any more. In KDE's, nobody can close the window for names.
        let answers = both_desks(&desks, |d| {
            if *part == "Account" && d.side.name == KDE[1] {
                return Ok(String::new());
            }
            let answer = ask(d, n)?;
            d.window(0)?;
            let done = d.side.call(&request(n), &format!("{PORTAL}.Request"), "Close", &());
            ensure!(done.is_empty(), "{part}: {done}");
            Ok(answer.recv_timeout(soon)?)
        })?;
        ensure!(answers[1] == *closed && (*part == "Access" || *part == "Account" || answers[0] == answers[1]), "{part}: {answers:?}");
        gone()?;
        // At once
        let answer = ask(ours, n + 1)?;
        let done = ours.side.call(&request(n + 1), &format!("{PORTAL}.Request"), "Close", &());
        ensure!(done.is_empty() && answer.recv_timeout(soon)? == *closed, "{part}: {done}");
        let done = ours.side.call(&request(n + 1), &format!("{PORTAL}.Request"), "Close", &());
        ensure!(done.contains("UnknownMethod"), "{part} is closed twice: {done}");
        gone()?;
        // The window crashes.
        let answer = ask(ours, n + 2)?;
        ours.window(0)?;
        ensure!(Command::new("kill").arg("-9").args(ours.windows()?).status()?.success());
        let said = answer.recv_timeout(soon)?;
        ensure!(said == *closed || said == closed.replace("uint32 1", "uint32 2"), "{part}: {said}");
        ensure!(said != "uint32 1", "{part}: nobody has said no");
        // xdg-desktop-portal is gone.
        let answer = ask(ours, n + 3)?;
        ours.window(0)?;
        ours.side.others.release_name("org.freedesktop.portal.Desktop")?;
        ensure!(answer.recv_timeout(soon)? == *closed);
        gone()?;
        ours.side.others.request_name("org.freedesktop.portal.Desktop")?;
        // Something else is in the call.
        for (member, body) in [("Nothing", ("", 1u32)), ("AccessDialog", ("", 2)), ("SetWallpaperURI", ("", 3)), ("ComposeEmail", ("", 4))] {
            let error = ours.side.call(PATH, &format!("{PORTAL}.{part}"), member, &body);
            ensure!(error.contains("UnknownMethod"), "{part} {member}: {error}");
        }
        ensure!(ours.windows()?.is_empty());
    }
    // Several at once: only some are shown, and all get an answer.
    let (_, closed, ask) = &every_question()[0];
    let answers = (0..12).map(|n| ask(ours, 1000 + n)).collect::<Result<Vec<_>>>()?;
    thread::sleep(Duration::from_secs(2));
    let count = ours.windows()?.len();
    ensure!((1..=3).contains(&count), "{count} windows");
    for n in (0..12).rev() {
        ours.side.call(&request(1000 + n), &format!("{PORTAL}.Request"), "Close", &());
    }
    for answer in answers {
        ensure!(answer.recv_timeout(soon)? == *closed);
    }
    gone()?;
    // All of that without KDE's program
    ensure!(!DBusProxy::new(&ours.side.bus)?.name_has_owner(KDE[1].try_into()?)?);
    Ok(())
}

/// Ours only: KDE's takes any Enter for a yes.
#[test]
#[ignore = "needs a window"]
fn nobody_agrees_by_accident() -> Result<()> {
    let ours = Desk::new(OURS, |_| Ok(()))?;
    let question = |yes: &str| (handle(1), "org.example.Known", "", "Title", "", "", BTreeMap::from([("grant_label", value(yes))]));
    // Somebody is typing, or clicks where the button appears.
    let steps = [json!(["key", "enter"]), json!(["key", "space"]), json!(["wait", 700]), json!(["key", "enter"]), json!(["key", "space"]), json!(["wait", 200]), json!(["look"])];
    let answer = ours.begin("Access", "AccessDialog", &question("Yes"))?;
    ours.window(0)?;
    ours.act(&json!(steps))?;
    if let Ok(said) = answer.recv_timeout(Duration::from_secs(2)) {
        anyhow::bail!("a key that somebody pressed for something else means {said}: {}", fs::read_to_string(ours.file("asked"))?);
    }
    ours.window(1)?;
    ensure!(answer.try_recv().is_err(), "a key that somebody pressed for something else means yes");
    // A click where the button appears
    let answer_to_click = |wait: u64| -> Result<Receiver<String>> {
        let answer = ours.begin("Access", "AccessDialog", &question("Yes"))?;
        ours.window(0)?;
        ours.act(&json!([["wait", wait], ["poke", "Yes"], ["wait", 100], ["look"]]))?;
        Ok(answer)
    };
    // Whoever goes to the button means it.
    ours.act(&json!([["key", "tab"], ["key", "enter"]]))?;
    let said = answer.recv_timeout(Duration::from_secs(5))?;
    ensure!(said.starts_with("uint32 0, "), "{said}");
    let answer = ours.begin("Access", "AccessDialog", &question("Yes"))?;
    ours.window(0)?;
    ours.act(&json!([["key", "escape"]]))?;
    ensure!(answer.recv_timeout(Duration::from_secs(5))?.starts_with("uint32 1, "));
    let answer = answer_to_click(0)?;
    ours.window(1)?;
    ensure!(answer.try_recv().is_err(), "a click that was meant for something else means yes");
    ours.act(&json!([["key", "escape"]]))?;
    ensure!(answer.recv_timeout(Duration::from_secs(5))?.starts_with("uint32 1, "));
    ensure!(answer_to_click(600)?.recv_timeout(Duration::from_secs(5))?.starts_with("uint32 0, "));
    ours.no_mistakes()?;
    // However much a program says, both buttons are inside the window.
    let much = "<img src='file:///x'> lots of text\n".repeat(500);
    let choices: Vec<OneChoice> = (0..60).map(|i| (format!("{i}"), much[..300].into(), vec![], "true".into())).collect();
    let options = BTreeMap::from([("choices", value(choices))]);
    let answer = ours.begin("Access", "AccessDialog", &(handle(2), "org.example.Known", "", &much, &much, &much, options))?;
    let window = ours.window(0)?;
    let height = window["size"][1].as_i64().unwrap_or(i64::MAX);
    ensure!(height <= 700 && list(&window, "buttons") == ["OK", "Cancel"] && list(&window, "formatted").is_empty(), "{height} {:?}", window["buttons"]);
    ours.act(&json!([["click", "Cancel"]]))?;
    ensure!(answer.recv_timeout(Duration::from_secs(5))?.starts_with("uint32 1, "));
    Ok(())
}

/// How long people wait for a window, and what it needs
#[test]
#[ignore = "needs KDE's program"]
fn same_cost_of_windows() -> Result<()> {
    let ask = |d: &Desk, n| -> Result<Duration> {
        let start = Instant::now();
        let answer = d.begin("Access", "AccessDialog", &(handle(n), "org.example.Known", "", "Title", "", "Body", Options::new()))?;
        d.window(0)?;
        let time = start.elapsed();
        if d.side.name == OURS[1] {
            let memory = fs::read_to_string(format!("/proc/{}/smaps_rollup", d.windows()?.first().context("no window")?))?;
            let number = |key: &str| memory.lines().filter(|l| l.starts_with(key)).filter_map(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).sum::<u64>();
            println!("our window: {} kB of its own, {} kB in all", number("Private"), number("Rss:"));
        }
        d.act(&json!([["key", "escape"]]))?;
        answer.recv_timeout(Duration::from_secs(5))?;
        Ok(time)
    };
    for (name, which) in [("KDE's", KDE), ("ours", OURS)] {
        let start = Instant::now();
        let desk = Desk::new(which, |_| Ok(()))?;
        let ready = start.elapsed();
        let before = desk.side.world.cost()?;
        let times = (0..4).map(|n| ask(&desk, n)).collect::<Result<Vec<_>>>()?;
        println!("{name}: ready after {ready:?}, windows after {times:?}, (own memory, all memory, work) before {before:?} and after {:?}", desk.side.world.cost()?);
    }
    Ok(())
}
