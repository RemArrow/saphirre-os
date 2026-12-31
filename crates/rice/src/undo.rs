//! Going back to the look before the last switch. Only what the switch changed is taken back; settings that were
//! changed since then, in the same files, stay.
use crate::apply::Places;
use crate::theme::SHELL;
use anyhow::{Context, Result, ensure};
use saphirre_kde::config::{lock, replace};
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Every file a switch can change. KDE's tool keeps the defaults of the global theme in kdedefaults.
const FILES: &[&str] = &["kdeglobals", "kwinrc", "plasmarc", "kcminputrc", "ksplashrc", "konsolerc", "kscreenlockerrc", "plasmashellrc",
    "kdedefaults/kdeglobals", "kdedefaults/kwinrc", "kdedefaults/plasmarc", "kdedefaults/kcminputrc", "kdedefaults/ksplashrc", "kdedefaults/kscreenlockerrc"];
/// One line, no settings.
const MARKER: &str = "kdedefaults/package";

fn layout() -> String { format!("plasma-{SHELL}-appletsrc") }

pub(crate) fn read(file: &Path) -> Result<Option<String>> {
    match fs::read_to_string(file) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("could not read {}", file.display())),
    }
}

/// There is never half a file, and settings kept elsewhere and linked here stay linked.
fn write(file: &Path, text: Option<&str>) -> Result<()> {
    let Some(text) = text else {
        return match fs::remove_file(file) { Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()), _ => Ok(()) };
    };
    fs::create_dir_all(file.parent().context("no folder")?)?;
    replace(file, text.as_bytes()).with_context(|| format!("could not write {}", file.display()))
}

/// Fine if it isn't there.
fn remove(dir: &Path) -> Result<()> { match fs::remove_dir_all(dir) { Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()), _ => Ok(()) } }

/// KDE's settings file: groups of keys. A key keeps its flags, like `name[$e]`.
type Ini = BTreeMap<String, BTreeMap<String, String>>;

fn parse(text: &str) -> Ini {
    let (mut ini, mut group) = (Ini::new(), String::new());
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if line.starts_with('[') { group = line.to_string(); ini.entry(group.clone()).or_default(); continue; }
        let (key, value) = line.split_once('=').map_or((line, None), |(k, v)| (k.trim_end(), Some(v)));
        ini.entry(group.clone()).or_default().insert(key.into(), value.map_or(String::new(), |v| format!("={v}")));
    }
    ini
}

fn print(ini: &Ini) -> String {
    let mut out = String::new();
    // A locked group says something also without a key.
    for (group, keys) in ini.iter().filter(|(g, k)| !k.is_empty() || g.ends_with("[$i]")) {
        if !out.is_empty() { out.push('\n'); }
        if !group.is_empty() { out += &format!("{group}\n"); }
        for (k, v) in keys { out += &format!("{k}{v}\n"); }
    }
    out
}

/// `now`, with each key that went from `before` to `after` put back, unless it changed again.
fn revert(before: &str, after: &str, now: &str) -> String {
    let (before, after, mut now) = (parse(before), parse(after), parse(now));
    let groups: Vec<&String> = before.keys().chain(after.keys()).collect();
    for g in groups {
        let get = |i: &Ini, k: &String| i.get(g).and_then(|g| g.get(k)).cloned();
        let keys: Vec<String> = [&before, &after].iter().filter_map(|i| i.get(g)).flat_map(|k| k.keys().cloned()).collect();
        for k in keys {
            let (was, became) = (get(&before, &k), get(&after, &k));
            if was == became || get(&now, &k) != became { continue; }
            let group = now.entry(g.clone()).or_default();
            match was { Some(v) => { group.insert(k, v); } None => { group.remove(&k); } }
        }
    }
    print(&now)
}

/// The number of the panel or desktop a group is about.
fn part(group: &str) -> Option<&str> { group.strip_prefix("[Containments][")?.split(']').next() }

/// Panels a switch took away come back whole, and those it made go, with anything put on them since.
fn revert_layout(before: &str, after: &str, now: &str) -> String {
    let (b, a, mut n) = (parse(before), parse(after), parse(now));
    let has = |i: &Ini, id: &str| i.keys().any(|g| part(g) == Some(id));
    let ids: Vec<&str> = b.keys().chain(a.keys()).filter_map(|g| part(g)).collect();
    let swapped: Vec<&str> = ids.into_iter().filter(|id| has(&b, id) != has(&a, id)).collect();
    n.retain(|g, _| !part(g).is_some_and(|id| swapped.contains(&id)));
    n.extend(b.iter().filter(|(g, _)| part(g).is_some_and(|id| swapped.contains(&id))).map(|(g, k)| (g.clone(), k.clone())));
    let rest = |i: Ini| print(&i.into_iter().filter(|(g, _)| !part(g).is_some_and(|id| swapped.contains(&id))).collect());
    let (b, a) = (rest(b.clone()), rest(a.clone()));
    revert(&b, &a, &print(&n))
}

