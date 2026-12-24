// SPDX-FileCopyrightText: 2017 Martin Gräßlin <mgraesslin@kde.org>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwipeDirection {
    Invalid,
    Down,
    Left,
    Up,
    Right,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinchDirection {
    Expanding,
    Contracting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Swipe(SwipeDirection),
    Pinch(PinchDirection),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    Horizontal,
    Vertical,
}

impl Motion {
    fn is_swipe(self) -> bool { matches!(self, Motion::Swipe(_)) }
    fn axis(self) -> Option<Axis> {
        match self {
            Motion::Swipe(SwipeDirection::Left | SwipeDirection::Right) => Some(Axis::Horizontal),
            Motion::Swipe(SwipeDirection::Up | SwipeDirection::Down) => Some(Axis::Vertical),
            _ => None,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Started,
    Progress,
    Triggered,
    Cancelled,
}

/// Something to tell a gesture.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    /// The number it was registered with.
    pub gesture: usize,
    pub kind: Kind,
    /// 1 is far enough. A pinch goes on counting.
    pub progress: f64,
    /// How far a swipe has moved.
    pub delta: (f64, f64),
}

/// How far to swipe, in logical pixels.
const SWIPE_DISTANCE: f64 = 200.0;
/// How much larger or smaller to pinch.
const PINCH_SCALE: f64 = 0.2;
/// How far fingers can wander before it is clear whether they swipe sideways or up and down.
const UNDECIDED: f64 = 5.0;

pub fn swipe_progress(direction: SwipeDirection, (x, y): (f64, f64)) -> f64 {
    let distance = if Motion::Swipe(direction).axis() == Some(Axis::Horizontal) { x } else { y };
    (distance.abs() / SWIPE_DISTANCE).min(1.0)
}

pub fn pinch_progress(scale: f64) -> f64 { (scale - 1.0).abs() / PINCH_SCALE }

#[derive(Debug)]
struct Gesture {
    id: usize,
    fingers: u32,
    motion: Motion,
    active: bool,
}

/// Finds out which of the registered gestures the fingers are making.
///
/// When fingers go down, every gesture with that many fingers starts. As they move, those that go another way are
/// cancelled, and started again if the fingers turn around.
#[derive(Debug)]
pub struct Recognizer {
    gestures: Vec<Gesture>,
    fingers: u32,
    delta: (f64, f64),
    scale: f64,
    /// Once this is decided, a sideways swipe can't become one up or down.
    axis: Option<Axis>,
    events: Vec<Event>,
}

impl Default for Recognizer {
    fn default() -> Self { Recognizer { gestures: vec![], fingers: 0, delta: (0.0, 0.0), scale: 1.0, axis: None, events: vec![] } }
}

impl Recognizer {
    pub fn register(&mut self, id: usize, fingers: u32, motion: Motion) { self.gestures.push(Gesture { id, fingers, motion, active: false }); }

    /// Returns whether the gesture was going on.
    pub fn unregister(&mut self, id: usize) -> bool {
        let active = self.gestures.iter().any(|g| g.id == id && g.active);
        self.gestures.retain(|g| g.id != id);
        active
    }

    fn is_active(&self) -> bool { self.gestures.iter().any(|g| g.active) }

    fn tell(events: &mut Vec<Event>, gesture: &Gesture, kind: Kind) { events.push(Event { gesture: gesture.id, kind, progress: 0.0, delta: (0.0, 0.0) }); }

    /// Starts all swipes or all pinches that are possible, unless something is going on already.
    fn start(&mut self, fingers: u32, swipe: bool) {
        if self.is_active() {
            return;
        }
        self.fingers = fingers;
        for gesture in &mut self.gestures {
            let on_axis = self.axis.is_none() || gesture.motion.axis().is_none() || gesture.motion.axis() == self.axis;
            if gesture.fingers == fingers && gesture.motion.is_swipe() == swipe && on_axis {
                gesture.active = true;
                Self::tell(&mut self.events, gesture, Kind::Started);
            }
        }
    }

