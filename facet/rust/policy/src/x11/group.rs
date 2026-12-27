// SPDX-FileCopyrightText: 1999, 2000 Matthias Ettrich <ettrich@kde.org>
// SPDX-FileCopyrightText: 2003 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Parents and window groups. A group dialog has a list of parents instead of one parent pointer.

/// What tells which program a window belongs to.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Application {
    pub window: u32,
    /// The window itself if its program names none.
    pub leader: u32,
    /// Zero for old programs that don't say it.
    pub pid: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match {
    Different,
    Same,
    /// Everything fits, but the roles of the windows can still tell them apart.
    Roles,
}

/// Whether two windows belong to the same program. `related` ones do: one of them is a dialog of the other, or they share a
/// group. `across` says that one program may have several processes.
pub fn compare(a: Application, b: Application, related: bool, across: bool, machine: bool, class: bool) -> Match {
    let leaders = a.window != a.leader && b.window != b.leader;
    if related || leaders && a.leader == b.leader {
        Match::Same
    } else if !machine || !class || a.pid == 0 || b.pid == 0 || !across && (a.pid != b.pid || leaders) {
        Match::Different
    } else if across {
        Match::Same
    } else {
        Match::Roles
    }
}

/// A role with a number sign in it stands for a main window of its own: two windows of a file manager, for example, should
/// feel like two programs. While someone uses one of them, the other one may still come up from it, and `relaxed` allows that.
pub fn roles(group_dialog: bool, same_group: bool, same: bool, numbered: bool, relaxed: bool, active: bool) -> bool {
    if group_dialog { same_group } else { !numbered || same || relaxed && active }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transient {
    /// The root window stands for the whole group.
    pub parent: u32,
    /// What the property should say.
    pub property: u32,
    pub cycle: bool,
}

/// Which window a dialog belongs to. `hint` is what its program says, and `chain` is the window we know there, its own
/// parent and so on. It starts with another window than the hint if that one is inside of a window that we know. Twenty
/// parents are as bad as a circle. A splash screen belongs to its whole group, but its property stays as it is.
pub fn verify(window: u32, root: u32, hint: u32, set: bool, splash: bool, chain: &[u32]) -> Transient {
    if hint == 0 && !set && !splash {
        return Transient { parent: 0, property: 0, cycle: false };
    }
    let property = match hint {
        0 if splash => 0,
        0 => root,
        id if id == window => root,
        _ => chain.first().copied().unwrap_or(hint),
    };
    let cycle = chain.len() >= 20 || chain.contains(&window);
    Transient { parent: if cycle || chain.is_empty() { root } else { property }, property, cycle }
}

/// A window, by its place in the list. Its dialogs are `links[begin..end]`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Node {
    /// Past the end of the list if there is none.
    pub parent: usize,
    pub group: usize,
    pub transient: bool,
    /// It belongs to the whole group.
    pub dialog: bool,
    pub begin: usize,
    pub end: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Link {
    pub child: usize,
    pub removed: bool,
}

struct Graph<'a> {
    nodes: &'a [Node],
    links: &'a [Link],
}

