// SPDX-FileCopyrightText: 2011-2016 Ivan Cukic <ivan.cukic@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What programs say about the files they use, what of it may be remembered, and how much each file matters.
use crate::News;
use crate::activities::Activities;
use crate::database::Database;
use jiff::{Span, Timestamp, Zoned};
use saphirre_kde::config::Config;
use saphirre_kde::mime::Types;
use std::cell::OnceCell;
use std::fs;
use std::path::Path;

const GROUP: &str = "Plugin-org.kde.ActivityManager.Resources.Scoring";
const ANY: &str = ":any";
const GLOBAL: &str = ":global";
const CURRENT: &str = ":current";

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Accessed,
    Opened,
    Modified,
    Closed,
}

pub struct Event {
    /// The current one when it happened.
    activity: String,
    agent: String,
    resource: String,
    kind: Kind,
    time: i64,
}

/// `*` stands for anything. A backslash before it takes that meaning away, and stays.
fn pattern(text: &str, any: &str, escape: impl Fn(&str) -> String) -> String {
    let (mut out, mut part, mut escaped) = (String::new(), String::new(), false);
    for c in text.chars() {
        if c == '*' && !escaped {
            out += &escape(&std::mem::take(&mut part));
            out += any;
        } else {
            part.push(c);
        }
        escaped = c == '\\' && !escaped;
    }
    out + &escape(&part)
}

