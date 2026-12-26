// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What KDE's does differently, or what can't be seen from both at once.
use super::*;
use std::fmt::Write as _;
use std::io::Read;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use zbus::blocking::connection;
use zbus::interface;
use zbus::zvariant::Fd;

const OURS_ONLY: usize = 1;
/// Longer than it takes until something new is written
const WRITTEN: Duration = Duration::from_millis(900);

impl Side {
    fn folder(&self) -> PathBuf { self.world.folder.join("home/.local/share/kwalletd") }

    fn files(&self) -> BTreeSet<String> { fs::read_dir(self.folder()).into_iter().flatten().flatten().map(|f| f.file_name().to_string_lossy().into_owned()).collect() }

    fn put(&self, key: &str, value: &str) -> Result<()> {
        ensure!(self.wallet("writePassword", &["f".into(), key.to_owned().into(), value.to_owned().into()]) == json!("0"), "{key} isn't written");
        Ok(())
    }

    fn get(&self, key: &str) -> Json { self.wallet("readPassword", &["f".into(), key.to_owned().into()]) }

    fn is_open(&self, wallet: &'static str) -> bool { self.kwallet("isOpen", vec![wallet.into()]) == json!("true") }

    fn wallets(&self) -> Json { self.kwallet("wallets", vec![]) }
}

fn until(what: &str, mut is_so: impl FnMut() -> bool) -> Result<()> {
    let start = Instant::now();
    while !is_so() {
        ensure!(start.elapsed() < PATIENCE, "not yet: {what}");
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

struct Manager;

#[interface(name = "org.freedesktop.login1.Manager")]
impl Manager {
    #[zbus(name = "GetSessionByPID")]
    fn session(&self, _pid: u32) -> OwnedObjectPath { OwnedObjectPath::try_from("/org/freedesktop/login1/session/_1").expect("path") }
}

struct Login(&'static str);

#[interface(name = "org.freedesktop.login1.Session")]
impl Login {
    #[zbus(property)]
    fn state(&self) -> &str { self.0 }
}

#[test]
#[ignore = "needs KDE's program"]
fn own_login() -> Result<()> {
    let mut side = Side::with(OURS_ONLY, "")?;
    let logind = connection::Builder::address(&*side.world.system.address)?.name("org.freedesktop.login1")?.serve_at("/org/freedesktop/login1", Manager)?.serve_at("/org/freedesktop/login1/session/_1", Login("active"))?.build()?;
    // Something in the desktop was faster than the desktop. The login has the key, so the first one makes room.
    side.second = Some(side.world.command(&format!("{} {OURS}/wallet", login())).spawn()?);
    until("the first one ends", || !side.world.running())?;
    side.wait_for(NAMES[2])?;
    until("the new wallet is open", || side.is_open("kdewallet"))?;
    side.open()?;
    side.put("k", "x")?;
    ensure!(side.is_quiet(), "it asks");
    // It ends with the desktop, and what is new is in the file.
    let state = logind.object_server().interface::<_, Login>("/org/freedesktop/login1/session/_1")?;
    state.get_mut().0 = "closing";
    zbus::block_on(state.get().state_changed(state.signal_emitter()))?;
    let mut second = side.second.take().context("no login")?;
    until("it ends with the desktop", || second.try_wait().is_ok_and(|s| s.is_some()))?;
    state.get_mut().0 = "active";
    side.start(&login())?;
    side.open()?;
    ensure!(side.get("k") == json!("x"), "it has forgotten something: {}", side.log());
    // The password of the login can be another one. Then it asks when somebody needs it.
    side.end();
    side.start("/tmp/login.py other")?;
    ensure!(!side.is_open("kdewallet") && side.is_quiet(), "{}", side.log());
    let opened = side.open_later("kdewallet");
    side.question()?;
    side.say(Some(PASSWORD))?;
    side.handle = opened.recv_timeout(PATIENCE)?;
    ensure!(side.get("k") == json!("x"), "it has something else in it");
    Ok(())
}

/// Whenever it is killed, everything older than a second is still there.
#[test]
#[ignore = "needs KDE's program"]
fn own_power_cut() -> Result<()> {
    let mut r = Random(5);
    let mut side = Side::new(OURS_ONLY)?;
    let mut known = 0;
    for round in 0..12 {
        side.open()?;
        let (start, end) = (Instant::now(), Duration::from_millis(500 + r.below(1500)));
        let (mut next, mut safe) = (known, known);
        while start.elapsed() < end {
            side.put(&format!("k{next}"), &"x".repeat(r.below(200) as usize))?;
            next += 1;
            if start.elapsed() + WRITTEN < end {
                safe = next;
            }
        }
        side.world.stop();
        side.start(&login())?;
        side.open()?;
        let there = side.wallet("entryList", &["f".into()]);
        let there: BTreeSet<&str> = there.as_array().into_iter().flatten().filter_map(Json::as_str).collect();
        let all: BTreeSet<String> = (0..there.len()).map(|i| format!("k{i}")).collect();
        ensure!(there.iter().all(|k| all.contains(*k)), "round {round}: some are missing in between: {there:?}");
        ensure!((safe..=next).contains(&there.len()), "round {round}: {} of {next}, at least {safe}", there.len());
        ensure!(side.find(&[("server", "f")])?.len() == there.len(), "round {round}: other programs find something else");
        known = there.len();
    }
    ensure!(known > 50, "only {known}");
    ensure!(side.files() == ["kdewallet.kwl", "kdewallet.salt", "kdewallet_attributes.json"].map(Into::into).into(), "something is left: {:?}", side.files());
    println!("{known} entries in 12 rounds");
    Ok(())
}

/// The user logs out just when it writes something. Nothing is lost, however new it is.
#[test]
#[ignore = "needs KDE's program"]
fn own_logout() -> Result<()> {
    let mut r = Random(6);
    let mut side = Side::new(OURS_ONLY)?;
    let files = ["kdewallet.kwl", "kdewallet.salt", "kdewallet_attributes.json"].map(Into::into).into();
    side.open()?;
    // Writing takes longer with more in it.
    side.put("much", &"x".repeat(4_000_000))?;
    for round in 0..25 {
        side.open()?;
        let key = format!("k{round}");
        side.put(&key, "x")?;
        thread::sleep(Duration::from_millis(480 + r.below(120)));
        side.world.quit()?;
        ensure!(side.files() == files, "round {round}: something is left: {:?}", side.files());
        side.start(&login())?;
        side.open()?;
        ensure!(side.get(&key) == json!("x"), "round {round}: it's lost");
    }
    Ok(())
}

/// Somebody else changes the files, for example a program that has them on several computers.
#[test]
#[ignore = "needs KDE's program"]
fn own_other_files() -> Result<()> {
    let mut side = Side::new(OURS_ONLY)?;
    side.open()?;
    side.put("k", "old")?;
    thread::sleep(WRITTEN);
    let (file, old) = (side.folder().join("kdewallet.kwl"), side.world.folder.join("old"));
    fs::copy(&file, &old)?;
    side.put("k", "new")?;
    side.put("k2", "new")?;
    thread::sleep(WRITTEN);
    let new = side.world.folder.join("new");
    fs::copy(&file, &new)?;
    let bring_back = |which: &PathBuf| -> Result<()> {
        fs::copy(which, file.with_extension("part"))?;
        Ok(fs::rename(file.with_extension("part"), &file)?)
    };
    bring_back(&old)?;
    until("it sees the other file", || side.get("k") == json!("old"))?;
    ensure!(side.wallet("entryList", &["f".into()]) == json!(["k"]) && side.is_open("kdewallet"), "it isn't the other file");
    // Both have something new. Nobody's is lost.
    side.put("k3", "ours")?;
    bring_back(&new)?;
    thread::sleep(WRITTEN * 2);
    ensure!(side.get("k3") == json!("ours"), "ours is gone");
    let copies: Vec<_> = side.files().into_iter().filter(|f| f.starts_with("kdewallet.2")).collect();
    ensure!(copies.len() == 1 && fs::read(side.folder().join(&copies[0]).join("kdewallet.kwl"))? == fs::read(&new)?, "no copy: {:?}", side.files());
    ensure!(side.folder().join(&copies[0]).join("kdewallet.salt").exists(), "nobody could open it");
    // The same bytes once more are nothing new.
    side.put("k4", "ours")?;
    bring_back(&file)?;
    thread::sleep(WRITTEN * 2);
    ensure!(side.files().iter().filter(|f| f.starts_with("kdewallet.2")).count() == 1, "one more: {:?}", side.files());
    // For a moment, it's gone. What is new then isn't lost, and neither is the salt.
    side.put("k5", "ours")?;
    for kind in ["kwl", "salt"] {
        fs::remove_file(file.with_extension(kind))?;
    }
    thread::sleep(WRITTEN * 2);
    ensure!(side.get("k5") == json!("ours") && file.exists() && file.with_extension("salt").exists(), "it isn't back: {:?}", side.files());
    side.restart(&login())?;
    side.open()?;
    ensure!(side.get("k5") == json!("ours") && side.get("k3") == json!("ours") && side.is_quiet(), "the password doesn't open it any more");
    ensure!(side.wallets() == json!(["kdewallet"]), "{}", side.wallets());
    // A second one comes and goes.
    fs::copy(&old, side.folder().join("other%20one.kwl"))?;
    fs::copy(side.folder().join("kdewallet.salt"), side.folder().join("other%20one.salt"))?;
    until("it sees the second one", || side.wallets().as_array().is_some_and(|w| w.len() == 2))?;
    let name = side.wallets()[1].as_str().context("name")?.to_owned();
    ensure!(!side.is_open("other%20one") && side.ask(SERVICE, "SearchItems", vec![HashMap::from([("user".to_owned(), "k".to_owned())]).into()])[0] != json!([]), "{name}");
    fs::remove_file(side.folder().join("other%20one.kwl"))?;
    until("the second one is gone", || side.wallets() == json!(["kdewallet"]))?;
    Ok(())
}

type Log = Arc<Mutex<Vec<String>>>;

struct Panel(Log);

#[interface(name = "org.freedesktop.Notifications")]
impl Panel {
    #[allow(clippy::too_many_arguments)]
    fn notify(&self, _program: &str, _old: u32, _icon: &str, title: &str, text: &str, _buttons: Vec<String>, _hints: HashMap<String, OwnedValue>, _time: i32) -> u32 {
        self.0.lock().expect("log").push(format!("{title}: {text}"));
        1
    }

    fn get_capabilities(&self) -> Vec<String> { vec!["body".into()] }
}

/// The user hears about it, nothing closes, and later it is written.
#[test]
#[ignore = "needs KDE's program"]
fn own_full_disk() -> Result<()> {
    let mut side = Side::with(OURS_ONLY, "")?;
    side.end();
    fs::create_dir_all(side.folder())?;
    let folder = side.folder().to_string_lossy().into_owned();
    ensure!(Command::new("mount").args(["-t", "tmpfs", "-o", "size=128k", "tmpfs", &folder]).status()?.success(), "no small disk");
    let log = Log::default();
    let _panel = connection::Builder::address(&*side.world.session.address)?.name("org.freedesktop.Notifications")?.serve_at("/org/freedesktop/Notifications", Panel(log.clone()))?.build()?;
    side.start(&login())?;
    side.open()?;
    side.put("k", "old")?;
    thread::sleep(WRITTEN);
    let before = fs::read(side.folder().join("kdewallet.kwl"))?;
    let _ = fs::write(side.folder().join("big"), vec![1; 1 << 20]);
    side.put("k", "new")?;
    until("the user hears about it", || !log.lock().expect("log").is_empty())?;
    println!("{:?}", log.lock().expect("log"));
    ensure!(fs::read(side.folder().join("kdewallet.kwl"))? == before, "the old file is broken");
    let locked = side.ask(SERVICE, "Lock", vec![vec![ObjectPath::try_from(WALLET)?].into()]);
    ensure!(locked.get("error").is_some() && side.is_open("kdewallet") && side.get("k") == json!("new"), "it closes although nothing is written: {locked}");
    fs::remove_file(side.folder().join("big"))?;
    let locked = side.ask(SERVICE, "Lock", vec![vec![ObjectPath::try_from(WALLET)?].into()]);
    ensure!(locked == json!([[WALLET], "/"]) && !side.is_open("kdewallet"), "{locked}");
    side.restart(&login())?;
    side.open()?;
    ensure!(side.get("k") == json!("new"), "it isn't in the file");
    side.end();
    Command::new("umount").arg(&folder).status()?;
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn own_new_wallet() -> Result<()> {
    let mut side = Side::with(OURS_ONLY, "")?;
    let before = side.files();
    let opened = side.open_later("neu ö");
    let question = side.question()?;
    ensure!(question[2].as_array().is_some_and(|f| f.len() == 2) && question[1].as_str().is_some_and(|t| t.contains("neu ö")), "{question}");
    side.say(None)?;
    ensure!(opened.recv_timeout(PATIENCE)? < 0 && side.files() == before && side.wallets() == json!([]), "it has made something: {:?}", side.files());
    let opened = side.open_later("neu ö");
    side.question()?;
    side.say_all(&[PASSWORD, PASSWORD])?;
    side.handle = opened.recv_timeout(PATIENCE)?;
    side.put("k", "x")?;
    ensure!(side.wallets() == json!(["neu ö"]), "{}", side.wallets());
    // Other programs can make one, too, with another name for it.
    let properties = HashMap::from([("org.freedesktop.Secret.Collection.Label".to_owned(), Value::from("Für Mail"))]);
    let answer = side.ask(SERVICE, "CreateCollection", vec![properties.into(), "mail".into()]);
    let prompt = side.prompt(answer[1].as_str().context("no question")?)?;
    side.question()?;
    side.say_all(&["", ""])?;
    let end = prompt.end()?;
    let path = end[1]["o"].as_str().context("no path")?.to_owned();
    ensure!(end[0] == json!("false") && side.ask(SERVICE, "ReadAlias", vec!["mail".into()]) == json!(path), "{end}");
    ensure!(side.property(&path, COLLECTION, "Label") == json!({ "s": "Für Mail" }), "it has another name");
    // Everything goes with it when it gets another name, and when it goes.
    let label = || ("org.freedesktop.Secret.Item.Label".to_owned(), Value::from("x"));
    let about = HashMap::from([("n".to_owned(), "1".to_owned())]);
    // The second one says nothing about itself. It must not take the place of the first one.
    for properties in [HashMap::from([label(), ("org.freedesktop.Secret.Item.Attributes".to_owned(), about.into())]), HashMap::from([label()])] {
        let made = side.ask([SERVICE[0], "/org/freedesktop/secrets/aliases/mail", COLLECTION], "CreateItem", vec![properties.into(), side.secret(b"x", "text/plain"), true.into()]);
        ensure!(made[0].as_str().is_some_and(|p| p.starts_with(&path)), "{made}");
    }
    let items = |side: &Side| side.property(&path, COLLECTION, "Items")["ao"].as_array().map(Vec::len);
    ensure!(items(&side) == Some(2) && side.everything()?.len() == 3, "{:?}", side.everything()?);
    side.ask([SERVICE[0], &path, "org.freedesktop.DBus.Properties"], "Set", vec![COLLECTION.into(), "Label".into(), Value::Value(Box::new("Briefe".into()))]);
    ensure!(side.property("/org/freedesktop/secrets/aliases/mail", COLLECTION, "Label") == json!({ "s": "Briefe" }), "{:?}", side.files());
    ensure!(side.wallets() == json!(["Briefe", "neu ö"]) && items(&side) == Some(2) && side.everything()?.len() == 3, "{} {:?}", side.wallets(), side.everything()?);
    ensure!(side.files().iter().filter(|f| f.starts_with("Briefe")).count() == 3 && !side.files().iter().any(|f| f.contains("Mail")), "{:?}", side.files());
    // One without a password opens without a question.
    side.restart("")?;
    ensure!(side.open_later("Briefe").recv_timeout(PATIENCE)? > 0 && side.is_quiet(), "it asks");
    // Its path comes from its name, but only at the start.
    let path = side.ask(SERVICE, "ReadAlias", vec!["mail".into()]).as_str().context("no alias")?.to_owned();
    ensure!(path.ends_with("/Briefe") && side.everything()?.len() == 3, "{path}: {:?}", side.everything()?);
    side.ask([SERVICE[0], &path, COLLECTION], "Delete", vec![]);
    let alias = side.world.read("config/kwalletrc").unwrap_or_default();
    ensure!(side.ask(SERVICE, "ReadAlias", vec!["mail".into()]) == json!("/") && !side.files().iter().any(|f| f.starts_with("Briefe")) && !alias.contains("Briefe"), "{:?}\n{alias}", side.files());
    // KDE's can open the one that is left.
    side.swap("")?;
    let opened = side.open_later("neu ö");
    side.question()?;
    side.say(Some(PASSWORD))?;
    side.handle = opened.recv_timeout(PATIENCE)?;
    ensure!(side.get("k") == json!("x"), "KDE's doesn't open it");
    Ok(())
}

const MAIL: &str = "/org/freedesktop/secrets/aliases/mail";

/// What the review of our service has found
#[test]
#[ignore = "needs KDE's program"]
fn own_rules() -> Result<()> {
    let mut side = Side::new(OURS_ONLY)?;
    side.open()?;
    let error = |name: &str| json!({ "error": name });
    // Git has one password for each protocol, and only looks for the one that it needs.
    let git = |protocol: &'static str| [("server", "host"), ("user", "me"), ("protocol", protocol), ("xdg:schema", "org.git.Password")];
    let make = |side: &Side, about: &[(&str, &str)], text: &str| {
        let about: HashMap<String, String> = about.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        let properties = HashMap::from([("org.freedesktop.Secret.Item.Label".to_owned(), Value::from("Git")), ("org.freedesktop.Secret.Item.Attributes".to_owned(), about.into())]);
        side.ask([SERVICE[0], WALLET, COLLECTION], "CreateItem", vec![properties.into(), side.secret(text.as_bytes(), "text/plain"), true.into()])[0].as_str().map(str::to_owned).context("no item")
    };
    let [https, smtp] = ["https", "smtp"].map(|p| make(&side, &git(p), p));
    let (https, smtp) = (https?, smtp?);
    ensure!(https != smtp && make(&side, &git("smtp"), "new")? == smtp && side.find(&git("https"))? == [https], "one has taken the place of the other");
    // A program that knows less about it doesn't mean all of them.
    ensure!(make(&side, &git("smtp")[..2], "x")? != smtp && side.find(&[])?.len() == 3, "{:?}", side.everything()?);
    // Python's library makes a wallet when it hears this.
    let nobody = side.property("/org/freedesktop/secrets/collection/nobody", COLLECTION, "Label");
    ensure!(nobody == error("org.freedesktop.DBus.Error.UnknownObject"), "{nobody}");
    // Browsers would make a new password if this one were empty.
    let own = std::mem::replace(&mut side.handle, 12345);
    for (method, what) in [("readPassword", 2), ("readEntry", 2), ("readMap", 2), ("hasEntry", 2), ("hasFolder", 1)] {
        let answer = side.wallet(method, &vec![Value::from("f"); what]);
        ensure!(answer == error("org.freedesktop.DBus.Error.Failed"), "{method}: {answer}");
    }
    side.handle = own;
    ensure!(side.get("nothing") == json!(""), "{}", side.get("nothing"));
    // Something that isn't a map doesn't take the place of one.
    let map = [0u32.to_be_bytes().to_vec(), vec![0; 3], vec![255; 9]];
    let write = |side: &Side, bytes: &[u8]| side.wallet("writeMap", &["f".into(), "map".into(), bytes.to_vec().into()]);
    ensure!(write(&side, &map[0]) == json!("0") && write(&side, &map[1]) == json!("-1") && write(&side, &map[2]) == json!("-1"), "it takes anything");
    ensure!(side.wallet("readMap", &["f".into(), "map".into()]) == json!("00000000"), "it's gone");
    // A new folder without anything in it is there, whoever asks.
    side.wallet("createFolder", &["empty".into()]);
    ensure!(side.wallet("hasFolder", &["empty".into()]) == json!("true"), "there's no folder");
    ensure!(side.kwallet("folderDoesNotExist", vec!["kdewallet".into(), "empty".into()]) == json!("false"), "there's no folder for others");
    // Whoever opens it again and again gets the same number in the end.
    let mut numbers = BTreeSet::new();
    for _ in 0..300 {
        side.open()?;
        numbers.insert(side.handle);
    }
    ensure!(numbers.len() <= 100, "{} numbers", numbers.len());
    // Nobody hears about a question that isn't wanted any more, and nothing comes of it.
    let properties = || HashMap::from([("org.freedesktop.Secret.Collection.Label".to_owned(), Value::from("Mail"))]);
    let answer = side.ask(SERVICE, "CreateCollection", vec![properties().into(), "mail".into()]);
    let path = answer[1].as_str().context("no question")?.to_owned();
    let prompt = side.prompt(&path)?;
    side.question()?;
    side.ask([SERVICE[0], &path, "org.freedesktop.Secret.Prompt"], "Dismiss", vec![]);
    let end = prompt.end()?;
    ensure!(end[0] == json!("true"), "{end}");
    side.say_all(&["", ""])?;
    thread::sleep(WRITTEN);
    ensure!(side.wallets() == json!(["kdewallet"]), "{}", side.wallets());
    let _ = fs::remove_file(side.world.folder.join("home/say"));
    // With the same other name, there's only one.
    side.ask(SERVICE, "SetAlias", vec!["mail".into(), ObjectPath::from_static_str(WALLET)?.into()]);
    ensure!(side.property(MAIL, COLLECTION, "Label") == json!({ "s": "kdewallet" }), "no other name");
    ensure!(side.ask(SERVICE, "CreateCollection", vec![properties().into(), "mail".into()]) == json!([WALLET, "/"]), "it would make a second one");
    side.ask(SERVICE, "SetAlias", vec!["mail".into(), ObjectPath::from_static_str("/")?.into()]);
    ensure!(side.ask(SERVICE, "ReadAlias", vec!["mail".into()]) == json!("/") && side.property(MAIL, COLLECTION, "Label")["error"].is_string(), "the other name is still there");
    let answer = side.ask(SERVICE, "SetAlias", vec!["default".into(), ObjectPath::from_static_str("/")?.into()]);
    ensure!(answer == error("org.freedesktop.DBus.Error.NotSupported") && side.ask(SERVICE, "ReadAlias", vec!["default".into()]) == json!(WALLET), "{answer}");
    // Whoever sets something and asks for it right away gets what's new.
    let set = |name: &'static str, value: Value<'static>| side.ask([SERVICE[0], &smtp, "org.freedesktop.DBus.Properties"], "Set", vec![ITEM.into(), name.into(), Value::Value(Box::new(value))]);
    for n in 0..50 {
        let answer = set("Label", format!("n {n}").into());
        ensure!(answer == json!(null) && side.property(&smtp, ITEM, "Label") == json!({ "s": format!("n {n}") }), "{answer}");
    }
    Ok(())
}

/// The first program that wants to keep something makes a wallet that opens with the next login.
#[test]
#[ignore = "needs KDE's program"]
fn own_first_wallet() -> Result<()> {
    let mut side = Side::with(OURS_ONLY, "")?;
    let mut store = side.world.command("secret-tool store --label=Mail mail me").stdin(Stdio::piped()).spawn()?;
    store.stdin.take().context("no input")?.write_all(b"x")?;
    side.question()?;
    side.say_all(&[PASSWORD, PASSWORD])?;
    ensure!(store.wait()?.success() && side.wallets() == json!(["kdewallet"]), "{}", side.wallets());
    side.restart(&login())?;
    ensure!(side.is_open("kdewallet") && side.everything()?.iter().any(|e| e.contains("Mail")), "the login doesn't open it: {}", side.log());
    Ok(())
}

#[test]
#[ignore = "needs KDE's program"]
fn own_new_password() -> Result<()> {
    let mut side = Side::new(OURS_ONLY)?;
    side.open()?;
    side.put("k", "x")?;
    side.kwallet("changePassword", vec!["kdewallet".into(), 0i64.into(), APP.into()]);
    let question = side.question()?;
    ensure!(question[2].as_array().is_some_and(|f| f.len() == 2), "{question}");
    side.say_all(&["näu", "näu"])?;
    let file = side.folder().join("kdewallet.kwl");
    let before = fs::read(&file)?;
    until("it is written", || fs::read(&file).is_ok_and(|f| f != before))?;
    ensure!(side.get("k") == json!("x") && side.is_open("kdewallet"), "it's gone");
    for is_kde in [false, true] {
        if is_kde { side.swap("")? } else { side.restart(&login())? };
        ensure!(!side.is_open("kdewallet"), "the old password still opens it");
        let opened = side.open_later("kdewallet");
        for password in [PASSWORD, "näu"] {
            side.question()?;
            side.say(Some(password))?;
        }
        side.handle = opened.recv_timeout(PATIENCE)?;
        ensure!(side.get("k") == json!("x"), "it has something else in it, with KDE's: {is_kde}");
    }
    Ok(())
}

/// Close When Idle
#[test]
#[ignore = "needs KDE's program"]
fn own_idle() -> Result<()> {
    let mut side = Side::new(OURS_ONLY)?;
    side.open()?;
    side.put("k", "x")?;
    side.world.write("config/kwalletrc", "[Wallet]\nFirst Use=false\nClose When Idle=true\nIdle Timeout=0\n")?;
    side.restart(&login())?;
    until("it closes", || !side.is_open("kdewallet"))?;
    let opened = side.open_later("kdewallet");
    side.question()?;
    side.say(Some(PASSWORD))?;
    ensure!(opened.recv_timeout(PATIENCE)? > 0, "it doesn't open");
    Ok(())
}

/// What both say on the bus after each change. KDE's calls most changed entries new ones, mixes up the wallet and the folder
/// now and then, and doesn't say that a wallet is closed.
#[test]
#[ignore = "needs KDE's program"]
fn same_signals() -> Result<()> {
    let sides = [Side::new(0)?, Side::new(1)?];
    let mut heard = Vec::new();
    for side in &sides {
        let log: Log = Arc::default();
        let rule = MatchRule::builder().msg_type(Type::Signal).build();
        let (messages, own) = (MessageIterator::for_match_rule(rule, &side.bus, Some(1024))?, log.clone());
        thread::spawn(move || {
            for message in messages.flatten() {
                let (header, body) = (message.header(), message.body());
                let (path, interface, name) = (header.path().map(|p| p.to_string()).unwrap_or_default(), header.interface().map(|i| i.to_string()).unwrap_or_default(), header.member().map(|m| m.to_string()).unwrap_or_default());
                if interface != "org.freedesktop.DBus" && !path.contains("/aliases/") && !path.contains("kwalletd5") {
                    let what = body.deserialize::<zbus::zvariant::Structure<'_>>().map_or(json!(null), |s| show(&Value::Structure(s)));
                    own.lock().expect("log").push(format!("{path} {interface}.{name} {} {what}", body.signature()));
                }
            }
        });
        heard.push(log);
    }
    let entry = |side: &Side, label: &'static str| -> Vec<Value<'static>> {
        let about = HashMap::from([("n".to_owned(), label.to_owned())]);
        let properties = HashMap::from([("org.freedesktop.Secret.Item.Label".to_owned(), Value::from(label)), ("org.freedesktop.Secret.Item.Attributes".to_owned(), about.into())]);
        vec![properties.into(), side.secret(b"x", "text/plain"), true.into()]
    };
    let set = |side: &Side, name: &'static str, value: Value<'static>| {
        let path = side.find(&[("n", "a")]).ok().and_then(|p| p.first().cloned()).unwrap_or_default();
        side.ask([SERVICE[0], &path, "org.freedesktop.DBus.Properties"], "Set", vec![ITEM.into(), name.into(), Value::Value(Box::new(value))])
    };
    let handles: Vec<Json> = sides.iter().map(|s| s.kwallet("open", vec!["kdewallet".into(), 0i64.into(), APP.into()])).collect();
    let wallet = |n: usize, method: &str, what: &[&'static str]| {
        let mut all = vec![Value::from(handles[n].as_str().and_then(|h| h.parse::<i32>().ok()).unwrap_or(-1))];
        all.extend(what.iter().map(|w| Value::from(*w)));
        all.push(APP.into());
        sides[n].kwallet(method, all)
    };
    type Step<'a> = (&'static str, &'static [&'static str], Box<dyn Fn(usize) -> Json + 'a>);
    let steps: Vec<Step<'_>> = vec![
        ("create", &["Collection.ItemCreated", "PropertiesChanged"], Box::new(|n| tidy(sides[n].ask([SERVICE[0], WALLET, COLLECTION], "CreateItem", entry(&sides[n], "a"))))),
        ("replace", &["Collection.ItemChanged"], Box::new(|n| tidy(sides[n].ask([SERVICE[0], WALLET, COLLECTION], "CreateItem", entry(&sides[n], "a"))))),
        ("second", &["Collection.ItemCreated", "PropertiesChanged"], Box::new(|n| tidy(sides[n].ask([SERVICE[0], WALLET, COLLECTION], "CreateItem", entry(&sides[n], "b"))))),
        ("label", &["Collection.ItemChanged"], Box::new(|n| set(&sides[n], "Label", "c/d".into()))),
        ("attributes", &["Collection.ItemChanged"], Box::new(|n| set(&sides[n], "Attributes", HashMap::from([("n".to_owned(), "a".to_owned()), ("x".to_owned(), "y".to_owned())]).into()))),
        ("write", &["Collection.ItemCreated", "KWallet.folderListUpdated", "KWallet.folderUpdated"], Box::new(|n| wallet(n, "writePassword", &["f", "k", "x"]))),
        ("write again", &["Collection.ItemChanged", "KWallet.entryUpdated"], Box::new(|n| wallet(n, "writePassword", &["f", "k", "y"]))),
        ("rename", &["Collection.ItemChanged", "KWallet.folderUpdated"], Box::new(|n| wallet(n, "renameEntry", &["f", "k", "l"]))),
        ("remove", &["Collection.ItemDeleted", "KWallet.folderUpdated"], Box::new(|n| wallet(n, "removeEntry", &["f", "l"]))),
        ("close", &["Service.CollectionChanged", "PropertiesChanged", "KWallet.walletClosed"], Box::new(|n| sides[n].kwallet("close", vec!["kdewallet".into(), true.into()]))),
    ];
    let (mut kinds, mut count) = ([BTreeMap::<String, BTreeSet<_>>::new(), BTreeMap::new()], 0);
    for (what, must, step) in &steps {
        let answers = [step(0), step(1)];
        ensure!(answers[0] == answers[1], "{what}: {answers:?}");
        thread::sleep(Duration::from_millis(700));
        for (n, log) in heard.iter().enumerate() {
            let all = std::mem::take(&mut *log.lock().expect("log"));
            ensure!(n == 0 || must.iter().all(|m| all.iter().any(|line| line.contains(&format!(".{m} ")))), "{what}: ours only says {all:#?}");
            for line in all {
                let mut words = line.split(' ').skip(1).map(str::to_owned);
                kinds[n].entry(words.next().context("no name")?).or_default().insert(words.next());
                count += 1;
            }
        }
    }
    // GLib doesn't listen to those of another type. Some have more than one.
    for (name, all) in &kinds[1] {
        ensure!(name.ends_with(".walletClosed") || kinds[0].get(name).is_none_or(|k| k == all), "{name}: {kinds:#?}");
    }
    println!("{count} signals, {} kinds", kinds[1].len());
    Ok(())
}

/// Programs in a Flatpak get the same key from both, as long as it is the same wallet.
#[test]
#[ignore = "needs KDE's program"]
fn same_portal() -> Result<()> {
    let key = |side: &Side, app: &str| -> Result<Vec<u8>> {
        let (mut ours, theirs) = UnixStream::pair()?;
        let what = (ObjectPath::try_from("/x")?, app, Fd::from(&theirs), HashMap::<&str, Value<'_>>::new());
        let reply = side.call([NAMES[4], "/org/freedesktop/portal/desktop", "org.freedesktop.impl.portal.Secret"], "RetrieveSecret", &what)?;
        ensure!(reply.body().deserialize::<(u32, HashMap<String, OwnedValue>)>()?.0 == 0, "no key");
        drop(theirs);
        let mut key = Vec::new();
        ours.read_to_end(&mut key)?;
        Ok(key)
    };
    for which in [0, 1] {
        let mut side = Side::new(which)?;
        let keys = [key(&side, "org.example.A")?, key(&side, "org.example.B")?];
        ensure!(keys[0] != keys[1] && keys.iter().all(|k| k.len() == 64) && key(&side, "org.example.A")? == keys[0], "{keys:?}");
        side.swap(&login())?;
        let again = [key(&side, "org.example.A")?, key(&side, "org.example.B")?];
        ensure!(again == keys, "{} gives other keys for those of {}\n{again:?}\n{keys:?}", PROGRAMS[1 - which], PROGRAMS[which]);
    }
    Ok(())
}

/// Wallets for people with a key of GPG. KDE's window makes them; here, a script does.
#[test]
#[ignore = "needs KDE's program"]
fn same_gpg() -> Result<()> {
    const MAKE: &str = r#"
import hashlib, os, struct, subprocess, sys
place = os.environ["HOME"] + "/.local/share/kwalletd"
os.makedirs(place, exist_ok=True)
def gpg(*a, **k): return subprocess.run(["gpg", "--batch", "--quiet", "--pinentry-mode", "loopback", "--passphrase", "", *a], check=True, capture_output=True, **k).stdout
gpg("--quick-generate-key", "Test <test@example.org>", "default", "default", "never")
key = [l.split(":")[4] for l in gpg("--list-keys", "--with-colons").decode().splitlines() if l.startswith("pub")][0]
def text(t): b = t.encode("utf-16-be"); return struct.pack(">I", len(b)) + b
def data(b): return struct.pack(">I", len(b)) + b
md5 = lambda t: hashlib.md5(t.encode()).digest()
n = lambda i: struct.pack(">I", i)
names = n(1) + md5("f") + n(1) + md5("k")
values = text("f") + n(1) + text("k") + n(1) + data(text("geheim ö"))
open(place + "/kdewallet.kwl", "wb").write(b"KWALLET\n\r\0\r\n\0\1\2\0" + gpg("--trust-model", "always", "--encrypt", "--recipient", key, input=text(key) + data(names) + data(values)))
"#;
    let mut sides = [Side::with(0, "")?, Side::with(1, "")?];
    let gone = |side: &mut Side| {
        let _ = side.world.command("gpgconf --kill gpg-agent").status();
    };
    for side in &mut sides {
        side.end();
        fs::write("/tmp/make-gpg.py", MAKE)?;
        let made = side.world.command("python3 -I /tmp/make-gpg.py").output()?;
        ensure!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        side.start("")?;
        side.open()?;
    }
    let mut said = String::new();
    for round in 0..3 {
        for side in &mut sides {
            ensure!(side.is_quiet(), "it asks");
            let all: Vec<String> = side.wallet("entryList", &["f".into()]).as_array().into_iter().flatten().filter_map(|k| Some(format!("{}={}", k.as_str()?, side.get(k.as_str()?)))).collect();
            writeln!(said, "{round} {}", all.join(" "))?;
            side.put(&format!("k{round}"), &format!("ä{round}"))?;
            side.swap("")?;
            side.open()?;
        }
        sides.swap(0, 1);
    }
    sides.iter_mut().for_each(gone);
    let lines: Vec<_> = said.lines().collect();
    println!("{said}");
    ensure!(lines.chunks(2).all(|l| l[0] == l[1]) && lines[4].contains("k=\"geheim ö\"") && lines[4].contains("k1=\"ä1\""), "{said}");
    Ok(())
}

/// Memory of both in kB, and their time in ms. Nobody may read more about ours, so this is all there is.
#[test]
#[ignore = "needs KDE's program"]
fn own_cost() -> Result<()> {
    for which in [0, 1] {
        let side = Side::new(which)?;
        let mut side = side;
        side.open()?;
        let start = Instant::now();
        for i in 0..200 {
            side.put(&format!("k{i}"), "secret")?;
            side.get(&format!("k{i}"));
        }
        let took = start.elapsed();
        thread::sleep(Duration::from_secs(6));
        let ids = String::from_utf8(Command::new("sh").arg("-c").arg("for p in /proc/[0-9]*; do tr '\\0' ' ' < $p/environ 2>/dev/null | grep -q x; read -r n < $p/comm; case $n in ksecretd|kwalletd6|wallet) echo $p;; esac; done").output()?.stdout)?;
        for place in ids.lines() {
            let status = fs::read_to_string(format!("{place}/status")).unwrap_or_default();
            let number = |key: &str| status.lines().find(|l| l.starts_with(key)).and_then(|l| l.split_whitespace().nth(1)).unwrap_or("?").to_owned();
            let stat = fs::read_to_string(format!("{place}/stat")).unwrap_or_default();
            let ticks: u64 = stat.rsplit(") ").next().unwrap_or_default().split(' ').skip(11).take(2).filter_map(|t| t.parse::<u64>().ok()).sum();
            println!("{}: {} kB of its own, {} kB in all, {} ms", number("Name:"), number("RssAnon:"), number("VmRSS:"), ticks * 10);
        }
        println!("{}: 200 written and read in {took:?}", PROGRAMS[which]);
    }
    Ok(())
}
