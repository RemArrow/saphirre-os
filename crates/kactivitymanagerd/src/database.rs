// SPDX-FileCopyrightText: 2011-2016 Ivan Cukic <ivan.cukic@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which files were used when, by which program and in which activity. Other programs read the same file, so tables and
//! contents have to stay as KDE's are.
use anyhow::{Context, Result, ensure};
use jiff::Zoned;
use rusqlite::{Connection, ErrorCode, OptionalExtension, Params, named_params, params};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

const VERSION: &str = "2015.02.09";
const FILES: [&str; 3] = ["database", "database-wal", "database-shm"];
/// Errors that say nothing about what is in the file.
const PASSING: [ErrorCode; 9] = [
    ErrorCode::DatabaseBusy, ErrorCode::DatabaseLocked, ErrorCode::FileLockingProtocolFailed, ErrorCode::PermissionDenied, ErrorCode::ReadOnly, ErrorCode::DiskFull,
    ErrorCode::SystemIoFailure, ErrorCode::CannotOpen, ErrorCode::OutOfMemory,
];
const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS SchemaInfo (key text PRIMARY KEY, value text);
    INSERT OR IGNORE INTO schemaInfo VALUES ('version', '2015.02.09');
    UPDATE schemaInfo SET value = '2015.02.09' WHERE key = 'version';
    CREATE TABLE IF NOT EXISTS ResourceEvent (usedActivity TEXT, initiatingAgent TEXT, targettedResource TEXT, start INTEGER, end INTEGER );
    CREATE TABLE IF NOT EXISTS ResourceScoreCache (usedActivity TEXT, initiatingAgent TEXT, targettedResource TEXT, scoreType INTEGER, cachedScore FLOAT, firstUpdate INTEGER, lastUpdate INTEGER, PRIMARY KEY(usedActivity, initiatingAgent, targettedResource));
    CREATE TABLE IF NOT EXISTS ResourceLink (usedActivity TEXT, initiatingAgent TEXT, targettedResource TEXT, PRIMARY KEY(usedActivity, initiatingAgent, targettedResource));
    CREATE TABLE IF NOT EXISTS ResourceInfo (targettedResource TEXT, title TEXT, mimetype TEXT, autoTitle INTEGER, autoMimetype INTEGER, PRIMARY KEY(targettedResource));";

/// The file as it was at the last start, and as it was after the last session without an error.
struct Folders {
    now: PathBuf,
    last: PathBuf,
    good: PathBuf,
}

fn complete(folder: &Path) -> bool { FILES.iter().all(|f| folder.join(f).exists()) }

fn clear(folder: &Path) { FILES.iter().for_each(|f| _ = fs::remove_file(folder.join(f))); }

fn copy(from: &Path, to: &Path) -> Result<()> {
    clear(to);
    FILES.iter().try_for_each(|f| fs::copy(from.join(f), to.join(f)).map(drop)).inspect_err(|_| clear(to))?;
    Ok(())
}

pub struct Database {
    sql: Connection,
    folders: Folders,
}

/// A score with the times of the last and the first use.
#[derive(Clone, Debug, PartialEq)]
pub struct Score {
    pub value: f64,
    pub last: u32,
    pub first: u32,
}

/// Old uses count less: a third after a month.
fn fading(from: u32, to: &Zoned) -> f64 {
    let from = jiff::Timestamp::from_second(from.into()).unwrap_or_default().to_zoned(to.time_zone().clone());
    let days = from.date().until(to.date()).map_or(0, |s| s.get_days());
    (-f64::from(days) / 32.).exp()
}