fn copy(from: &Path, to: &Path) -> Result<()> {
    for f in FILES.iter().map(|f| f.to_string()).chain([MARKER.into(), layout()]) {
        // What isn't in a finished copy wasn't there.
        if let Some(text) = read(&from.join(&f))? { write(&to.join(&f), Some(&text))?; }
    }
    Ok(())
}

/// Copies from before and after the last switch.
pub struct Undo { dir: PathBuf, new: PathBuf }

impl Undo {
    pub fn of(p: &Places) -> Undo { Undo { dir: p.state.join("undo"), new: p.state.join("undo.new") } }

    /// Before a switch. The copies of the switch before stay in use until `finish`.
    pub fn start(&self, p: &Places) -> Result<()> { Self::begin(p, &self.new) }

    /// `before` only has its name once everything is in it.
    fn begin(p: &Places, new: &Path) -> Result<()> {
        let part = new.join("part");
        let save = || -> Result<()> { remove(new)?; fs::create_dir_all(&part)?; copy(&p.config, &part)?; Ok(fs::rename(&part, new.join("before"))?) };
        save().context("could not save the look in use, so nothing was changed")
    }

    /// After a switch, also one that failed halfway.
    pub fn finish(&self, p: &Places) -> Result<()> { self.end(p, &self.new) }

    fn end(&self, p: &Places, new: &Path) -> Result<()> {
        let after = new.join("after");
        remove(&after)?;
        fs::create_dir_all(&after)?;
        copy(&p.config, &after)?;
        remove(&self.dir)?;
        fs::rename(new, &self.dir).map_err(Into::into)
    }

    /// Whether nobody could finish the last switch, for example on a full disk.
    fn is_unfinished(&self) -> bool { self.new.join("before").is_dir() }

    pub fn possible(&self) -> bool { self.is_unfinished() || self.dir.join("before").is_dir() && self.dir.join("after").is_dir() }

    /// Where Plasma writes down its panels and desktops.
    pub fn layout(&self, p: &Places) -> PathBuf { p.config.join(layout()) }

    /// That file, and the copies of it that going back would bring back.
    pub fn layouts(&self, p: &Places) -> Vec<PathBuf> {
        let copies = [&self.dir, &self.new].into_iter().flat_map(|d| [d.join("before"), d.join("after")]);
        [self.layout(p)].into_iter().chain(copies.map(|d| d.join(layout()))).collect()
    }

    /// Names of the generated files that going back, or going back again, needs.
    pub fn names(&self) -> Vec<String> {
        [&self.dir, &self.new].iter().flat_map(|d| [d.join("before"), d.join("after")]).filter_map(|d| read(&d.join("kdeglobals")).ok()?)
            .filter_map(|t| parse(&t).get("[KDE]")?.get("LookAndFeelPackage")?.strip_prefix("=org.saphirre.").map(String::from)).collect()
    }