impl Graph<'_> {
    fn children(&self, node: &Node) -> impl Iterator<Item = usize> + '_ {
        self.links.get(node.begin..node.end).unwrap_or_default().iter().filter(|link| !link.removed).map(|link| link.child)
    }

    fn parent(&self, child: usize) -> Option<usize> { self.nodes.get(child).map(|node| node.parent).filter(|&parent| parent < self.nodes.len()) }

    /// Whether following the single parents leads there. They can go round in a circle.
    fn below(&self, parent: usize, mut child: usize) -> bool {
        for _ in self.nodes {
            let Some(next) = self.parent(child) else { break };
            if next == parent { return true; }
            child = next;
        }
        false
    }

    /// Whether it is a dialog of just this window.
    fn direct(&self, parent: usize, child: usize) -> bool {
        if let Some(only) = self.parent(child) { return only == parent; }
        let (above, below) = (&self.nodes[parent], &self.nodes[child]);
        below.transient && above.group == below.group && self.children(above).any(|id| id == child)
    }

    /// The same, or a dialog of one of its dialogs and so on.
    fn has(&self, parent: usize, mut child: usize) -> bool {
        let mut seen = Vec::new();
        while let Some(next) = self.parent(child) {
            if next == parent { return true; }
            if seen.contains(&child) { return false; }
            seen.push(child);
            child = next;
        }
        let Some(target) = self.nodes.get(child).filter(|node| node.transient) else { return false };
        // It belongs to a group, so the way there is only known from above.
        let mut pending = vec![parent];
        while let Some(index) = pending.pop() {
            let Some(node) = self.nodes.get(index).filter(|node| node.group == target.group) else { continue };
            if self.children(node).any(|id| id == child) { return true; }
            if !seen.contains(&index) {
                seen.push(index);
                pending.extend(self.children(node));
            }
        }
        false
    }

    /// Whether the links lead there, through any group.
    fn leads(&self, from: usize, to: usize) -> bool {
        let mut seen = vec![from];
        let mut next = 0;
        while let Some(node) = seen.get(next).and_then(|&index| self.nodes.get(index)) {
            for child in self.children(node) {
                if child == to { return true; }
                if !seen.contains(&child) { seen.push(child); }
            }
            next += 1;
        }
        false
    }
}

pub fn has(nodes: &[Node], links: &[Link], parent: usize, child: usize) -> bool { Graph { nodes, links }.has(parent, child) }