impl Database {
    /// `data` is the folder for data of programs.
    pub fn open(data: PathBuf) -> Result<Self> {
        let now = data.join("kactivitymanagerd/resources");
        let folders = Folders { last: now.join("test-backup"), good: now.join("working-backup"), now };
        for folder in [&folders.last, &folders.good] {
            fs::create_dir_all(folder)?;
        }
        // No error since the last start, or it would be gone.
        if complete(&folders.last) {
            copy(&folders.last, &folders.good)?;
            clear(&folders.last);
        }
        if complete(&folders.now) {
            copy(&folders.now, &folders.last)?;
        }
        let sql = match Self::connect(&folders) {
            Ok(sql) => sql,
            // Another program has it, the disk is full, … An old copy is no help then.
            Err(e) if e.downcast_ref::<rusqlite::Error>().and_then(rusqlite::Error::sqlite_error_code).is_some_and(|c| PASSING.contains(&c)) => return Err(e),
            Err(e) => {
                clear(&folders.last);
                ensure!(complete(&folders.good), "it is damaged, and there is no backup: {e:#}");
                eprintln!("Going back to the last good list of recently used files: {e:#}");
                copy(&folders.good, &folders.now)?;
                Self::connect(&folders)?
            }
        };
        Ok(Self { sql, folders })
    }

    fn connect(folders: &Folders) -> Result<Connection> {
        let sql = Connection::open(folders.now.join(FILES[0]))?;
        sql.pragma_update(None, "synchronous", 1)?;
        let mode: String = sql.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;
        ensure!(mode == "wal", "this file system can't do write-ahead logs");
        // It is small. Write it back after 400 kB instead of 4 MB.
        sql.pragma_update_and_check(None, "wal_autocheckpoint", 100, |_| Ok(()))?;
        let version: Option<String> = sql.query_row("SELECT value FROM SchemaInfo WHERE key = 'version'", [], |r| r.get(0)).ok();
        if version.as_deref() == Some(VERSION) {
            return Ok(sql);
        }
        let version = version.unwrap_or_default();
        if *version < *"2014.04.14" {
            for (old, new) in [("nuao_DesktopEvent", "ResourceEvent"), ("kext_ResourceScoreCache", "ResourceScoreCache")] {
                let _ = sql.execute(&format!("ALTER TABLE {old} RENAME TO {new}"), []);
            }
        }
        sql.execute_batch(SCHEMA)?;
        for table in ["ResourceLink", "ResourceEvent", "ResourceScoreCache"] {
            for column in ["usedActivity", "initiatingAgent"] {
                sql.execute(&format!("UPDATE {table} SET {column}=':global' WHERE {column} IS NULL OR {column} = ''"), [])?;
            }
        }
        Ok(sql)
    }

    /// Do several things at once. What fails is noted down, and the copy of this start doesn't count as good any more.
    pub fn change<T: Default>(&self, work: impl FnOnce(&Self) -> Result<T>) -> T {
        let done = self.sql.execute_batch("BEGIN").map_err(Into::into).and_then(|()| {
            let done = work(self).and_then(|done| Ok(self.sql.execute_batch("COMMIT").map(|()| done)?));
            if done.is_err() {
                let _ = self.sql.execute_batch("ROLLBACK");
            }
            done
        });
        done.unwrap_or_else(|e| {
            eprintln!("The list of recently used files: {e:#}");
            let line = format!("{} error: {e:#}\n", Zoned::now().strftime("%Y-%m-%dT%H:%M:%S"));
            let _ = File::options().create(true).append(true).open(self.folders.now.join("errors.log")).and_then(|mut f| f.write_all(line.as_bytes()));
            clear(&self.folders.last);
            T::default()
        })
    }

    fn run(&self, sql: &str, values: impl Params) -> Result<usize> { Ok(self.sql.prepare_cached(sql)?.execute(values)?) }

    pub fn open_event(&self, activity: &str, agent: &str, resource: &str, start: i64, end: Option<i64>) -> Result<()> {
        self.run("INSERT INTO ResourceEvent (usedActivity, initiatingAgent, targettedResource, start, end) VALUES (?1, ?2, ?3, ?4, ?5)", params![activity, agent, resource, start, end])?;
        Ok(())
    }

    pub fn close_event(&self, activity: &str, agent: &str, resource: &str, end: i64) -> Result<()> {
        self.run("UPDATE ResourceEvent SET end = ?4 WHERE usedActivity = ?1 AND initiatingAgent = ?2 AND targettedResource = ?3 AND end IS NULL", params![activity, agent, resource, end])?;
        Ok(())
    }