    /// Take the switch back. Plasma must not be running. Doing it twice returns to the newer look.
    pub fn back(&self, p: &Places) -> Result<()> {
        ensure!(self.possible(), "there is no earlier look to go back to");
        // The copies from before that are about another switch.
        if self.is_unfinished() { self.finish(p)?; }
        // A second try after a failure needs the copies in use, so these get another name until then.
        let new = self.dir.with_extension("back");
        Self::begin(p, &new)?;
        // With another theme since then, its settings aren't ours to change.
        let is_other = read(&p.config.join(MARKER))? != read(&self.dir.join("after").join(MARKER))?;
        for f in FILES.iter().map(|f| f.to_string()).chain([MARKER.into(), layout()]) {
            let [before, after] = ["before", "after"].map(|d| read(&self.dir.join(d).join(&f)));
            let (before, after, file) = (before?, after?, p.config.join(&f));
            if before == after || is_other && f.starts_with("kdedefaults/") { continue; }
            fs::create_dir_all(file.parent().context("no folder")?)?;
            // Nobody else may change it between reading and writing.
            let _alone = lock(&file, Duration::from_secs(20))?;
            let now = read(&file)?;
            let old = if now == after { before } else {
                let how = if f == layout() { revert_layout } else { revert };
                Some(how(before.as_deref().unwrap_or(""), after.as_deref().unwrap_or(""), now.as_deref().unwrap_or("")))
            };
            write(&file, old.as_deref())?;
        }
        self.end(p, &new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Folders that go away again
    struct Temp(Places);
    impl Temp {
        fn new(name: &str) -> Temp {
            let dir = std::env::temp_dir().join(format!("saphirre-undo-test-{}-{name}", std::process::id()));
            Temp(Places { data: dir.join("data"), config: dir.join("config"), state: dir.join("state") })
        }
        fn set(&self, file: &str, text: &str) { write(&self.0.config.join(file), Some(text)).unwrap(); }
        fn get(&self, file: &str) -> String { read(&self.0.config.join(file)).unwrap().unwrap_or_default() }
    }
    impl Drop for Temp { fn drop(&mut self) { let _ = fs::remove_dir_all(self.0.config.parent().unwrap()); } }

    #[test]
    fn another_theme_since_then() {
        let t = Temp::new("theme");
        let undo = Undo::of(&t.0);
        let look = |name: &str| { t.set(MARKER, name); t.set("kdedefaults/kwinrc", &format!("[X]\na={name}\nb=1\n")); t.set("plasmarc", &format!("[Theme]\nname={name}\n")); };
        look("old");
        undo.start(&t.0).unwrap();
        look("rice");
        undo.finish(&t.0).unwrap();
        t.set(MARKER, "mine");
        undo.back(&t.0).unwrap();
        assert_eq!([MARKER, "kdedefaults/kwinrc", "plasmarc"].map(|f| t.get(f)), ["mine", "[X]\na=rice\nb=1\n", "[Theme]\nname=old\n"]);
        // Without one, all of it goes back, and forth again.
        look("old");
        undo.start(&t.0).unwrap();
        look("rice");
        undo.finish(&t.0).unwrap();
        for name in ["old", "rice"] {
            undo.back(&t.0).unwrap();
            assert_eq!([MARKER, "kdedefaults/kwinrc", "plasmarc"].map(|f| t.get(f)), [name.to_string(), format!("[X]\na={name}\nb=1\n"), format!("[Theme]\nname={name}\n")]);
        }
    }

    #[test]
    fn a_switch_that_nobody_finished() {
        let t = Temp::new("unfinished");
        let undo = Undo::of(&t.0);
        for (n, is_finished) in [("1", true), ("2", false)] {
            undo.start(&t.0).unwrap();
            t.set("plasmarc", &format!("[Theme]\nname={n}\n"));
            if is_finished { undo.finish(&t.0).unwrap(); }
        }
        assert!(undo.possible());
        undo.back(&t.0).unwrap();
        assert_eq!(t.get("plasmarc"), "[Theme]\nname=1\n");
        undo.back(&t.0).unwrap();
        assert_eq!(t.get("plasmarc"), "[Theme]\nname=2\n");
        // Half a copy of the look before doesn't count.
        fs::create_dir_all(t.0.state.join("undo.new/part")).unwrap();
        undo.back(&t.0).unwrap();
        assert_eq!(t.get("plasmarc"), "[Theme]\nname=1\n");
    }

    #[test]
    fn locks_stay() {
        assert_eq!(revert("[A]\nx=1\n", "[A]\nx=2\n", "[A]\nx=2\n[Theme][$i]\n"), "[A]\nx=1\n\n[Theme][$i]\n");
    }

    #[test]
    fn only_the_switch_is_taken_back() {
        let before = "[KDE]\nstyle=Breeze\nsingleClick=false\n\n[Gone]\nx=1\n";
        let after = "[KDE]\nstyle=Union\nsingleClick=false\nnew=1\n";
        // Since then the user changed one setting, made one, and changed one that the switch had set.
        let now = "# note\n[KDE]\nstyle=Union\nsingleClick=true\nnew=2\n\n[Mine][Deep]\nkey[$e]=$HOME/a=b\nbare[$d]\n";
        assert_eq!(revert(before, after, now), "[Gone]\nx=1\n\n[KDE]\nnew=2\nsingleClick=true\nstyle=Breeze\n\n[Mine][Deep]\nbare[$d]\nkey[$e]=$HOME/a=b\n");
        assert_eq!(parse(&revert(before, after, after)), parse(before));
    }

    #[test]
    fn panels_come_back_whole() {
        let desk = |image: &str| format!("[Containments][1]\nplugin=folder\n\n[Containments][1][Wallpaper]\nImage={image}\n\n");
        let panel = |id: u32, applet: u32| format!("[Containments][{id}]\nplugin=panel\n\n[Containments][{id}][Applets][{applet}]\nplugin=clock\n\n");
        let before = desk("a") + &panel(2, 3);
        // The clock moved to the new panel, 10.
        let after = desk("b") + &panel(10, 3);
        let now = after.clone() + "[Containments][10][Applets][11]\nplugin=trash\n\n[Containments][1][Applets][12]\nplugin=note\n\n" + &panel(20, 21);
        let want = before.clone() + "[Containments][1][Applets][12]\nplugin=note\n\n" + &panel(20, 21);
        assert_eq!(parse(&revert_layout(&before, &after, &now)), parse(&want));
        // With the panels kept, only the wallpaper goes back.
        let (before, after) = (desk("a") + &panel(2, 3), desk("b") + &panel(2, 3));
        let now = after.clone() + "[Containments][2][Applets][11]\nplugin=trash\n";
        assert_eq!(parse(&revert_layout(&before, &after, &now)), parse(&(before + "[Containments][2][Applets][11]\nplugin=trash\n")));
    }
}
