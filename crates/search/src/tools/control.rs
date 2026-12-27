// SPDX-FileCopyrightText: 2012-2015 Vishesh Handa <me@vhanda.in>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `balooctl6`: switches the search on and off, says how it is, and changes its settings and its index.
use super::options::Program;
use super::{Words, begin, complain, config, entries, leave, monitor, on_bus, say, save, status};
use crate::bus::{INDEXER, NAME, SCHEDULER};
use crate::folders::{BASIC, FILE};
use crate::index::Known;
use crate::store::{self, Store, TABLES, Table};
use anyhow::{Context, Result};
use async_io::Timer;
use futures_lite::{StreamExt, future};
use saphirre_kde::config::Config;
use saphirre_kde::service;
use saphirre_kde::text::fill;
use std::process::ExitCode;
use std::time::Duration;
use zbus::Connection;

pub const PLACE: service::Place = [NAME, "/", "org.kde.baloo.main"];
pub const PLANS: service::Place = [NAME, SCHEDULER, "org.kde.baloo.scheduler"];
pub const READS: service::Place = [NAME, INDEXER, "org.kde.baloo.fileindexer"];
/// So long the service may take to end. It finishes what it's writing.
const LIMIT: Duration = Duration::from_secs(30);
/// More files that nobody can read aren't shown.
const MOST: usize = 128;
/// What KDE calls the tables of the index, in our order
const NAMES: [&str; 12] = ["PostingDB", "PositionDB", "DocTerms", "DocFilenameTerms", "DocXattrTerms", "IdTree", "IdFileName", "DocTime", "DocData", "ContentIndexingDB", "FailedIdsDB", "MTimeDB"];
const COMMANDS: [(&str, &str); 14] = [
    ("command", "The command to execute"), ("status", "Print the status of the indexer"), ("enable", "Enable the file indexer"), ("disable", "Disable the file indexer"), ("purge", "Remove the index database"),
    ("suspend", "Suspend the file indexer"), ("resume", "Resume the file indexer"), ("check", "Check for any unindexed files and index them"), ("index", "Index the specified files"), ("clear", "Forget the specified files"),
    ("config", "Modify the Baloo configuration"), ("monitor", "Monitor the file indexer"), ("indexSize", "Display the disk space used by index"), ("failed", "Display files which could not be indexed"),
];

fn program(words: &Words) -> Program {
    let format = words.texts.get("Format to use for status command, %1|%2|%3 are option values, %4 is a CLI command", "Output format <%1|%2|%3>.\nThe default format is \"%1\".\nOnly applies to \"%4\"");
    let format = fill(&format, &["multiline", "json", "simple", "balooctl status <file>"]);
    let program = Program::new("baloo", String::new()).choice(&["f", "format"], &words.get("format"), format).with_version().with_help();
    COMMANDS.iter().fold(program, |program, (name, help)| program.argument(name, name, words.get(help)))
}

pub async fn is_running(bus: &Connection) -> bool {
    let ask = async { Ok::<_, zbus::Error>(zbus::fdo::DBusProxy::new(bus).await?.name_has_owner(NAME.try_into()?).await?) };
    ask.await.unwrap_or(false)
}

/// Like everybody who needs the service, by its name. The answer comes when it has the name.
async fn start(bus: &Connection) -> Result<()> { Ok(zbus::fdo::DBusProxy::new(bus).await?.start_service_by_name(NAME.try_into()?, 0).await.map(drop)?) }

fn switch(is_on: bool) -> Result<()> {
    let mut config = Config::open(FILE);
    config.set_unless(BASIC, "Indexing-Enabled", &is_on, true);
    save(config)?;
    let work = async |bus: &Connection| {
        let is_running = is_running(bus).await;
        match (is_on, is_running) {
            (true, true) => say("File Indexer already running\n"),
            (true, false) => {
                say("Enabling and starting the File Indexer\n");
                start(bus).await?;
            }
            (false, is_running) => {
                say("Disabling and stopping the File Indexer\n");
                // KDE's starts it just to end it.
                if is_running {
                    service::ask(bus, PLACE, "quit", &()).await?;
                }
            }
        }
        Ok(())
    };
    on_bus(work)
}

