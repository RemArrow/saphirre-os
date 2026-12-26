// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A panel that is slow and starts again while something goes on.
use anyhow::{Result, ensure};
use async_io::Timer;
use futures_lite::future;
use saphirre_kde::progress::Progress;
use saphirre_kde::testing::World;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zbus::blocking::connection;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};
use zbus::{block_on, interface};

const NAME: &str = "org.kde.JobViewServer";

/// The number that each view has shown last, and whether it's over
type Views = Arc<Mutex<BTreeMap<String, (u32, bool)>>>;

struct Panel {
    views: Views,
    slow: Duration,
}

struct View(String, Views);

fn percent(state: &HashMap<String, OwnedValue>) -> u32 { state.get("percent").and_then(|v| u32::try_from(v).ok()).unwrap_or(1000) }

#[interface(name = "org.kde.JobViewServerV2")]
impl Panel {
    #[zbus(name = "requestView")]
    async fn request_view(&self, _program: &str, _abilities: i32, state: HashMap<String, OwnedValue>, #[zbus(object_server)] server: &zbus::ObjectServer) -> OwnedObjectPath {
        let path = {
            let mut views = self.views.lock().expect("views");
            let path = format!("/view/{}", views.len());
            views.insert(path.clone(), (percent(&state), false));
            path
        };
        server.at(&*path, View(path.clone(), self.views.clone())).await.expect("view");
        Timer::after(self.slow).await;
        OwnedObjectPath::try_from(path).expect("path")
    }
}

#[interface(name = "org.kde.JobViewV3")]
impl View {
    #[zbus(name = "update")]
    fn update(&self, state: HashMap<String, OwnedValue>) {
        self.1.lock().expect("views").entry(self.0.clone()).or_default().0 = percent(&state);
    }

    #[zbus(name = "terminate")]
    fn terminate(&self, _error: u32, _text: &str, _hints: HashMap<String, OwnedValue>) {
        self.1.lock().expect("views").entry(self.0.clone()).or_default().1 = true;
    }
}

/// What a program does: it looks whether somebody wants to stop it, and in between it says how far it is.
async fn goes_on(progress: &mut Progress, from: u32, to: u32) -> Result<()> {
    for percent in from..to {
        let stopped = async { progress.stopped().await.map(|()| true) };
        let time = async {
            Timer::after(Duration::from_millis(10)).await;
            Ok(false)
        };
        ensure!(!future::or(stopped, time).await?, "nobody has stopped it");
        progress.set(BTreeMap::from([("percent", percent.into())])).await?;
    }
    Ok(())
}

#[test]
#[ignore = "needs a bus"]
fn slow_panel() -> Result<()> {
    let world = World::new("UTC")?;
    let views = Views::default();
    let panel = |slow| -> Result<_> {
        let panel = Panel { views: views.clone(), slow: Duration::from_millis(slow) };
        Ok(connection::Builder::address(&*world.session.address)?.serve_at("/JobViewServer", panel)?.name(NAME)?.build()?)
    };
    let program = world.session.connect()?;
    let first = panel(0)?;
    let mut progress = block_on(Progress::new(program.inner(), "test", BTreeMap::from([("percent", 0u32.into())])))?;
    block_on(goes_on(&mut progress, 1, 5))?;
    first.release_name(NAME)?;
    // It takes much longer to answer than the program waits at a time.
    let second = panel(300)?;
    block_on(goes_on(&mut progress, 5, 60))?;
    let now = views.lock().expect("views").clone();
    ensure!(now.len() == 2, "asked too often: {now:?}");
    ensure!(now["/view/1"].0 > 30, "old news: {now:?}");
    // This one is gone before it has answered, and in the end nothing stays open in the last one.
    second.release_name(NAME)?;
    let third = panel(300)?;
    block_on(goes_on(&mut progress, 60, 70))?;
    third.release_name(NAME)?;
    let _fourth = panel(100)?;
    block_on(goes_on(&mut progress, 70, 75))?;
    block_on(progress.end(None))?;
    block_on(Timer::after(Duration::from_millis(500)));
    let now = views.lock().expect("views").clone();
    ensure!(now.len() == 4 && now["/view/3"] == (74, true), "{now:?}");
    Ok(())
}

#[test]
#[ignore = "needs a bus"]
fn reused_path() -> Result<()> {
    let world = World::new("UTC")?;
    let panel = |views| -> Result<_> {
        Ok(connection::Builder::address(&*world.session.address)?.serve_at("/JobViewServer", Panel { views, slow: Duration::ZERO })?.name(NAME)?.build()?)
    };
    let program = world.session.connect()?;
    let first = panel(Views::default())?;
    let job = || block_on(Progress::new(program.inner(), "test", BTreeMap::from([("percent", 1u32.into())])));
    let old = job()?;
    first.release_name(NAME)?;
    let views = Views::default();
    let _second = panel(views.clone())?;
    let new = job()?;
    block_on(old.end(None))?;
    block_on(Timer::after(Duration::from_millis(150)));
    assert_eq!(views.lock().unwrap()["/view/0"], (1, false));
    block_on(new.end(None))
}

struct Power(Arc<Mutex<bool>>);
#[interface(name = "org.freedesktop.PowerManagement.Inhibit")]
impl Power {
    fn inhibit(&self, _app: &str, _why: &str) -> u32 {
        *self.0.lock().unwrap() = true;
        1
    }
    #[zbus(name = "UnInhibit")]
    fn release(&self, _id: u32) { *self.0.lock().unwrap() = false; }
}

#[test]
#[ignore = "needs a bus"]
fn power_again() -> Result<()> {
    const NAME: &str = "org.freedesktop.PowerManagement.Inhibit";
    let world = World::new("UTC")?;
    let awake = Arc::new(Mutex::new(false));
    let power = || -> Result<_> {
        Ok(connection::Builder::address(&*world.session.address)?.serve_at("/org/freedesktop/PowerManagement/Inhibit", Power(awake.clone()))?.name(NAME)?.build()?)
    };
    let program = world.session.connect()?;
    let first = power()?;
    let job = block_on(Progress::new(program.inner(), "test", BTreeMap::new()))?;
    block_on(Timer::after(Duration::from_secs(11)));
    assert!(*awake.lock().unwrap());
    first.release_name(NAME)?;
    *awake.lock().unwrap() = false;
    let _second = power()?;
    block_on(Timer::after(Duration::from_millis(500)));
    assert!(*awake.lock().unwrap());
    block_on(job.end(None))?;
    block_on(Timer::after(Duration::from_millis(200)));
    assert!(!*awake.lock().unwrap());
    Ok(())
}