fn for_sql(text: &str) -> String { pattern(text, "%", |p| p.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")) }

/// Does all of `text` fit a pattern? Unlike in SQL, case matters, and a star doesn't go across lines.
fn fits(pattern: &str, text: &str) -> bool {
    let (mut parts, mut part, mut escaped) = (Vec::new(), String::new(), false);
    for c in pattern.chars() {
        if c == '*' && !escaped { parts.push(std::mem::take(&mut part)) } else { part.push(c) }
        escaped = c == '\\' && !escaped;
    }
    let Some(mut rest) = text.strip_prefix(parts.first().unwrap_or(&part).as_str()) else { return false };
    if parts.is_empty() {
        return rest.is_empty();
    }
    for middle in &parts[1..] {
        let Some(at) = rest.find(middle.as_str()) else { return false };
        if rest[..at].contains('\n') {
            return false;
        }
        rest = &rest[at + middle.len()..];
    }
    rest.strip_suffix(part.as_str()).is_some_and(|r| !r.contains('\n'))
}

/// Everything, only from some programs, or nothing.
#[derive(Clone, Copy, Default, PartialEq)]
enum Remember {
    #[default]
    All,
    Some,
    Nothing,
}

#[derive(Default)]
struct Rules {
    remember: Remember,
    blocked_by_default: bool,
    programs: Vec<String>,
    /// Never remember these.
    without: Vec<String>,
    /// Months.
    keep: i32,
    /// Activities that leave no traces.
    pub private: Vec<String>,
}

pub struct History {
    config: Config,
    database: Option<Database>,
    rules: Rules,
    events: Vec<Event>,
    /// Activity, program and file.
    scores: Vec<(String, String, String)>,
    types: OnceCell<Types>,
    pub news: Vec<News>,
}

/// `file:///a` is `/a`, and so is `//a`.
fn plain(resource: &str) -> &str {
    let resource = if resource.starts_with("file://") { &resource["file:/".len()..] } else { resource };
    if resource.starts_with("//") { &resource[1..] } else { resource }
}

/// Without links in it, if it is there.
fn real(path: &str) -> Option<String> { fs::canonicalize(path).ok().map(|p| p.to_string_lossy().into_owned()) }

/// `file://` addresses have special characters as `%20`.
pub fn decode(text: &str) -> String {
    let (bytes, mut out, mut at) = (text.as_bytes(), Vec::new(), 0);
    while let Some(&b) = bytes.get(at) {
        let code = bytes.get(at + 1..at + 3).filter(|c| b == b'%' && c.iter().all(u8::is_ascii_hexdigit)).and_then(|c| std::str::from_utf8(c).ok());
        match code.and_then(|c| u8::from_str_radix(c, 16).ok()) {
            Some(c) => (out.push(c), at += 3).1,
            None => (out.push(b), at += 1).1,
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn is_activity(all: &Activities, name: &str) -> bool { name == GLOBAL || name == ANY || all.has(name) }

impl History {
    pub fn load(database: Option<Database>) -> Self {
        let config = Config::open("kactivitymanagerd-pluginsrc");
        let mut me = Self { config, database, rules: Rules::default(), events: Vec::new(), scores: Vec::new(), types: OnceCell::new(), news: Vec::new() };
        me.read_rules();
        me
    }

    /// The person changed something.
    pub fn read_rules(&mut self) {
        self.config.reload();
        let c = &self.config;
        let blocked_by_default = c.get(GROUP, "blocked-by-default", false);
        let defaults = ["about:*", "*/.*", "/", "/tmp/*"].map(String::from).to_vec();
        self.rules = Rules {
            remember: match c.get(GROUP, "what-to-remember", 0) {
                1 => Remember::Some,
                2 => Remember::Nothing,
                _ => Remember::All,
            },
            blocked_by_default,
            programs: c.get(GROUP, if blocked_by_default { "allowed-applications" } else { "blocked-applications" }, Vec::new()),
            without: c.get(GROUP, "url-filters", defaults),
            keep: c.get(GROUP, "keep-history-for", 4),
            private: c.get(GROUP, "off-the-record-activities", Vec::new()),
        };
        self.forget_old();
    }

    pub fn has_events(&self) -> bool { !self.events.is_empty() }

    pub fn has_scores(&self) -> bool { !self.scores.is_empty() }

    /// A program did something with a file.
    pub fn happened(&mut self, activity: &str, agent: &str, resource: &str, kind: u32) {
        let kind = match kind {
            0 => Kind::Accessed,
            1 => Kind::Opened,
            2 => Kind::Modified,
            3 => Kind::Closed,
            _ => return,
        };
        if activity.is_empty() || agent.is_empty() || resource.is_empty() || self.is_private(activity) {
            return;
        }
        let resource = plain(resource);
        if kind != Kind::Accessed {
            // What came before within a second doesn't matter.
            self.events.retain(|e| e.activity != activity || e.agent != agent || e.resource != resource);
        }
        self.events.push(Event { activity: activity.into(), agent: agent.into(), resource: resource.into(), kind, time: Timestamp::now().as_second() });
    }

    fn work<T: Default>(&self, work: impl FnOnce(&Database) -> anyhow::Result<T>) -> T { self.database.as_ref().map(|d| d.change(work)).unwrap_or_default() }

    pub fn set_type(&self, resource: &str, kind: &str) {
        if !kind.is_empty() && self.rules.remember != Remember::Nothing {
            self.work(|d| d.set_type(plain(resource), kind, false));
        }
    }

    pub fn set_title(&self, resource: &str, title: &str) {
        if title.encode_utf16().count() >= 3 && self.rules.remember != Remember::Nothing {
            self.work(|d| d.set_title(plain(resource), title, false));
        }
    }

    /// The file it means, if it may be remembered.
    fn accept(&self, event: &Event) -> Option<String> {
        let resource = if event.resource.starts_with('/') { real(&event.resource)? } else { event.resource.clone() };
        let r = &self.rules;
        let unwanted = r.without.iter().any(|p| fits(p, &resource)) || (r.remember == Remember::Some && r.blocked_by_default != r.programs.contains(&event.agent));
        (!resource.is_empty() && !unwanted).then_some(resource)
    }

    /// Write down what happened within the last second.
    pub fn write(&mut self) {
        let events = std::mem::take(&mut self.events);
        if self.database.is_none() || self.rules.remember == Remember::Nothing {
            return;
        }
        let events: Vec<(String, Event)> = events.into_iter().filter(|e| !self.is_private(&e.activity)).filter_map(|e| Some((self.accept(&e)?, e))).collect();
        self.work(|d| {
            for (resource, e) in &events {
                match e.kind {
                    Kind::Accessed | Kind::Opened => {
                        self.describe(d, resource)?;
                        d.open_event(&e.activity, &e.agent, resource, e.time, (e.kind == Kind::Accessed).then_some(e.time))?;
                    }
                    Kind::Closed => d.close_event(&e.activity, &e.agent, resource, e.time)?,
                    Kind::Modified => {}
                }
            }
            Ok(())
        });
        for (resource, e) in events.into_iter().filter(|(_, e)| matches!(e.kind, Kind::Accessed | Kind::Closed)) {
            let new = (e.activity, e.agent, resource);
            if !self.scores.contains(&new) {
                self.scores.push(new);
            }
        }
    }

    /// Name and type of a file that we see for the first time.
    fn describe(&self, database: &Database, resource: &str) -> anyhow::Result<()> {
        if resource.starts_with('/') && database.add_information(resource)? {
            let path = Path::new(resource);
            database.set_type(resource, &self.types.get_or_init(Types::load).of(path), true)?;
            database.set_title(resource, path.file_name().and_then(|n| n.to_str()).unwrap_or(resource), true)?;
        }
        Ok(())
    }

    /// The current activity goes first.
    pub fn count(&mut self, activity: &str) {
        let mut all = std::mem::take(&mut self.scores);
        all.sort_by_key(|(a, ..)| a != activity);
        let now = Zoned::now();
        for (activity, agent, resource) in all {
            if let Some(score) = self.work(|d| d.score(&activity, &agent, &resource, &now).map(Some)) {
                self.news.push(News::Score { activity, agent, resource, score });
            }
        }
    }

    pub fn forget_old(&mut self) { self.forget_earlier("", self.rules.keep); }

    pub fn forget_earlier(&mut self, activity: &str, months: i32) {
        if months == 0 {
            return;
        }
        if let Ok(time) = Zoned::now().checked_sub(Span::new().try_months(months).unwrap_or_default()) {
            self.work(|d| d.forget_old(Some(activity).filter(|a| !a.is_empty()), time.timestamp().as_second()));
        }
        self.news.push(News::ForgotEarlier(activity.into(), months));
    }

    /// Nothing that waits may bring back what is forgotten now.
    fn settle(&mut self) {
        self.write();
        self.count("");
    }

    /// `what` is "everything", or a unit: hours, days or months.
    pub fn forget_recent(&mut self, activity: &str, count: i32, what: &str) {
        self.settle();
        let now = Zoned::now();
        let span = match what.chars().next() {
            Some('h') => Span::new().try_hours(count),
            Some('d') => Span::new().try_days(count),
            Some('m') => Span::new().try_months(count),
            _ => Ok(Span::new()),
        };
        let since = span.and_then(|s| now.checked_sub(s)).unwrap_or(now).timestamp().as_second();
        self.work(|d| d.forget_recent(Some(activity).filter(|a| !a.is_empty()), (what != "everything").then_some(since)));
        self.news.push(News::ForgotRecent(activity.into(), count, what.into()));
    }

    pub fn forget_resource(&mut self, current: &str, activity: &str, agent: &str, resource: &str) {
        self.settle();
        let used = if activity == CURRENT { current } else { activity };
        self.work(|d| d.forget_resource(Some(used).filter(|a| *a != ANY), Some(agent).filter(|a| *a != ANY), &for_sql(resource)));
        self.news.push(News::ForgotResource(activity.into(), agent.into(), resource.into()));
    }

    /// Program, file and activity as they are written down. Nothing if they make no sense.
    fn check(&self, all: &Activities, agent: &str, resource: &str, activity: &str, there: bool) -> Option<[String; 3]> {
        let mut resource = resource.strip_prefix("file://").map_or_else(|| resource.to_owned(), decode);
        if there && resource.starts_with('/') {
            resource = real(&resource)?;
        }
        let agent = if agent.is_empty() { GLOBAL } else { agent };
        let activity = match activity {
            "" => GLOBAL,
            CURRENT => all.current(),
            other => other,
        };
        (!resource.is_empty() && (activity.is_empty() || is_activity(all, activity))).then(|| [agent.into(), resource, activity.into()])
    }

    /// Keep a file together with an activity.
    pub fn link(&mut self, all: &Activities, agent: &str, resource: &str, activity: &str) {
        let Some([agent, resource, mut activity]) = self.check(all, agent, resource, activity, true) else { return };
        if activity == ANY {
            activity = GLOBAL.into();
        }
        self.work(|d| d.link(&activity, &agent, &resource));
        self.tell_folders(all, &activity, None);
        self.news.push(News::Linked(agent, resource, activity));
    }

    pub fn unlink(&mut self, all: &Activities, agent: &str, resource: &str, activity: &str) {
        let Some([agent, resource, activity]) = self.check(all, agent, resource, activity, false) else { return };
        self.work(|d| d.unlink(Some(&*activity).filter(|a| *a != ANY), &agent, &resource));
        self.tell_folders(all, &activity, Some(&resource));
        self.news.push(News::Unlinked(agent, resource, activity));
    }

    /// Dolphin shows the files of an activity as a folder. It has to look again.
    fn tell_folders(&mut self, all: &Activities, activity: &str, gone: Option<&str>) {
        if activity.is_empty() {
            return;
        }
        for name in [Some(activity), (activity == all.current()).then_some("current")].into_iter().flatten() {
            self.news.push(match gone {
                None => News::FilesAdded(format!("activities:/{name}")),
                Some(file) => News::FilesRemoved(format!("activities:/{name}/{}", base64(file.as_bytes()))),
            });
        }
    }

    pub fn is_linked(&self, all: &Activities, agent: &str, resource: &str, activity: &str) -> bool {
        let Some([agent, resource, activity]) = self.check(all, agent, resource, activity, true) else { return false };
        self.work(|d| d.is_linked(&activity, &agent, &resource))
    }

    pub fn is_private(&self, activity: &str) -> bool { self.rules.private.iter().any(|a| a == activity) }

    pub fn set_private(&mut self, activity: &str, private: bool) {
        self.rules.private.retain(|a| private || a != activity);
        if private && !self.is_private(activity) {
            self.rules.private.push(activity.into());
        }
        self.config.set(GROUP, "off-the-record-activities", &self.rules.private);
        if let Err(e) = self.config.save() {
            eprintln!("Can't save the private activities: {e:#}");
        }
    }
}

/// For addresses, without the signs that fill up the end.
fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for three in bytes.chunks(3) {
        let n = three.iter().fold(0, |n, &b| n << 8 | u32::from(b)) << (8 * (3 - three.len()));
        out.extend((0..=three.len()).map(|i| char::from(SIGNS[(n >> (18 - 6 * i) & 63) as usize])));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        for (p, yes, no) in [("about:*", "about:blank", "xabout:"), ("*/.*", "/home/.ssh/id", "/home/a.txt"), ("/", "/", "/a"), ("/tmp/*", "/tmp/", "/tmp"), ("a*b*c", "axxbxbc", "acb"), ("*a", "ba", "ab")] {
            assert!(fits(p, yes) && !fits(p, no), "{p}");
        }
        assert!(!fits("*", "a\nb") && fits("*", "") && !fits("aba*ba", "aba") && !fits("a\\*", "ab"));
        assert_eq!(for_sql("/a_b/*%\\"), "/a\\_b/%\\%\\\\");
    }

    /// Its folder, and everything that it has written down: activity, program and file.
    fn history(name: &str) -> (std::path::PathBuf, History) {
        let folder = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let mut h = History::load(Some(Database::open(folder.clone()).unwrap()));
        h.rules = Rules { private: vec!["secret".into()], ..Rules::default() };
        (folder, h)
    }

    fn rows(folder: &Path, table: &str) -> Vec<String> {
        let sql = rusqlite::Connection::open(folder.join("kactivitymanagerd/resources/database")).unwrap();
        let mut all = sql.prepare(&format!("SELECT usedActivity || ' ' || initiatingAgent || ' ' || targettedResource FROM {table} ORDER BY 1")).unwrap();
        all.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    }

    #[test]
    fn everything_belongs_to_its_activity() {
        let (folder, mut h) = history("belongs");
        // All within a second
        for (activity, address) in [("one", "http://a"), ("secret", "http://b"), ("two", "http://c"), ("", "http://d")] {
            h.happened(activity, "kate", address, 0);
        }
        h.write();
        h.count("two");
        let all = ["one kate http://a", "two kate http://c"];
        assert_eq!([rows(&folder, "ResourceEvent"), rows(&folder, "ResourceScoreCache")], [all, all]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_is_forgotten_stays_away() {
        let (folder, mut h) = history("forgotten");
        for forget in [|h: &mut History| h.forget_recent("", 1, "everything"), |h: &mut History| h.forget_recent("one", 1, "hours"), |h: &mut History| h.forget_resource("one", ":current", "kate", "http://*")] {
            h.happened("one", "kate", "http://a", 0);
            h.write();
            h.happened("one", "kate", "http://b", 0);
            forget(&mut h);
            h.write();
            h.count("one");
            assert_eq!([rows(&folder, "ResourceEvent"), rows(&folder, "ResourceScoreCache")], [[""; 0], [""; 0]]);
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn addresses() {
        assert_eq!([plain("file:///a"), plain("//a"), plain("/a"), plain("http://b")], ["/a", "/a", "/a", "http://b"]);
        assert_eq!(decode("/a%20%C3%A4%2"), "/a ä%2");
        assert_eq!([base64(b""), base64(b"a"), base64(b"ab"), base64(b"abc"), base64("/ü?>".as_bytes())], ["", "YQ", "YWI", "YWJj", "L8O8Pz4"]);
    }
}
