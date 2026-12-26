// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Signals only count if they come from the service that they are supposed to come from.
use anyhow::Result;
use async_io::Timer;
use futures_lite::{StreamExt, future};
use saphirre_kde::service;
use saphirre_kde::testing::World;
use std::time::Duration;
use zbus::blocking::Connection;
use zbus::message::Type;
use zbus::{Message, MatchRule, block_on, connection};

const NAME: &str = "org.example.Login";

/// With `to`, the bus passes it on without looking at what anybody listens to.
fn say(by: &Connection, to: Option<&str>, number: u32) -> Result<()> { Ok(by.emit_signal(to, "/login", NAME, "Sleeps", &number)?) }

#[test]
#[ignore = "needs a bus"]
fn only_from_the_service() -> Result<()> {
    let world = World::new("UTC")?;
    let [stranger, old, new] = [world.system.connect()?, world.system.connect()?, world.system.connect()?];
    block_on(async {
        let us = connection::Builder::address(&*world.system.address)?.build().await?;
        let rule = MatchRule::builder().msg_type(Type::Signal).sender(NAME)?.interface(NAME)?.build();
        let mut signals = service::listen(&us, rule).await?;
        let me = us.unique_name().map(ToString::to_string);
        let mut heard = async || {
            let mut all = Vec::new();
            while let Some(message) = future::or(signals.next(), async { Timer::after(Duration::from_millis(200)).await; None }).await {
                all.push(Message::body(&message?).deserialize::<u32>()?);
            }
            anyhow::Ok(all)
        };
        say(&stranger, me.as_deref(), 1)?;
        assert!(heard().await?.is_empty(), "nobody has this name");
        old.request_name(NAME)?;
        say(&old, None, 2)?;
        say(&stranger, me.as_deref(), 3)?;
        say(&old, me.as_deref(), 4)?;
        assert_eq!(heard().await?, [2, 4]);
        old.release_name(NAME)?;
        new.request_name(NAME)?;
        for number in 5..500 {
            say(if number % 2 == 0 { &new } else { &stranger }, me.as_deref(), number)?;
        }
        assert_eq!(heard().await?, (5..500).filter(|n| n % 2 == 0).collect::<Vec<_>>());
        Ok(())
    })
}