    /// Cancels what goes another way. If that was everything, looks once more for something that fits.
    fn narrow_down(&mut self, motion: Motion) {
        for _ in 0..2 {
            self.start(self.fingers, motion.is_swipe());
            for gesture in self.gestures.iter_mut().filter(|g| g.active && g.motion.is_swipe() == motion.is_swipe() && g.motion != motion) {
                gesture.active = false;
                Self::tell(&mut self.events, gesture, Kind::Cancelled);
            }
        }
    }

    fn report(&mut self, motion: Motion, progress: f64) {
        let delta = self.delta;
        let going_on = self.gestures.iter().filter(|g| g.active && g.motion == motion);
        self.events.extend(going_on.map(|g| Event { gesture: g.id, kind: Kind::Progress, progress, delta }));
    }

    /// Ends what is going on, as far as `outcome` has something to say about it.
    fn finish(&mut self, outcome: impl Fn(Motion) -> Option<Kind>) -> &[Event] {
        for gesture in self.gestures.iter_mut().filter(|g| g.active) {
            if let Some(kind) = outcome(gesture.motion) {
                gesture.active = false;
                Self::tell(&mut self.events, gesture, kind);
            }
        }
        // With two touchpads, a swipe can go on while a pinch ends.
        if !self.is_active() {
            (self.fingers, self.delta, self.scale, self.axis) = (0, (0.0, 0.0), 1.0, None);
        }
        &self.events
    }

    pub fn start_swipe(&mut self, fingers: u32) -> &[Event] {
        self.events.clear();
        self.start(fingers, true);
        &self.events
    }

    pub fn update_swipe(&mut self, (x, y): (f64, f64)) -> &[Event] {
        self.events.clear();
        self.delta.0 += x;
        self.delta.1 += y;
        let (x, y) = self.delta;
        let axis = self.axis.unwrap_or(if x.abs() >= y.abs() { Axis::Horizontal } else { Axis::Vertical });
        if x.abs() >= UNDECIDED || y.abs() >= UNDECIDED {
            self.axis = Some(axis);
        }
        let direction = match axis {
            Axis::Horizontal if x < 0.0 => SwipeDirection::Left,
            Axis::Horizontal => SwipeDirection::Right,
            Axis::Vertical if y < 0.0 => SwipeDirection::Up,
            Axis::Vertical => SwipeDirection::Down,
        };
        self.narrow_down(Motion::Swipe(direction));
        self.report(Motion::Swipe(direction), swipe_progress(direction, self.delta));
        &self.events
    }

    pub fn end_swipe(&mut self) -> &[Event] {
        self.events.clear();
        let delta = self.delta;
        self.finish(|motion| match motion {
            Motion::Swipe(direction) => Some(if swipe_progress(direction, delta) >= 1.0 { Kind::Triggered } else { Kind::Cancelled }),
            Motion::Pinch(_) => None,
        })
    }

    pub fn start_pinch(&mut self, fingers: u32) -> &[Event] {
        self.events.clear();
        self.start(fingers, false);
        &self.events
    }

    /// `scale` is how far the fingers are apart, compared to the start.
    pub fn update_pinch(&mut self, scale: f64) -> &[Event] {
        self.events.clear();
        self.scale = scale;
        let motion = Motion::Pinch(if scale < 1.0 { PinchDirection::Contracting } else { PinchDirection::Expanding });
        self.narrow_down(motion);
        self.report(motion, pinch_progress(scale));
        &self.events
    }

    pub fn end_pinch(&mut self) -> &[Event] {
        self.events.clear();
        let outcome = if pinch_progress(self.scale) >= 1.0 { Kind::Triggered } else { Kind::Cancelled };
        self.finish(|motion| (!motion.is_swipe()).then_some(outcome))
    }

