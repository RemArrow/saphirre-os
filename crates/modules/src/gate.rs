// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Calls for a module that isn't there yet don't get further than this: somebody can start it first.
use crate::locked;
use anyhow::Result;
use async_channel::Receiver;
use saphirre_kde::gate;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use zbus::{Connection, Message};

/// Modules that others can call
#[derive(Clone, Debug, Default)]
pub struct Open(Arc<Mutex<BTreeSet<&'static str>>>);

impl Open {
    pub fn set(&self, module: &'static str, is_open: bool) {
        let mut all = locked(&self.0);
        if is_open { all.insert(module); } else { all.remove(module); }
    }

    fn has(&self, module: &str) -> bool { locked(&self.0).contains(module) }
}

/// The module that somebody calls with this
pub fn module(path: &str) -> Option<&str> { path.strip_prefix("/modules/")?.split('/').next().filter(|n| !n.is_empty()) }

/// The session's bus, like `service::session`. Also calls for modules that aren't `Open`.
pub async fn session() -> Result<(Connection, Open, Receiver<Message>)> {
    let open = Open::default();
    let modules = open.clone();
    let (bus, calls) = gate::session(move |m| m.header().path().and_then(|p| module(p)).is_none_or(|m| modules.has(m))).await?;
    Ok((bus, open, calls))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_called() {
        assert_eq!(["/modules/a", "/modules/a/b/c", "/modules/", "/modules", "/kded", "/x/modules/a"].map(module), [Some("a"), Some("a"), None, None, None, None]);
    }
}
