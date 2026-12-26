// SPDX-FileCopyrightText: 2014 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2015 Pinak Ahuja <pinak.ahuja@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What others can ask us to do: System Settings, `balooctl6` and whoever shows how far we are.
use crate::BATCH;
use crate::desk::{Desk, State};
use crate::folders::{Folders, Settings};
use crate::watch::Watch;
use saphirre_kde::mounts;
use std::sync::Arc;
use zbus::message::Header;
use zbus::object_server::SignalEmitter;
use zbus::{Connection, interface};

pub const NAME: &str = "org.kde.baloo";
pub const SCHEDULER: &str = "/scheduler";
pub const INDEXER: &str = "/fileindexer";

pub struct Main {
    pub desk: Arc<Desk>,
    /// Nothing if the kernel doesn't let us watch anything
    pub watch: Option<Watch>,
    pub over: async_channel::Sender<()>,
}

#[interface(name = "org.kde.baloo.main")]
impl Main {
    #[zbus(name = "quit")]
    fn quit(&self) { _ = self.over.try_send(()); }

    /// Reads the settings again.
    #[zbus(name = "updateConfig")]
    async fn update(&self) {
        let folders = blocking::unblock(|| Arc::new(Folders::new(Settings::load(), &mounts::read()))).await;
        self.desk.set(|now| {
            now.change(folders.clone());
            now.is_watching = self.watch.is_none();
        });
        if let Some(watch) = &self.watch {
            watch.change(folders);
        }
    }
}

pub struct Scheduler(pub Arc<Desk>);

#[interface(name = "org.kde.baloo.scheduler")]
impl Scheduler {
    #[zbus(name = "suspend")]
    fn suspend(&self) { self.0.set(|now| now.is_suspended = true); }

    #[zbus(name = "resume")]
    fn resume(&self) { self.0.set(|now| now.is_suspended = false); }

    #[zbus(name = "getRemainingTime")]
    fn remaining_time(&self) -> u32 {
        let now = self.0.look();
        if now.state == State::Reading { now.guess.time() } else { 0 }
    }

    #[zbus(name = "checkUnindexedFiles")]
    fn check(&self) { self.0.set(|now| now.check()); }

    #[zbus(name = "checkStaleIndexEntries")]
    fn clean(&self) { self.0.set(|now| now.clean()); }

    #[zbus(name = "getBatchSize")]
    fn batch_size(&self) -> u32 { BATCH as u32 }

    #[zbus(property(emits_changed_signal = "false"), name = "state")]
    fn state(&self) -> i32 { self.0.look().state as i32 }

    #[zbus(signal, name = "stateChanged")]
    async fn state_changed(emitter: &SignalEmitter<'_>, state: i32) -> zbus::Result<()>;
}

pub struct Indexer(pub Arc<Desk>);

#[interface(name = "org.kde.baloo.fileindexer")]
impl Indexer {
    #[zbus(name = "registerMonitor")]
    fn listen(&self, #[zbus(header)] header: Header<'_>) {
        if let Some(name) = header.sender() {
            self.0.look().listeners.insert(name.to_string());
        }
    }

    #[zbus(name = "unregisterMonitor")]
    fn leave(&self, #[zbus(header)] header: Header<'_>) {
        if let Some(name) = header.sender() {
            self.0.look().listeners.remove(name.as_str());
        }
    }

    #[zbus(property(emits_changed_signal = "false"), name = "currentFile")]
    fn file(&self) -> String { self.0.look().file.clone() }

    #[zbus(property(emits_changed_signal = "false"), name = "indexFast")]
    fn is_fast(&self) -> bool { self.0.look().is_alone }

    #[zbus(signal, name = "startedIndexingFile")]
    pub async fn started(emitter: &SignalEmitter<'_>, path: &str) -> zbus::Result<()>;

    /// Of older versions. Nobody sends it any more.
    #[zbus(signal, name = "finishedIndexingFile")]
    async fn finished(emitter: &SignalEmitter<'_>, path: &str) -> zbus::Result<()>;

    #[zbus(signal, name = "finishedIndexingFile1")]
    pub async fn finished_one(emitter: &SignalEmitter<'_>, path: &str, is_new: i32, result: i32) -> zbus::Result<()>;

    /// How long the last ones took, in thousandths of a second, and how many they were
    #[zbus(signal, name = "committedBatch")]
    pub async fn round(emitter: &SignalEmitter<'_>, time: u32, count: u32) -> zbus::Result<()>;
}

/// Tells everybody. If nobody can hear it, the bus is gone, and somebody else notices that.
pub async fn state(bus: &Connection, state: State) {
    if let Ok(emitter) = SignalEmitter::new(bus, SCHEDULER) {
        _ = Scheduler::state_changed(&emitter, state as i32).await;
    }
}