    pub fn cancel(&mut self) -> &[Event] {
        self.events.clear();
        self.finish(|_| Some(Kind::Cancelled))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Kind::*;

    const UP: usize = 1;
    const DOWN: usize = 2;
    const RIGHT: usize = 3;
    const EXPAND: usize = 4;
    const CONTRACT: usize = 5;

    fn recognizer() -> Recognizer {
        let mut r = Recognizer::default();
        r.register(UP, 4, Motion::Swipe(SwipeDirection::Up));
        r.register(DOWN, 4, Motion::Swipe(SwipeDirection::Down));
        r.register(RIGHT, 4, Motion::Swipe(SwipeDirection::Right));
        r.register(EXPAND, 4, Motion::Pinch(PinchDirection::Expanding));
        r.register(CONTRACT, 4, Motion::Pinch(PinchDirection::Contracting));
        r.register(6, 3, Motion::Swipe(SwipeDirection::Up));
        r
    }

    fn seen(events: &[Event]) -> Vec<(usize, Kind)> { events.iter().map(|e| (e.gesture, e.kind)).collect() }

    #[test]
    fn a_swipe_up() {
        let mut r = recognizer();
        assert_eq!(seen(r.start_swipe(4)), [(UP, Started), (DOWN, Started), (RIGHT, Started)]);
        let events = r.update_swipe((1.0, -50.0)).to_vec();
        assert_eq!(seen(&events), [(DOWN, Cancelled), (RIGHT, Cancelled), (UP, Progress)]);
        assert_eq!((events[2].progress, events[2].delta), (0.25, (1.0, -50.0)));
        assert_eq!(r.update_swipe((0.0, -500.0))[0].progress, 1.0);
        assert_eq!(seen(r.end_swipe()), [(UP, Triggered)]);
        assert_eq!(seen(r.end_swipe()), []);
    }

    #[test]
    fn turning_around_starts_the_other_direction() {
        let mut r = recognizer();
        r.start_swipe(4);
        r.update_swipe((0.0, -20.0));
        // The axis is decided by now, so nothing goes right anymore, no matter how far.
        let events = seen(r.update_swipe((500.0, 60.0)));
        assert_eq!(events, [(UP, Cancelled), (UP, Started), (DOWN, Started), (UP, Cancelled), (DOWN, Progress)]);
        assert_eq!(seen(r.end_swipe()), [(DOWN, Cancelled)]);
    }

    #[test]
    fn too_short_or_cancelled() {
        let mut r = recognizer();
        r.start_swipe(4);
        r.update_swipe((199.0, 0.0));
        assert_eq!(seen(r.end_swipe()), [(RIGHT, Cancelled)]);
        r.start_pinch(4);
        r.update_pinch(1.5);
        assert_eq!(seen(r.cancel()), [(EXPAND, Cancelled)]);
        // Nothing is left over from before. KWin triggers all pinches here if a swipe was cancelled before.
        r.start_pinch(4);
        assert_eq!(seen(r.end_pinch()), [(EXPAND, Cancelled), (CONTRACT, Cancelled)]);
    }

    #[test]
    fn pinching() {
        let mut r = recognizer();
        r.start_pinch(4);
        assert_eq!(seen(r.update_pinch(0.9)), [(EXPAND, Cancelled), (CONTRACT, Progress)]);
        assert!((r.update_pinch(0.5)[0].progress - 2.5).abs() < 1e-9);
        assert_eq!(seen(r.end_pinch()), [(CONTRACT, Triggered)]);
    }

    #[test]
    fn one_thing_at_a_time() {
        let mut r = recognizer();
        r.start_swipe(3);
        r.update_swipe((0.0, -150.0));
        assert_eq!(seen(r.start_pinch(4)), []);
        assert_eq!(seen(r.update_pinch(1.5)), []);
        assert_eq!(seen(r.end_pinch()), []);
        assert_eq!(r.update_swipe((0.0, -20.0))[0].delta, (0.0, -170.0));
        assert!(r.unregister(6));
        assert!(!r.unregister(6));
        assert_eq!(r.start_pinch(4).len(), 2);
    }
}
