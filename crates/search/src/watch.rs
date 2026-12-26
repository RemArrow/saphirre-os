// SPDX-FileCopyrightText: 2007-2010 Sebastian Trueg <trueg@kde.org>
// SPDX-FileCopyrightText: 2012-2014 Vishesh Handa <vhanda@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Hears from the kernel what happens in all of the folders. That is a thread of its own: whoever unpacks an archive
//! makes thousands of changes, and the kernel only keeps so many.
use crate::disk::folders_in;
use crate::folders::Folders;
use crate::queue::Event;
use anyhow::Result;
use async_channel::Sender;
use rustix::event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll};
use rustix::fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags};
use rustix::io::Errno;
use std::collections::HashMap;
use std::mem::{MaybeUninit, take};
use std::os::fd::OwnedFd;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// Many small changes at once are less work than one by one.
const PAUSE: Duration = Duration::from_millis(10);
/// Both halves of a move come right after each other. If the second one is missing, the file is out of our folders.
pub const PATIENCE: Duration = Duration::from_millis(500);
/// So many new folders until it's time to listen again
const ROUND: usize = 1000;

#[derive(Debug, PartialEq)]
pub enum News {
    Events(Vec<Event>),
    /// Every folder has somebody who listens.
    Ready,
    /// The kernel had more to tell than it could keep. Only a look at everything helps.
    Lost,
}

struct Folder {
    /// The one above, if we watch it, and the name in there. Without one, the name is the whole path.
    above: Option<i32>,
    name: Box<str>,
}

struct Moving {
    cookie: u32,
    /// The folder that it was in. That one can move, too.
    folder: i32,
    name: Box<str>,
    /// If it's a folder itself
    watched: Option<i32>,
    since: Instant,
}

struct Tree {
    inotify: OwnedFd,
    all: HashMap<i32, Folder>,
    inside: HashMap<(i32, Box<str>), i32>,
    /// Those that aren't in another one
    roots: Vec<i32>,
    folders: Arc<Folders>,
    /// Those that moved away, until it's clear where to
    moving: Vec<Moving>,
    is_full: bool,
    is_lost: bool,
}

fn flags() -> WatchFlags {
    use WatchFlags as W;
    W::MOVED_FROM | W::MOVED_TO | W::DELETE | W::DELETE_SELF | W::CLOSE_WRITE | W::CREATE | W::ATTRIB | W::MODIFY | W::ONLYDIR | W::EXCL_UNLINK | W::DONT_FOLLOW
}

impl Tree {
    fn new(folders: Arc<Folders>) -> Result<Self> {
        let inotify = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?;
        Ok(Self { inotify, all: HashMap::new(), inside: HashMap::new(), roots: Vec::new(), folders, moving: Vec::new(), is_full: false, is_lost: false })
    }

    fn path(&self, id: i32) -> Option<String> {
        let mut names = Vec::new();
        let mut next = Some(id);
        while let Some(one) = next {
            let folder = self.all.get(&one)?;
            names.push(&*folder.name);
            next = folder.above;
        }
        names.reverse();
        Some(names.join("/"))
    }

    /// The number of a folder, by its path
    fn find(&self, path: &str) -> Option<i32> {
        let root = |path: &str| self.roots.iter().copied().find(|id| self.all.get(id).is_some_and(|f| *f.name == *path));
        // Roots can be inside of each other, and only one of them has the rest.
        path.match_indices('/').map(|(at, _)| at).chain([path.len()]).filter_map(|at| Some((at, root(&path[..at])?))).find_map(|(at, start)| {
            path[at..].split('/').filter(|n| !n.is_empty()).try_fold(start, |id, name| self.inside.get(&(id, name.into())).copied())
        })
    }

    /// Nothing if it can't be watched
    fn add(&mut self, above: Option<i32>, path: &str) -> Option<i32> {
        match inotify::add_watch(&self.inotify, path, flags()) {
            Ok(id) => {
                let (folder, name) = path.rsplit_once('/')?;
                let above = above.or_else(|| self.find(folder)).filter(|above| self.all.contains_key(above));
                let name = if above.is_some() { name } else { path };
                // It may be known by another name.
                self.detach(id);
                match above {
                    Some(above) => _ = self.inside.insert((above, name.into()), id),
                    None => self.roots.push(id),
                }
                self.all.insert(id, Folder { above, name: name.into() });
                Some(id)
            }
            Err(Errno::NOSPC) => {
                if !self.is_full {
                    self.is_full = true;
                    eprintln!("The kernel doesn't watch more than {} folders for us. What changes in others is only seen at the next start.", self.all.len());
                }
                None
            }
            // It's gone already, or we may not look into it.
            Err(_) => None,
        }
    }