    /// Make a place for title and type. False if there is one.
    pub fn add_information(&self, resource: &str) -> Result<bool> {
        let there = self.sql.prepare_cached("SELECT 1 FROM ResourceInfo WHERE targettedResource = ?1")?.exists([resource])?;
        if !there {
            self.run("INSERT INTO ResourceInfo (targettedResource, title, autoTitle, mimetype, autoMimetype) VALUES (?1, '', 1, '', 1)", [resource])?;
        }
        Ok(!there)
    }

    pub fn set_title(&self, resource: &str, title: &str, automatic: bool) -> Result<()> {
        self.add_information(resource)?;
        self.run("UPDATE ResourceInfo SET title = ?2, autoTitle = ?3 WHERE targettedResource = ?1", params![resource, title, automatic])?;
        Ok(())
    }

    pub fn set_type(&self, resource: &str, kind: &str, automatic: bool) -> Result<()> {
        self.add_information(resource)?;
        self.run("UPDATE ResourceInfo SET mimetype = ?2, autoMimetype = ?3 WHERE targettedResource = ?1", params![resource, kind, automatic])?;
        Ok(())
    }

    /// Count what happened since the last time.
    pub fn score(&self, activity: &str, agent: &str, resource: &str, now: &Zoned) -> Result<Score> {
        let seconds = now.timestamp().as_second() as u32;
        let key = (activity, agent, resource);
        let new = self.run("INSERT OR IGNORE INTO ResourceScoreCache VALUES (?1, ?2, ?3, 0, 0, ?4, ?4)", params![key.0, key.1, key.2, seconds])? > 0;
        let old = self.sql.prepare_cached("SELECT cachedScore, lastUpdate, firstUpdate FROM ResourceScoreCache WHERE usedActivity = ?1 AND initiatingAgent = ?2 AND targettedResource = ?3")?
            .query_row(key, |r| Ok(Score { value: r.get(0)?, last: r.get(1)?, first: r.get(2)? })).optional()?.context("the score is gone")?;
        let mut score = Score { value: if new { 0. } else { old.value * fading(old.last, now) }, last: seconds, first: if new { seconds } else { old.first } };
        let mut events = self.sql.prepare_cached("SELECT start, end FROM ResourceEvent WHERE usedActivity = ?1 AND initiatingAgent = ?2 AND targettedResource = ?3 AND start > ?4 ORDER BY start ASC")?;
        let mut events = events.query(params![key.0, key.1, key.2, old.last])?;
        while let Some(event) = events.next()? {
            let (start, end): (u32, u32) = (event.get(0)?, event.get::<_, Option<u32>>(1)?.unwrap_or_default());
            score.last = start;
            // Each minute counts one, and so does a single moment. Those that are still open end in 1970, which counts almost nothing.
            let length = end.wrapping_sub(start);
            score.value += if length == 0 { fading(end, now) } else { fading(end, now) * f64::from(length) / 60. };
        }
        self.run("UPDATE ResourceScoreCache SET cachedScore = ?4, lastUpdate = ?5 WHERE usedActivity = ?1 AND initiatingAgent = ?2 AND targettedResource = ?3", params![key.0, key.1, key.2, score.value, score.last])?;
        Ok(score)
    }

    /// Forget what happened after a time, or all of it.
    pub fn forget_recent(&self, activity: Option<&str>, since: Option<i64>) -> Result<()> { self.forget(activity, since, ["end > :time", "end > :time", "firstUpdate > :time"]) }

    pub fn forget_old(&self, activity: Option<&str>, time: i64) -> Result<()> { self.forget(activity, Some(time), ["start < :time", "start < :time", "lastUpdate < :time"]) }

    fn forget(&self, activity: Option<&str>, time: Option<i64>, when: [&str; 3]) -> Result<()> {
        let [info, event, score] = when.map(|w| format!("usedActivity = COALESCE(:activity, usedActivity) AND (:time IS NULL OR {w})"));
        for sql in [
            format!("DELETE FROM ResourceInfo WHERE targettedResource IN (SELECT targettedResource FROM ResourceEvent WHERE {info})"),
            format!("DELETE FROM ResourceEvent WHERE {event}"),
            format!("DELETE FROM ResourceScoreCache WHERE {score}"),
        ] {
            self.run(&sql, named_params! {":activity": activity, ":time": time})?;
        }
        Ok(())
    }