/// Removes the index. The service begins a new one, if it was running.
fn purge() -> Result<ExitCode> {
    let folder = crate::data()?;
    let work = async |bus: &Connection| {
        if !is_running(bus).await {
            // KDE's forgets to end the line, and somebody may look for these words.
            say("File indexer was not running");
            store::remove(&folder)?;
            say("Deleted the index database\n");
            return Ok(ExitCode::SUCCESS);
        }
        let mut owners = service::owners(bus, &[(0, NAME)]).await?;
        let mut wait_for = async |is_there: bool| {
            while let Some(change) = owners.next().await {
                if change.args()?.new_owner().is_some() == is_there {
                    return Ok(());
                }
            }
            anyhow::bail!("the bus is gone")
        };
        begin("Stopping the File Indexer ...");
        service::tell(bus, PLACE, "quit", &()).await?;
        let late = async {
            Timer::after(LIMIT).await;
            say(" - failed to stop!\n");
            leave(1)
        };
        future::or(wait_for(false), late).await?;
        say(" - done\n");
        store::remove(&folder)?;
        begin("Deleted the index database\nRestarting the File Indexer");
        if let Err(e) = start(bus).await {
            say("\n");
            return Err(e).context("It doesn't start again");
        }
        say(" - restarted\n");
        Ok(ExitCode::SUCCESS)
    };
    on_bus(work)
}

/// Opens the index only for looking. Without one, says so.
fn open() -> Result<Option<Store>> {
    let store = Store::open_to_look(&crate::data()?).ok();
    if store.is_none() {
        say(entries::NO_INDEX);
    }
    Ok(store)
}

fn failed() -> Result<ExitCode> {
    let Some(store) = open()? else { return Ok(ExitCode::FAILURE) };
    let look = store.look()?;
    let mut all = Vec::new();
    look.each(Table::Failed, |id, _| {
        all.extend(id.try_into().ok().map(u64::from_ne_bytes));
        all.len() < MOST
    })?;
    if all.is_empty() {
        say("All Files were indexed successfully\n");
        return Ok(ExitCode::SUCCESS);
    }
    say("The following files could not be indexed:\n");
    for id in &all {
        say([&look.path(*id)?.unwrap_or_default()[..], b"\n"].concat());
    }
    if all.len() == MOST {
        say("... list truncated\n");
    }
    Ok(ExitCode::SUCCESS)
}

fn row(name: &str, size: &str, part: f64) -> String {
    // Qt makes 1.563 of 1.5625, and Rust 1.562.
    let part = if part.is_nan() { "nan".to_owned() } else { format!("{:.3}", part.next_up()) };
    format!("{name:>20}:{size:>15}{part:>10} %\n")
}

fn sizes(words: &Words) -> Result<ExitCode> {
    let Some(store) = open()? else { return Ok(ExitCode::FAILURE) };
    let look = store.look()?;
    let all = TABLES.iter().map(|(table, ..)| look.size(*table)).collect::<Result<Vec<_>>>()?;
    let used: u64 = all.iter().sum();
    say(format!("File Size: {}\nUsed:      {}\n\n", words.size(store.size()?), words.size(used)));
    for (name, size) in NAMES.iter().zip(all) {
        say(row(name, &words.size(size), 100.0 * size as f64 / used as f64));
    }
    Ok(ExitCode::SUCCESS)
}

/// The service starts if it isn't running, and hears it then.
fn tell(method: &str, text: &str) -> ExitCode {
    let told = on_bus(async |bus: &Connection| Ok(service::ask(bus, PLANS, method, &()).await.map(drop)?));
    say(text);
    // KDE's says the same when nobody has heard it.
    if let Err(e) = told {
        complain(format!("{e:#}\n"));
    }
    ExitCode::SUCCESS
}

pub fn run() -> Result<ExitCode> {
    let words = Words::load("balooctl6");
    let program = program(&words);
    let given = program.given();
    let Some((command, rest)) = given.rest.split_first() else { program.show_help(1) };
    match &**command {
        "config" => config::run(&words, rest),
        "status" => status::run(&words, given.value("format").unwrap_or("multiline"), rest),
        "enable" => switch(true).map(|()| ExitCode::SUCCESS),
        "disable" => switch(false).map(|()| ExitCode::SUCCESS),
        "purge" => purge(),
        "suspend" => Ok(tell("suspend", "File Indexer suspended\n")),
        "resume" => Ok(tell("resume", "File Indexer resumed\n")),
        "check" => Ok(tell("checkUnindexedFiles", "Started search for unindexed files\n")),
        "index" => entries::index(rest),
        "clear" => entries::clear(rest),
        "failed" => failed(),
        "indexSize" => sizes(&words),
        "monitor" => on_bus(async |bus: &Connection| monitor::run(bus, &words).await),
        _ => program.show_help(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows() {
        assert_eq!(row("PostingDB", "4.00 KiB", 100.0 / 9.0), "           PostingDB:       4.00 KiB    11.111 %\n");
        assert_eq!(row("IdTree", "4.00 KiB", 1.5625), "              IdTree:       4.00 KiB     1.563 %\n");
        assert_eq!(row("FailedIdsDB", "0 B", f64::NAN), "         FailedIdsDB:            0 B       nan %\n");
    }
}