    fn detach(&mut self, id: i32) {
        self.roots.retain(|root| *root != id);
        if let Some(Folder { above: Some(above), name }) = self.all.get(&id) {
            let key = (*above, name.clone());
            if self.inside.get(&key) == Some(&id) {
                self.inside.remove(&key);
            }
        }
    }

    /// Nobody has to listen there and below any more.
    fn remove(&mut self, id: i32) {
        let mut inside: HashMap<i32, Vec<i32>> = HashMap::new();
        self.inside.iter().for_each(|((above, _), id)| inside.entry(*above).or_default().push(*id));
        let mut all = vec![id];
        while let Some(id) = all.pop() {
            all.extend(inside.remove(&id).unwrap_or_default());
            self.detach(id);
            self.all.remove(&id);
            let _ = inotify::remove_watch(&self.inotify, id);
        }
    }

    /// Listens in a new folder and everything that is in it already.
    fn add_all(&mut self, root: &str, mut round: impl FnMut(&mut Self)) {
        let (folders, mut count) = (self.folders.clone(), 0);
        folders_in(&folders, root, &mut |above, path| {
            count += 1;
            if count % ROUND == 0 {
                round(self);
            }
            self.add(above, path)
        });
    }

    fn read(&mut self, events: &mut Vec<Event>) -> Result<()> {
        let mut buffer = [MaybeUninit::uninit(); 1 << 15];
        let inotify = self.inotify.try_clone()?;
        let mut reader = inotify::Reader::new(&inotify, &mut buffer);
        loop {
            let event = match reader.next() {
                Ok(event) => event,
                Err(Errno::AGAIN) => return Ok(()),
                Err(Errno::INTR) => continue,
                Err(e) => return Err(e.into()),
            };
            let what = event.events();
            if what.contains(ReadFlags::QUEUE_OVERFLOW) {
                self.is_lost = true;
                continue;
            }
            // Nobody can ask for names that aren't text.
            let Ok(name) = event.file_name().map_or(Ok(""), |n| n.to_str()) else { continue };
            self.take(event.wd(), what, event.cookie(), name, events);
        }
    }

    fn take(&mut self, id: i32, what: ReadFlags, cookie: u32, name: &str, events: &mut Vec<Event>) {
        if what.contains(ReadFlags::IGNORED) {
            // The kernel has forgotten it, so its number can come again.
            self.detach(id);
            self.all.remove(&id);
            return;
        }
        let Some(folder) = self.path(id) else { return };
        if name.is_empty() {
            // Of a folder itself. The one above says the same, if there is one.
            if self.all.get(&id).is_some_and(|f| f.above.is_none()) {
                if what.contains(ReadFlags::DELETE_SELF) {
                    events.push(Event::Gone(folder));
                } else if what.contains(ReadFlags::ATTRIB) {
                    events.push(Event::Properties(folder));
                }
            }
            return;
        }
        let path = format!("{folder}/{name}");
        let is_folder = what.contains(ReadFlags::ISDIR);
        let is_wanted = if is_folder { self.folders.wants_inside(&path, name) } else { self.folders.wants_name(name) };
        // What was moved away has left its place, whatever comes there now.
        if what.intersects(ReadFlags::CREATE | ReadFlags::MOVED_TO)
            && let Some(at) = self.moving.iter().position(|m| m.folder == id && *m.name == *name && m.cookie != cookie)
        {
            let old = self.moving.remove(at);
            self.forget(&old, events);
        }
        if what.contains(ReadFlags::MOVED_FROM) {
            let watched = self.inside.get(&(id, name.into())).copied().filter(|_| is_folder);
            self.moving.push(Moving { cookie, folder: id, name: name.into(), watched, since: Instant::now() });
        } else if what.contains(ReadFlags::MOVED_TO) {
            let from = self.moving.iter().position(|m| m.cookie == cookie).map(|at| self.moving.remove(at));
            // Another folder can only be there if it's empty, and then it's gone now.
            if let Some(old) = self.inside.get(&(id, name.into())).copied().filter(|old| from.as_ref().is_none_or(|f| f.watched != Some(*old))) {
                self.remove(old);
            }
            match from {
                Some(from) if is_wanted => {
                    let before = self.path(from.folder).map(|folder| format!("{folder}/{}", from.name));
                    if let Some(moved) = from.watched {
                        self.detach(moved);
                        self.inside.insert((id, name.into()), moved);
                        self.all.insert(moved, Folder { above: Some(id), name: name.into() });
                    } else if is_folder {
                        self.add_all(&path, |_| {});
                    }
                    events.push(match before {
                        Some(before) => Event::Moved(before, path),
                        None => Event::New(path),
                    });
                }
                Some(from) => self.forget(&from, events),
                // It may have taken the place of another one, and nobody tells us that.
                None if is_wanted => {
                    events.push(Event::Gone(path.clone()));
                    self.arrive(path, is_folder, events);
                }
                None => {}
            }
        } else if what.contains(ReadFlags::CREATE) {
            if is_wanted {
                self.arrive(path, is_folder, events);
            }
        } else if is_wanted {
            if what.contains(ReadFlags::DELETE) {
                events.push(Event::Gone(path.clone()));
            }
            if what.intersects(ReadFlags::CLOSE_WRITE | ReadFlags::MODIFY) {
                events.push(Event::Changed(path));
            } else if what.contains(ReadFlags::ATTRIB) {
                events.push(Event::Properties(path));
            }
        }
    }