    /// Forget one resource, or all that fit a pattern of SQL's.
    pub fn forget_resource(&self, activity: Option<&str>, agent: Option<&str>, pattern: &str) -> Result<()> {
        self.run("DELETE FROM ResourceInfo WHERE targettedResource LIKE ?1 ESCAPE '\\'", [pattern])?;
        for table in ["ResourceEvent", "ResourceScoreCache"] {
            let sql = format!("DELETE FROM {table} WHERE usedActivity = COALESCE(?1, usedActivity) AND initiatingAgent = COALESCE(?2, initiatingAgent) AND targettedResource LIKE ?3 ESCAPE '\\'");
            self.run(&sql, params![activity, agent, pattern])?;
        }
        Ok(())
    }

    pub fn link(&self, activity: &str, agent: &str, resource: &str) -> Result<()> {
        self.run("INSERT OR REPLACE INTO ResourceLink (usedActivity, initiatingAgent, targettedResource) VALUES (?1, ?2, ?3)", [activity, agent, resource])?;
        Ok(())
    }

    /// From one activity, or from all.
    pub fn unlink(&self, activity: Option<&str>, agent: &str, resource: &str) -> Result<()> {
        self.run("DELETE FROM ResourceLink WHERE usedActivity = COALESCE(?1, usedActivity) AND initiatingAgent = ?2 AND targettedResource = ?3", params![activity, agent, resource])?;
        Ok(())
    }

    pub fn is_linked(&self, activity: &str, agent: &str, resource: &str) -> Result<bool> {
        Ok(self.sql.prepare_cached("SELECT 1 FROM ResourceLink WHERE usedActivity = ?1 AND initiatingAgent = ?2 AND targettedResource = ?3")?.exists([activity, agent, resource])?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Data(PathBuf);

    impl Data {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            Self(folder)
        }

        fn open(&self) -> Result<Database> { Database::open(self.0.clone()) }

        fn file(&self) -> PathBuf { self.0.join("kactivitymanagerd/resources/database") }
    }

    impl Drop for Data {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    fn links(d: &Database) -> i64 { d.sql.query_row("SELECT COUNT(*) FROM ResourceLink", [], |r| r.get(0)).unwrap() }

    #[test]
    fn all_or_nothing() {
        let data = Data::new("transactions");
        let d = data.open().unwrap();
        d.change(|d| d.link("a", "kate", "/1"));
        d.change(|d| {
            d.unlink(None, "kate", "/1")?;
            d.link("a", "kate", "/2")?;
            ensure!(false, "for this test");
            Ok(())
        });
        assert!(links(&d) == 1 && d.is_linked("a", "kate", "/1").unwrap());
        // It still works.
        d.change(|d| d.link("a", "kate", "/3"));
        assert_eq!(links(&d), 2);
    }

    #[test]
    fn old_copies_only_for_what_is_damaged() {
        let data = Data::new("copies");
        // The second and third start keep copies.
        for n in 0..3 {
            let d = data.open().unwrap();
            d.change(|d| d.link("a", "kate", &n.to_string()));
            // As after a crash: closing it would put everything into one file.
            let (now, aside) = (d.folders.now.clone(), data.0.clone());
            copy(&now, &aside).unwrap();
            drop(d);
            copy(&aside, &now).unwrap();
        }
        // Somebody else is at work, for longer than we wait.
        let other = Connection::open(data.file()).unwrap();
        other.execute_batch("PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE; INSERT INTO ResourceLink VALUES ('a', 'kate', 'new')").unwrap();
        assert!(data.open().is_err());
        other.execute_batch("COMMIT").unwrap();
        drop(other);
        let d = data.open().unwrap();
        assert_eq!(links(&d), 4);
        drop(d);
        fs::write(data.file(), "this is no database, and it is long enough to notice").unwrap();
        for more in ["-wal", "-shm"] {
            fs::write(data.file().with_file_name(format!("database{more}")), "").unwrap();
        }
        // What there was before somebody else came.
        assert_eq!(links(&data.open().unwrap()), 3);
    }
}
