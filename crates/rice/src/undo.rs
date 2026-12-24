//! Going back to the look before the last switch. Only what the switch changed is taken back; settings that were
//! changed since then, in the same files, stay.
use crate::apply::Places;
use crate::theme::SHELL;
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Every file a switch can change. KDE's tool keeps the defaults of the global theme in kdedefaults.
const FILES: &[&str] = &["kdeglobals", "kwinrc", "plasmarc", "kcminputrc", "ksplashrc", "konsolerc", "kscreenlockerrc", "plasmashellrc",
    "kdedefaults/kdeglobals", "kdedefaults/kwinrc", "kdedefaults/plasmarc", "kdedefaults/kcminputrc", "kdedefaults/ksplashrc", "kdedefaults/kscreenlockerrc"];
/// One line, no settings.
const MARKER: &str = "kdedefaults/package";

fn layout() -> String { format!("plasma-{SHELL}-appletsrc") }

fn read(file: &Path) -> Result<Option<String>> {
    match fs::read_to_string(file) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("could not read {}", file.display())),
    }
}

/// Written beside it first, so there is never half a file.
fn write(file: &Path, text: Option<&str>) -> Result<()> {
    let Some(text) = text else {
        return match fs::remove_file(file) { Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()), _ => Ok(()) };
    };
    // Settings kept elsewhere and linked here stay linked.
    let file = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    let new = PathBuf::from(format!("{}.saphirre-new", file.display()));
    fs::create_dir_all(file.parent().context("no folder")?)?;
    fs::write(&new, text)?;
    if let Ok(m) = fs::metadata(&file) { fs::set_permissions(&new, m.permissions())?; }
    fs::rename(&new, &file).with_context(|| format!("could not write {}", file.display()))
}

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
    for (group, keys) in ini.iter().filter(|(_, k)| !k.is_empty()) {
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
    pub fn start(&self, p: &Places) -> Result<()> {
        match fs::remove_dir_all(&self.new) { Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()), _ => {} }
        fs::create_dir_all(self.new.join("before"))?;
        copy(&p.config, &self.new.join("before")).context("could not save the look in use, so nothing was changed")
    }

    /// After a switch, also one that failed halfway.
    pub fn finish(&self, p: &Places) -> Result<()> {
        fs::create_dir_all(self.new.join("after"))?;
        copy(&p.config, &self.new.join("after"))?;
        self.promote()
    }

    fn promote(&self) -> Result<()> {
        match fs::remove_dir_all(&self.dir) { Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()), _ => {} }
        fs::rename(&self.new, &self.dir).map_err(Into::into)
    }

    pub fn possible(&self) -> bool { self.dir.join("before").is_dir() && self.dir.join("after").is_dir() }

    /// Names of the generated files that going back, or going back again, needs.
    pub fn names(&self) -> Vec<String> {
        ["before", "after"].iter().filter_map(|d| read(&self.dir.join(d).join("kdeglobals")).ok()?)
            .filter_map(|t| parse(&t).get("[KDE]")?.get("LookAndFeelPackage")?.strip_prefix("=org.saphirre.").map(String::from)).collect()
    }

    /// Take the switch back. Plasma must not be running. Doing it twice returns to the newer look.
    pub fn back(&self, p: &Places) -> Result<()> {
        ensure!(self.possible(), "there is no earlier look to go back to");
        self.start(p)?;
        for f in FILES.iter().map(|f| f.to_string()).chain([MARKER.into(), layout()]) {
            let [before, after] = ["before", "after"].map(|d| read(&self.dir.join(d).join(&f)));
            let (before, after, now) = (before?, after?, read(&p.config.join(&f))?);
            if before == after { continue; }
            let old = if f == MARKER || now == after { before } else {
                let how = if f == layout() { revert_layout } else { revert };
                Some(how(before.as_deref().unwrap_or(""), after.as_deref().unwrap_or(""), now.as_deref().unwrap_or("")))
            };
            write(&p.config.join(&f), old.as_deref())?;
        }
        self.finish(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