    fn arrive(&mut self, path: String, is_folder: bool, events: &mut Vec<Event>) {
        if is_folder {
            // First we listen, and then somebody looks what is in it. So nothing gets lost in between.
            self.add_all(&path, |_| {});
        }
        events.push(Event::New(path));
    }

    fn forget(&mut self, one: &Moving, events: &mut Vec<Event>) {
        if let Some(id) = one.watched {
            self.remove(id);
        }
        // Without its folder, it went together with that.
        if let Some(folder) = self.path(one.folder) {
            events.push(Event::Gone(format!("{folder}/{}", one.name)));
        }
    }

    /// Whatever didn't come back is out of our folders.
    fn give_up(&mut self, now: Instant, events: &mut Vec<Event>) {
        for one in take(&mut self.moving) {
            if now.duration_since(one.since) >= PATIENCE { self.forget(&one, events) } else { self.moving.push(one) }
        }
    }

    /// The user wants other folders, or it's the start.
    fn change(&mut self, folders: Arc<Folders>, mut round: impl FnMut(&mut Self)) {
        self.folders = folders.clone();
        let mut unwanted: Vec<(Option<String>, i32)> = self.all.keys().map(|id| (self.path(*id), *id)).filter(|(p, _)| p.as_ref().is_none_or(|p| !folders.wants(p))).collect();
        unwanted.sort_unstable();
        for (_, id) in unwanted {
            // With one of them, those inside are gone, too. What is wanted in there comes back below.
            if self.all.contains_key(&id) {
                self.remove(id);
            }
        }
        for root in folders.list(true) {
            self.add_all(root, &mut round);
        }
    }
}

/// The other end of the thread
pub struct Watch {
    orders: mpsc::Sender<Arc<Folders>>,
    bell: Arc<OwnedFd>,
}

impl Watch {
    pub fn start(folders: Arc<Folders>, news: Sender<News>) -> Result<Self> {
        let (orders, coming) = channel();
        let bell = Arc::new(eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)?);
        let watch = Self { orders, bell: bell.clone() };
        watch.change(folders.clone());
        let mut tree = Tree::new(folders)?;
        thread::Builder::new().name("folders".into()).spawn(move || {
            if let Err(e) = work(&mut tree, &coming, &bell, &news) {
                eprintln!("Nobody watches the folders any more: {e:#}");
            }
        })?;
        Ok(watch)
    }

    /// From now on, these folders count. Afterwards comes `Ready`.
    pub fn change(&self, folders: Arc<Folders>) {
        let _ = self.orders.send(folders);
        let _ = rustix::io::write(&self.bell, &1u64.to_ne_bytes());
    }
}

fn work(tree: &mut Tree, orders: &Receiver<Arc<Folders>>, bell: &OwnedFd, news: &Sender<News>) -> Result<()> {
    let send = |what| news.send_blocking(what).is_ok();
    let hear = |tree: &mut Tree| -> Result<bool> {
        let mut events = Vec::new();
        tree.read(&mut events)?;
        tree.give_up(Instant::now(), &mut events);
        Ok((!take(&mut tree.is_lost) || send(News::Lost)) && (events.is_empty() || send(News::Events(events))))
    };
    loop {
        // Only the last order counts.
        if let Some(folders) = orders.try_iter().last() {
            let _ = rustix::io::read(bell, &mut [0; 8]);
            tree.change(folders, |tree| {
                let _ = hear(tree);
            });
            if !send(News::Ready) {
                return Ok(());
            }
        }
        if !hear(tree)? {
            return Ok(());
        }
        let limit = (!tree.moving.is_empty()).then(|| Timespec { tv_sec: 0, tv_nsec: PATIENCE.as_nanos() as i64 });
        let mut both = [PollFd::new(&tree.inotify, PollFlags::IN), PollFd::new(bell, PollFlags::IN)];
        match poll(&mut both, limit.as_ref()) {
            Ok(_) | Err(Errno::INTR) => {}
            Err(e) => return Err(e.into()),
        }
        thread::sleep(PAUSE);
    }
}

#[cfg(test)]
pub mod tests;
