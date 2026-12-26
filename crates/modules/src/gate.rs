// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Calls for a module that isn't there yet don't get further than this: somebody can start it first. Those that come next
//! wait behind them, so that the module gets all of them in their order.
use crate::locked;
use anyhow::{Context, Result};
use async_channel::Receiver;
use saphirre_kde::gate;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};
use zbus::{Connection, Message};

#[derive(Debug, Default)]
struct Door {
    is_open: bool,
    /// Calls that didn't get through, and haven't come back yet
    waiting: usize,
}

/// Modules that others can call
#[derive(Clone, Debug, Default)]
pub struct Open(Arc<Mutex<BTreeMap<String, Door>>>);

impl Open {
    fn change(&self, module: &str, how: impl FnOnce(&mut Door)) {
        let mut all = locked(&self.0);
        how(all.entry(module.to_owned()).or_default());
        all.retain(|_, d| d.is_open || d.waiting > 0);
    }

    pub fn set(&self, module: &str, is_open: bool) { self.change(module, |d| d.is_open = is_open); }

    /// This one has gone somewhere else, or nowhere.
    pub fn answered(&self, module: &str) { self.change(module, |d| d.waiting = d.waiting.saturating_sub(1)); }

    /// `again`: one that has waited, and that we have passed on to ourselves
    fn lets_in(&self, module: &str, again: bool) -> bool {
        let mut is_in = again;
        self.change(module, |door| {
            is_in |= door.is_open && door.waiting == 0;
            door.waiting = if again { door.waiting.saturating_sub(1) } else { door.waiting + usize::from(!is_in) };
        });
        is_in
    }
}

/// The module that somebody calls with this
pub fn module(path: &str) -> Option<&str> { path.strip_prefix("/modules/")?.split('/').next().filter(|n| !n.is_empty()) }

/// The session's bus, like `service::session`. Also calls for modules that aren't `Open`.
pub async fn session() -> Result<(Connection, Open, Receiver<Message>)> {
    let open = Open::default();
    let (modules, own) = (open.clone(), Arc::<OnceLock<String>>::default());
    let me = own.clone();
    let (bus, calls) = gate::session(move |call| {
        let header = call.header();
        let again = header.sender().is_some_and(|s| own.get().is_some_and(|o| o == s.as_str()));
        header.path().and_then(|p| module(p)).is_none_or(|m| modules.lets_in(m, again))
    }).await?;
    let _ = me.set(bus.unique_name().context("no name on the bus")?.to_string());
    Ok((bus, open, calls))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_order() {
        let open = Open::default();
        assert!(!open.lets_in("a", false) && !open.lets_in("a", false));
        open.set("a", true);
        // Two still wait, so nobody gets past them.
        assert!(!open.lets_in("a", false) && !open.lets_in("b", false));
        assert!(open.lets_in("a", true) && open.lets_in("a", true) && !open.lets_in("a", false));
        assert!(open.lets_in("a", true) && open.lets_in("a", true) && open.lets_in("a", false));
        open.set("a", false);
        assert!(!open.lets_in("a", false));
        open.answered("a");
        open.answered("b");
        assert!(locked(&open.0).is_empty());
    }

    #[test]
    fn who_is_called() {
        assert_eq!(["/modules/a", "/modules/a/b/c", "/modules/", "/modules", "/kded", "/x/modules/a"].map(module), [Some("a"), Some("a"), None, None, None, None]);
    }
}