/// Takes links away until no window is a dialog of its own dialog, and each one hangs only on the last window of a chain.
/// Without that, everything that follows the links takes ages. The first `members` nodes are the group, and the one that came
/// first stays below. Later steps have to see what earlier ones took away.
///
/// KWin stops there, and a circle can be left: two splash screens of a program belong to all its windows, also to those that
/// come later. If each of them has a dialog of its own, everyone is above everyone, and KWin goes round in that until
/// it crashes. In ours, the window that came last lets go.
pub fn prune(nodes: &[Node], links: &mut [Link], members: usize) {
    let members = members.min(nodes.len());
    let remove = |links: &mut [Link], parent: usize, child| {
        if let Some(list) = links.get_mut(nodes[parent].begin..nodes[parent].end) {
            for link in list.iter_mut().filter(|link| link.child == child) { link.removed = true; }
        }
    };
    for dialog in (0..members).filter(|&i| nodes[i].dialog) {
        for parent in (0..members).filter(|&i| i != dialog) {
            let graph = Graph { nodes, links };
            if graph.below(dialog, parent) || nodes[parent].dialog && graph.has(dialog, parent) && graph.has(parent, dialog) {
                remove(links, parent, dialog);
            }
            for other in (0..members).filter(|&i| i != dialog && i != parent) {
                let graph = Graph { nodes, links };
                if !graph.direct(parent, dialog) { break; }
                if graph.direct(other, dialog) {
                    if graph.has(parent, other) { remove(links, parent, dialog); }
                    if (Graph { nodes, links }).has(other, parent) { remove(links, other, dialog); }
                }
            }
        }
    }
    for parent in (0..nodes.len()).rev() {
        for index in nodes[parent].begin..nodes[parent].end {
            let Some(&Link { child, removed: false }) = links.get(index) else { continue };
            if nodes.get(child).is_some_and(|node| node.dialog) && (Graph { nodes, links }).leads(child, parent) { remove(links, parent, child); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrong_or_missing_parent() {
        assert_eq!(verify(1, 9, 0, true, true, &[]), Transient { parent: 9, property: 0, cycle: false });
        assert_eq!(verify(1, 9, 0, true, false, &[]).property, 9);
        assert_eq!(verify(1, 9, 0, false, false, &[]), Transient { parent: 0, property: 0, cycle: false });
        assert_eq!(verify(1, 9, 1, true, false, &[]), Transient { parent: 9, property: 9, cycle: false });
        assert_eq!(verify(1, 9, 4, true, false, &[]), Transient { parent: 9, property: 4, cycle: false });
        assert_eq!(verify(1, 9, 2, true, false, &[3, 1]), Transient { parent: 9, property: 3, cycle: true });
        assert_eq!(verify(1, 9, 2, true, false, &[2; 20]).parent, 9);
        assert_eq!(verify(1, 9, 2, true, false, &[2; 19]).parent, 2);
    }

    #[test]
    fn keep_only_the_nearest_parent() {
        let root = Node { parent: usize::MAX, end: 2, ..Node::default() };
        let child = Node { parent: 0, transient: true, begin: 2, end: 3, ..root };
        let dialog = Node { transient: true, dialog: true, end: 0, ..root };
        let nodes = [root, child, dialog];
        let mut links = [1, 2, 2].map(|child| Link { child, removed: false });
        prune(&nodes, &mut links, 3);
        assert!(links[1].removed && !links[2].removed);
        assert!(has(&nodes, &links, 0, 2));
    }

    #[test]
    fn dialogs_of_each_other() {
        // Two dialogs of the same group that hang on each other: the one that came later stays on top.
        let one = Node { parent: usize::MAX, transient: true, dialog: true, begin: 0, end: 1, ..Node::default() };
        let two = Node { begin: 1, end: 2, ..one };
        let mut links = [1, 0].map(|child| Link { child, removed: false });
        prune(&[one, two], &mut links, 2);
        assert!(!links[0].removed && links[1].removed);
    }

    #[test]
    fn two_splash_screens_with_dialogs() {
        // The screens are 0 and 2, their dialogs 1 and 3. Screen 2 is above dialog 1, and screen 0 above dialog 3.
        let screen = |begin, end| Node { parent: usize::MAX, transient: true, dialog: true, begin, end, ..Node::default() };
        let dialog = |parent, begin, end| Node { parent, dialog: false, ..screen(begin, end) };
        let nodes = [screen(0, 1), dialog(0, 1, 2), screen(2, 3), dialog(2, 3, 4)];
        let mut links = [1, 2, 3, 0].map(|child| Link { child, removed: false });
        prune(&nodes, &mut links, 4);
        assert_eq!(links.map(|link| link.removed), [false, false, false, true]);
    }

    #[test]
    fn parents_in_a_circle() {
        let node = |parent| Node { parent, transient: true, ..Node::default() };
        let nodes = [node(1), node(0), Node { dialog: true, ..node(usize::MAX) }];
        assert!(has(&nodes, &[], 1, 0));
        assert!(!has(&nodes, &[], 2, 0));
        prune(&nodes, &mut [], 3);
    }

    #[test]
    fn programs() {
        let window = |window, leader, pid| Application { window, leader, pid };
        let (a, b) = (window(1, 1, 7), window(2, 2, 7));
        assert_eq!(compare(a, b, false, false, true, true), Match::Roles);
        assert_eq!(compare(a, b, false, true, true, true), Match::Same);
        assert_eq!(compare(a, b, false, false, false, true), Match::Different);
        assert_eq!(compare(a, Application { pid: 8, ..b }, false, false, true, true), Match::Different);
        assert_eq!(compare(a, Application { pid: 8, ..b }, false, true, true, true), Match::Same);
        assert_eq!(compare(window(1, 5, 0), window(2, 5, 0), false, false, false, false), Match::Same);
        assert_eq!(compare(window(1, 5, 7), window(2, 6, 7), false, false, true, true), Match::Different);
        assert!(!roles(false, false, false, true, true, false) && roles(false, false, false, true, true, true));
        assert!(!roles(true, false, true, false, true, true));
    }
}
