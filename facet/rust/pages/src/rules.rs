// SPDX-FileCopyrightText: 2004 Lubos Lunak <l.lunak@kde.org>
// SPDX-FileCopyrightText: 2020 Ismael Asensio <isma.af@gmail.com>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The page for window rules: what a rule can say, and in which words. What it means is in `facet_policy::rules`, so the
//! page and the window manager can't disagree.

use crate::{Choice, How, Words, plain};
use facet_policy::layers::Layer;
use facet_policy::rules::{FORCING, NAMES, ONLY_FORCED, kind_bit, strength::*};
use std::ffi::CStr;

/// What can be said about how a property counts. The numbers are those of `RulePolicy::Type`.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    Nothing,
    /// How a text of the window has to look
    Text,
    /// Whether it matters
    Match,
    /// How strongly the rule wants something
    Set,
    /// The same for what can only be forced
    Force,
}

impl Policy {
    pub fn new(number: u32) -> Policy { [Policy::Text, Policy::Match, Policy::Set, Policy::Force].into_iter().find(|policy| *policy as u32 == number).unwrap_or(Policy::Nothing) }
}

/// What kind of value a property has. The numbers are those of `RuleItem::Type`.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Switch = 1,
    Text,
    Number,
    OneOf,
    /// Kinds of windows, one bit for each
    Windows,
    Percent,
    Point,
    Size,
    Shortcut,
    SomeOf,
}

/// Always there, also if nobody has asked for it
pub const ALWAYS: u32 = 1;
/// Can lead to a warning
pub const WARNS: u32 = 1 << 2;
/// Is a part of the rule's name if it has none
pub const NAMING: u32 = 1 << 3;
/// Only there to fill in something else
pub const HELPS: u32 = 1 << 4;

/// Things to choose from that are always the same
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Nothing,
    Windows,
    Placements,
    Focus,
    Layers,
    Frames,
}

impl List {
    pub fn new(number: u32) -> List {
        [List::Windows, List::Placements, List::Focus, List::Layers, List::Frames].into_iter().find(|list| *list as u32 == number).unwrap_or(List::Nothing)
    }
}

/// One line of the page.
#[derive(Clone, Copy, Debug)]
pub struct Property {
    /// As in the settings file
    pub key: &'static CStr,
    pub kind: Kind,
    pub name: &'static CStr,
    pub section: &'static CStr,
    pub icon: &'static CStr,
    pub tip: Option<Words>,
    pub flags: u32,
    pub list: List,
    /// How a property is compared with the window. What a rule decides has a strength instead.
    asks: Policy,
    /// What the window manager calls it when somebody points at a window
    pub told: Option<&'static CStr>,
}

impl Property {
    const fn new(section: &'static CStr, key: &'static CStr, kind: Kind, name: &'static CStr, icon: &'static CStr) -> Property {
        Property { key, kind, name, section, icon, tip: None, flags: 0, list: List::Nothing, asks: Policy::Nothing, told: None }
    }
    const fn asks(self, asks: Policy) -> Property { Property { asks, ..self } }
    const fn is(self, flags: u32) -> Property { Property { flags, ..self } }
    const fn from(self, list: List) -> Property { Property { list, ..self } }
    const fn told(self, told: &'static CStr) -> Property { Property { told: Some(told), ..self } }
    const fn tip(self, text: &'static CStr) -> Property { Property { tip: Some(Words { context: Some(TIP), text, rich: true }), ..self } }
    const fn plain_tip(self, text: &'static CStr) -> Property { Property { tip: Some(Words { context: Some(TIP), text, rich: false }), ..self } }

    pub fn policy(&self) -> Policy {
        match NAMES.iter().position(|name| *name == self.key) {
            Some(subject) if subject < ONLY_FORCED => Policy::Force,
            Some(_) => Policy::Set,
            None => self.asks,
        }
    }
}

const TIP: &CStr = c"@info:tooltip";
const FITS: &CStr = c"Window matching";
const PLACE: &CStr = c"Size & Position";
const ORDER: &CStr = c"Arrangement & Access";
const LOOKS: &CStr = c"Appearance & Fixes";

use Kind::*;
use Property as P;

pub const PROPERTIES: [Property; 44] = [
    P::new(FITS, c"description", Text, c"Description", c"entry-edit").is(ALWAYS | NAMING),
    P::new(FITS, c"wmclass", Text, c"Window class (application)", c"window").asks(Policy::Text).is(ALWAYS | NAMING | WARNS),
    P::new(FITS, c"wmclasscomplete", Switch, c"Match whole window class", c"window").is(ALWAYS),
    // Holds the class with the name before it once somebody has pointed at a window.
    P::new(FITS, c"wmclasshelper", Text, c"Whole window class", c"window").is(HELPS),
    P::new(FITS, c"types", Windows, c"Window types", c"window-duplicate").is(ALWAYS | WARNS).from(List::Windows),
    P::new(FITS, c"windowrole", Text, c"Window role", c"dialog-object-properties").asks(Policy::Text).told(c"role"),
    P::new(FITS, c"title", Text, c"Window title", c"edit-comment").asks(Policy::Text).is(NAMING).told(c"caption"),
    P::new(FITS, c"clientmachine", Text, c"Machine (hostname)", c"computer").asks(Policy::Text).told(c"clientMachine"),
    P::new(FITS, c"tag", Text, c"Window tag", c"edit-comment").asks(Policy::Text).is(NAMING),
    P::new(FITS, c"hastransientparent", Switch, c"Has parent window", c"window-duplicate").asks(Policy::Match).told(c"hasTransientParent"),
    P::new(PLACE, c"position", Point, c"Position", c"transform-move").is(WARNS),
    P::new(PLACE, c"size", Size, c"Size", c"transform-scale").is(WARNS),
    P::new(PLACE, c"maximizehoriz", Switch, c"Maximized horizontally", c"resizecol").told(c"maximizeHorizontal"),
    P::new(PLACE, c"maximizevert", Switch, c"Maximized vertically", c"resizerow").told(c"maximizeVertical"),
    P::new(PLACE, c"desktops", SomeOf, c"Virtual desktops", c"virtual-desktops").told(c"desktops"),
    P::new(PLACE, c"activity", SomeOf, c"Activities", c"activities"),
    P::new(PLACE, c"screen", Number, c"Screen", c"osd-shutd-screen"),
    P::new(PLACE, c"fullscreen", Switch, c"Fullscreen", c"view-fullscreen").told(c"fullscreen"),
    P::new(PLACE, c"minimize", Switch, c"Minimized", c"window-minimize").told(c"minimized"),
    P::new(PLACE, c"placement", OneOf, c"Initial placement", c"region").is(WARNS).from(List::Placements),
    P::new(PLACE, c"ignoregeometry", Switch, c"Ignore requested geometry", c"view-time-schedule-baselined-remove").is(WARNS).tip(
        c"Some applications can set their own geometry, overriding the window manager preferences. \
          Setting this property overrides their placement requests.\
          <nl/><nl/>\
          This affects <interface>Size</interface> and <interface>Position</interface> \
          but not <interface>Maximized</interface> or <interface>Fullscreen</interface> states.\
          <nl/><nl/>\
          Note that the position can also be used to map to a different <interface>Screen</interface>",
    ),
    P::new(PLACE, c"minsize", Size, c"Minimum Size", c"transform-scale"),
    P::new(PLACE, c"maxsize", Size, c"Maximum Size", c"transform-scale"),
    P::new(ORDER, c"above", Switch, c"Keep above other windows", c"window-keep-above").told(c"keepAbove"),
    P::new(ORDER, c"below", Switch, c"Keep below other windows", c"window-keep-below").told(c"keepBelow"),
    P::new(ORDER, c"skiptaskbar", Switch, c"Skip taskbar", c"kt-show-statusbar")
        .told(c"skipTaskbar")
        .plain_tip(c"Controls whether or not the window appears in the Task Manager."),
    P::new(ORDER, c"skippager", Switch, c"Skip pager", c"org.kde.plasma.pager")
        .told(c"skipPager")
        .plain_tip(c"Controls whether or not the window appears in the Virtual Desktop manager."),
    P::new(ORDER, c"skipswitcher", Switch, c"Skip switcher", c"preferences-system-windows-effect-flipswitch")
        .told(c"skipSwitcher")
        .tip(c"Controls whether or not the window appears in the <shortcut>Alt+Tab</shortcut> window list."),
    P::new(ORDER, c"shortcut", Shortcut, c"Shortcut", c"configure-shortcuts"),
    P::new(LOOKS, c"decorationpolicy", OneOf, c"Window manager draws titlebar, frame, and shadows", c"dialog-cancel")
        .from(List::Frames)
        .told(c"decorationPolicy"),
    P::new(LOOKS, c"decocolor", OneOf, c"Titlebar color scheme", c"preferences-desktop-theme"),
    P::new(LOOKS, c"opacityactive", Percent, c"Active opacity", c"edit-opacity").is(WARNS),
    P::new(LOOKS, c"opacityinactive", Percent, c"Inactive opacity", c"edit-opacity").is(WARNS),
    P::new(LOOKS, c"fsplevel", OneOf, c"Focus stealing prevention", c"preferences-system-windows-effect-glide").from(List::Focus).tip(
        c"KWin tries to prevent windows that were opened without direct user action from raising \
          themselves and taking focus while you're currently interacting with another window. This \
          property can be used to change the level of focus stealing prevention applied to \
          individual windows and apps.\
          <nl/><nl/>\
          Here's what will happen to a window opened without your direct action at each level of \
          focus stealing prevention:\
          <nl/>\
          <list>\
          <item><emphasis strong='true'>None:</emphasis> The window will be raised and focused.</item>\
          <item><emphasis strong='true'>Low:</emphasis> Focus stealing prevention will be applied, \
          but in the case of a situation KWin considers ambiguous, the window will be raised and \
          focused.</item>\
          <item><emphasis strong='true'>Normal:</emphasis> Focus stealing prevention will be \
          applied, but  in the case of a situation KWin considers ambiguous, the window will \
          <emphasis>not</emphasis> be raised and focused.</item>\
          <item><emphasis strong='true'>High:</emphasis> The window will only be raised and focused \
          if it belongs to the same app as the currently-focused window.</item>\
          <item><emphasis strong='true'>Extreme:</emphasis> The window will never be raised and \
          focused.</item>\
          </list>",
    ),
    P::new(LOOKS, c"fpplevel", OneOf, c"Focus protection", c"preferences-system-windows-effect-minimize").from(List::Focus).tip(
        c"This property controls the focus protection level of the currently active \
          window. It is used to override the focus stealing prevention applied to new windows that \
          are opened without your direct action.\
          <nl/><nl/>\
          Here's what happens to new windows that are opened without your direct action at each \
          level of focus protection while the window with this property applied to it has focus:\
          <nl/>\
          <list>\
          <item><emphasis strong='true'>None</emphasis>: Newly-opened windows always raise \
          themselves and take focus.</item>\
          <item><emphasis strong='true'>Low:</emphasis> Focus stealing prevention will be applied \
          to the newly-opened window, but in the case of a situation KWin considers ambiguous, the \
          window will be raised and focused.</item>\
          <item><emphasis strong='true'>Normal:</emphasis> Focus stealing prevention will be applied \
          to the newly-opened window, but in the case of a situation KWin considers ambiguous, the \
          window will <emphasis>not</emphasis> be raised and focused.</item>\
          <item><emphasis strong='true'>High:</emphasis> Newly-opened windows will only raise \
          themselves and take focus if they belongs to the same app as the currently-focused \
          window.</item>\
          <item><emphasis strong='true'>Extreme:</emphasis> Newly-opened windows never raise \
          themselves and take focus.</item>\
          </list>",
    ),
    P { tip: Some(plain(c"Controls whether or not the window becomes focused when clicked.")), ..P::new(LOOKS, c"acceptfocus", Switch, c"Accept focus", c"preferences-desktop-cursors") },
    P::new(LOOKS, c"disableglobalshortcuts", Switch, c"Ignore global shortcuts", c"input-keyboard-virtual-off").tip(
        c"Use this property to prevent global keyboard shortcuts from working while \
          the window is focused. This can be useful for apps like emulators or virtual \
          machines that handle some of the same shortcuts themselves.\
          <nl/><nl/>\
          Note that you won't be able to <shortcut>Alt+Tab</shortcut> out of the window \
          or use any other global shortcuts such as <shortcut>Alt+Space</shortcut> to \
          activate KRunner.",
    ),
    P::new(LOOKS, c"closeable", Switch, c"Closeable", c"dialog-close"),
    P::new(LOOKS, c"desktopfile", Text, c"Desktop file name", c"application-x-desktop").told(c"desktopFile"),
    P::new(LOOKS, c"layer", OneOf, c"Layer", c"view-sort").from(List::Layers).told(c"layer"),
    P::new(LOOKS, c"adaptivesync", Switch, c"Adaptive sync", c"monitor-symbolic"),
    P::new(LOOKS, c"tearing", Switch, c"Allow tearing", c"monitor-symbolic"),
    P::new(LOOKS, c"excludefromcapture", Switch, c"Hide from screenshots and screen recordings", c"view-private").told(c"excludeFromCapture"),
    // X11 programs are on one desktop or on all of them. Takes the place of "desktops" there.
    P::new(PLACE, c"desktops", OneOf, c"Virtual desktop", c"virtual-desktops").told(c"desktops"),
];
/// Where the ones for X11 begin
const ORDINARY: usize = PROPERTIES.len() - 1;

pub fn property(number: usize, x11: bool) -> Option<&'static Property> {
    let property = PROPERTIES[..ORDINARY].get(number)?;
    Some(PROPERTIES[ORDINARY..].iter().find(|other| x11 && other.key == property.key).unwrap_or(property))
}

const fn text_how(value: i32, text: &'static CStr) -> Choice { Choice { name: Words { context: Some(c"@item:inlistbox"), text, rich: false }, ..Choice::new(value, text) } }

/// How strongly a rule can want something. The last three are all there is for what can only be forced.
const STRENGTHS: [Choice; 6] = [
    Choice::new(APPLY, c"Apply initially").tip(
        c"The window property will be only set to the given value after the window is created.\
          \nNo further changes will be affected.",
    ),
    Choice::new(NOW, c"Apply now").tip(
        c"The window property will be set to the given value immediately and will not be affected later\
          \n(this action will be deleted afterwards).",
    ),
    Choice::new(REMEMBER, c"Remember").tip(
        c"The value of the window property will be remembered and, every time the window \
          is created, the last remembered value will be applied.",
    ),
    Choice::new(LEAVE, c"Do not affect").tip(
        c"The window property will not be affected and therefore the default handling for it will be used.\
          \nSpecifying this will block more generic window settings from taking effect.",
    ),
    Choice::new(FORCE, c"Force").tip(c"The window property will be always forced to the given value."),
    Choice::new(FORCE_FOR_NOW, c"Force temporarily").tip(
        c"The window property will be forced to the given value until it is hidden\
          \n(this action will be deleted after the window is hidden).",
    ),
];

/// What one can choose about how a property counts.
pub fn policies(policy: Policy) -> Vec<Choice> {
    let matches = || vec![text_how(0, c"Unimportant"), text_how(1, c"Exact match"), text_how(2, c"Substring match"), text_how(3, c"Regular expression")];
    match policy {
        Policy::Nothing => vec![],
        Policy::Text => matches(),
        Policy::Match => {
            let noun = Words { context: Some(c"@item:inlistbox This is a noun"), text: c"Match", rich: false };
            vec![matches()[0], Choice { name: noun, ..Choice::new(1, c"Match") }]
        }
        Policy::Set => STRENGTHS.to_vec(),
        Policy::Force => FORCING.iter().filter_map(|strength| STRENGTHS.iter().find(|choice| choice.value == *strength)).copied().collect(),
    }
}

/// What the settings file means by a policy: one that this property can't have counts as none, as it does for the window
/// manager.
pub fn meant(policy: Policy, saved: i32) -> i32 { if policies(policy).iter().any(|choice| choice.value == saved) { saved } else { UNUSED } }

const fn window(kind: i32, name: &'static CStr, icon: &'static CStr) -> Choice { Choice::new(1 << kind, name).icon(icon) }
const fn frame(value: i32, context: &'static CStr, text: &'static CStr) -> Choice {
    Choice { name: Words { context: Some(context), text, rich: false }, ..Choice::new(value, text) }
}

const WINDOWS: [Choice; 11] = [
    Choice { how: How::All, ..Choice::new(0, c"All window types") },
    window(0, c"Normal window", c"window"),
    window(5, c"Dialog window", c"window-duplicate"),
    window(8, c"Utility window", c"dialog-object-properties"),
    window(2, c"Dock (panel)", c"value-decrease"),
    window(3, c"Toolbar", c"tools"),
    window(4, c"Torn-off menu", c"overflow-menu-left"),
    window(9, c"Splash screen", c"embosstool"),
    window(1, c"Desktop", c"desktop"),
    window(7, c"Standalone menubar", c"application-menu"),
    window(16, c"On-screen display", c"osd-duplicate"),
];

/// The numbers are those of `PlacementPolicy`.
const PLACEMENTS: [Choice; 9] = [
    Choice::new(1, c"Default"),
    Choice::new(0, c"No placement"),
    Choice::new(4, c"Minimal overlapping"),
    Choice::new(9, c"Maximized"),
    Choice::new(5, c"Centered"),
    Choice::new(3, c"Random"),
    Choice::new(6, c"In top-left corner"),
    Choice::new(7, c"Under mouse"),
    Choice::new(8, c"On main window"),
];

const FOCUS: [Choice; 5] = [Choice::new(0, c"None"), Choice::new(1, c"Low"), Choice::new(2, c"Normal"), Choice::new(3, c"High"), Choice::new(4, c"Extreme")];

const LAYERS: [Choice; 10] = [
    Choice::new(Layer::Desktop as i32, c"Desktop"),
    Choice::new(Layer::Below as i32, c"Below"),
    Choice::new(Layer::Normal as i32, c"Normal"),
    Choice::new(Layer::Above as i32, c"Above"),
    Choice::new(Layer::Notification as i32, c"Notification"),
    Choice::new(Layer::Active as i32, c"Fullscreen"),
    Choice::new(Layer::Popup as i32, c"Popup"),
    Choice::new(Layer::CriticalNotification as i32, c"Critical notification"),
    Choice::new(Layer::OnScreenDisplay as i32, c"On-screen display"),
    Choice::new(Layer::Overlay as i32, c"Overlay"),
];

/// Who draws a window's frame. The numbers are those of `DecorationPolicy`.
const FRAMES: [Choice; 4] = [
    frame(0, c"Never draw a server side decoration", c"Never"),
    frame(1, c"Draw a server side decoration if the application asks for it", c"If the application asks"),
    frame(2, c"Always draw a server side decoration", c"Always"),
    frame(3, c"Always draw a server side drop shadow", c"Only shadow"),
];

pub fn choices(list: List) -> &'static [Choice] {
    match list {
        List::Nothing => &[],
        List::Windows => &WINDOWS,
        List::Placements => &PLACEMENTS,
        List::Focus => &FOCUS,
        List::Layers => &LAYERS,
        List::Frames => &FRAMES,
    }
}

/// The kinds of windows of a rule once somebody has picked these on the page. None is as good as all. The page doesn't offer
/// every kind, and those that it doesn't know stay in the rule.
pub fn kinds(picked: u32, offered: u32, before: u32) -> u32 {
    let unknown = |kinds: u32| if kinds == u32::MAX { 0 } else { kinds & !offered };
    // The same as it was. Everything on the page isn't every kind that there is, so that must not become all.
    if unknown(before) != 0 && (picked ^ before) & offered == 0 {
        return before;
    }
    let kinds = picked & offered | unknown(picked) | unknown(before);
    if picked & offered == offered || kinds == 0 { u32::MAX } else { kinds }
}

/// What a property is set to, as far as it matters here. Texts and places count as 0.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    pub enabled: bool,
    pub policy: i32,
    pub value: i64,
}

/// The rule can be for windows of all programs.
pub const FOR_ALL: u32 = 1;
/// Programs can undo what the rule says about the place.
pub const FOR_A_MOMENT: u32 = 2;
/// The window is hard to see.
pub const FAINT: u32 = 4;

/// What to warn about, from the properties in their order.
pub fn warnings(states: &[State]) -> u32 {
    let state = |key: &CStr| PROPERTIES.iter().position(|property| property.key == key).and_then(|number| states.get(number)).copied().unwrap_or_default();
    // Those with a policy from the list
    let has = |key, policies: &[i32]| Some(state(key)).filter(|state| state.enabled && policies.contains(&state.policy));

    let class = state(c"wmclass");
    let types = state(c"types");
    let kinds = types.value as u32;
    let for_all = (!class.enabled || class.policy == 0) && (!types.enabled || kinds == 0 || kinds == u32::MAX || kinds | kind_bit(6) == 0x3ff);

    let ignored = has(c"ignoregeometry", &[FORCE]).is_some_and(|state| state.value != 0);
    let placed = has(c"position", &[APPLY, REMEMBER]).or(has(c"size", &[APPLY, REMEMBER])).or(has(c"placement", &[FORCE])).is_some();

    // The policy of the active windows' opacity counts for the others, too.
    let active = state(c"opacityactive");
    let counts = active.policy != UNUSED && active.policy != LEAVE;
    let faint = |state: State| state.enabled && counts && (state.value as i32) < 25;
    let faint = faint(active) || faint(state(c"opacityinactive"));

    let warn = |when, what| if when { what } else { 0 };
    warn(for_all, FOR_ALL) | warn(!ignored && placed, FOR_A_MOMENT) | warn(faint, FAINT)
}

/// How well a rule describes a window. The numbers say how texts are compared, as in `Rules::StringMatch`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Candidate {
    pub fits: bool,
    /// The class counts together with the name.
    pub whole: bool,
    pub class: i32,
    pub role: i32,
    pub title: i32,
    pub tag: i32,
    pub kinds: u32,
    /// Whether it matters if there is a parent
    pub parent: i32,
    pub has_parent: bool,
}

impl Candidate {
    /// `None` if it is about too many windows.
    fn score(&self, whole_program: bool, has_parent: bool) -> Option<i32> {
        const EXACTLY: i32 = 1;
        if !self.fits || self.class != EXACTLY {
            return None;
        }
        let class = i32::from(self.whole);
        if whole_program {
            return Some(class + if self.kinds == u32::MAX { 2 } else { 0 });
        }
        // Somebody who wants rules for a window with a parent doesn't want those for one without.
        if self.parent != 0 && self.has_parent != has_parent {
            return None;
        }
        let points = |how, exactly| if how == EXACTLY { exactly } else { i32::from(how != 0) };
        let special = class + points(self.role, 5) + points(self.title, 3) + points(self.tag, 3) + if self.parent != 0 { 3 } else { 0 };
        let one_kind = self.kinds != u32::MAX && (self.kinds & i32::MAX as u32).count_ones() == 1;
        (special > 0).then_some(special + if one_kind { 2 } else { 0 })
    }
}

/// The rule that is meant when somebody wants to change what holds for a window, or for all windows of its program. Of equal
/// ones, the first.
pub fn best(rules: &[Candidate], whole_program: bool, has_parent: bool) -> Option<usize> {
    let scores = rules.iter().enumerate().filter_map(|(number, rule)| Some((rule.score(whole_program, has_parent)?, number)));
    scores.filter(|(score, _)| *score > 0).max_by_key(|(score, number)| (*score, std::cmp::Reverse(*number))).map(|(_, number)| number)
}

/// What a new rule looks at, so that it finds a window again.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fresh {
    pub kinds: u32,
    /// The class with the name before it. Both are the same unless somebody gave the program another name.
    pub whole: bool,
    pub role: bool,
    /// Better than nothing if the window has no role
    pub title: bool,
}

pub fn fresh(name: &[u16], class: &[u16], role: &[u16], kind: i32, whole_program: bool) -> Fresh {
    let whole = name != class;
    if whole_program {
        return Fresh { kinds: u32::MAX, whole, role: false, title: false };
    }
    // Qt says this if a program has set no role.
    let role = !["", "unknown", "unnamed"].iter().any(|none| none.encode_utf16().eq(role.iter().copied()));
    Fresh { kinds: kind_bit(kind), whole, role, title: !role && !whole }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_truth() {
        // Whatever the window manager can decide is on the page once, with a value to choose, and nothing else has a strength.
        for (subject, name) in NAMES.iter().enumerate() {
            let found: Vec<_> = PROPERTIES[..ORDINARY].iter().filter(|property| property.key == *name).collect();
            assert_eq!(found.len(), 1, "{name:?}");
            assert_eq!(found[0].policy() == Policy::Force, subject < ONLY_FORCED, "{name:?}");
        }
        for property in PROPERTIES {
            assert_eq!(matches!(property.policy(), Policy::Set | Policy::Force), NAMES.contains(&property.key), "{property:?}");
        }
        let layers: Vec<i32> = choices(List::Layers).iter().map(|layer| layer.value).collect();
        assert_eq!(layers, (0..=9).collect::<Vec<_>>());
        let kinds: Vec<u32> = (0..=18).map(kind_bit).collect();
        assert!(choices(List::Windows)[1..].iter().all(|kind| kinds.contains(&(kind.value as u32))));
    }

    #[test]
    fn what_a_policy_means() {
        for saved in -2..300 {
            let (mut forced, mut set) = ([saved; facet_policy::rules::SUBJECTS], [saved.clamp(0, 6); facet_policy::rules::SUBJECTS]);
            facet_policy::rules::tidy(&mut forced, false, false);
            facet_policy::rules::tidy(&mut set, false, false);
            assert_eq!(meant(Policy::Force, saved), forced[0], "{saved}");
            assert_eq!(meant(Policy::Set, saved.clamp(0, 6)), set[ONLY_FORCED], "{saved}");
        }
        let strengths = |policy| policies(policy).iter().map(|choice| choice.value).collect::<Vec<_>>();
        assert_eq!(strengths(Policy::Set), [APPLY, NOW, REMEMBER, LEAVE, FORCE, FORCE_FOR_NOW]);
        assert_eq!(strengths(Policy::Force), [FORCE, FORCE_FOR_NOW, LEAVE]);
        assert_eq!(strengths(Policy::Text), [0, 1, 2, 3]);
        assert_eq!(strengths(Policy::Match), [0, 1]);
        assert_eq!(meant(Policy::Nothing, 3), 0);
    }

    #[test]
    fn x11_programs_have_one_desktop() {
        let desktops = |x11| (0..).map_while(|number| property(number, x11)).find(|property| property.key == c"desktops").unwrap().kind;
        assert_eq!((desktops(false), desktops(true)), (SomeOf, OneOf));
        assert_eq!((0..).map_while(|number| property(number, true)).count(), ORDINARY);
        assert!(property(usize::MAX, true).is_none());
    }

    #[test]
    fn picked_kinds() {
        const OFFERED: u32 = 0b1_0000_1111;
        assert_eq!(kinds(0b101, OFFERED, u32::MAX), 0b101);
        assert_eq!(kinds(OFFERED, OFFERED, 1), u32::MAX);
        assert_eq!(kinds(0, OFFERED, 1), u32::MAX);
        assert_eq!(kinds(u32::MAX, OFFERED, 1 << 13), u32::MAX);
        // Notifications aren't on the page, but the rule is still for them.
        assert_eq!(kinds(1, OFFERED, 1 << 13), 1 << 13 | 1);
        assert_eq!(kinds(0, OFFERED, 1 << 13 | 1), 1 << 13);
        assert_eq!(kinds(1 << 13, OFFERED, u32::MAX), 1 << 13);
        assert_eq!(kinds(0, 0, 0), u32::MAX);
        // Everything on the page and one more, but not all
        assert_eq!(kinds(OFFERED, OFFERED, 1 << 13 | OFFERED), 1 << 13 | OFFERED);
        assert_eq!(kinds(OFFERED, OFFERED, 1 << 13 | 1), u32::MAX);
    }

    fn states(set: &[(&CStr, i32, i64)]) -> Vec<State> {
        let state = |property: &Property| set.iter().find(|(key, ..)| *key == property.key).map_or(State::default(), |(_, policy, value)| State { enabled: true, policy: *policy, value: *value });
        PROPERTIES[..ORDINARY].iter().map(state).collect()
    }

    #[test]
    fn warned() {
        const CLASS: (&CStr, i32, i64) = (c"wmclass", 1, 0);
        let warned = |others: &[(&CStr, i32, i64)]| warnings(&states(&[&[CLASS], others].concat()));
        assert_eq!(warnings(&[]), FOR_ALL);
        // The page only fills in the ones that say so.
        for key in [c"wmclass", c"types", c"position", c"size", c"placement", c"ignoregeometry", c"opacityactive", c"opacityinactive"] {
            assert!(PROPERTIES.iter().any(|property| property.key == key && property.flags & WARNS != 0), "{key:?}");
        }
        assert_eq!(warnings(&states(&[(c"wmclass", 0, 0), (c"types", APPLY, 1)])), 0);
        assert_eq!(warnings(&states(&[(c"wmclass", 0, 0), (c"types", APPLY, 0x3bf)])), FOR_ALL);
        assert_eq!(warned(&[]), 0);
        assert_eq!(warned(&[(c"position", FORCE, 0)]), 0);
        assert_eq!(warned(&[(c"position", REMEMBER, 0)]), FOR_A_MOMENT);
        assert_eq!(warned(&[(c"size", APPLY, 0), (c"ignoregeometry", FORCE, 1)]), 0);
        assert_eq!(warned(&[(c"placement", FORCE, 0), (c"ignoregeometry", APPLY, 1)]), FOR_A_MOMENT);
        assert_eq!(warned(&[(c"opacityactive", FORCE, 24)]), FAINT);
        assert_eq!(warned(&[(c"opacityactive", LEAVE, 24), (c"opacityinactive", FORCE, 0)]), 0);
        assert_eq!(warned(&[(c"opacityactive", FORCE, 25), (c"opacityinactive", LEAVE, 0)]), FAINT);
    }

    #[test]
    fn which_rule_is_meant() {
        let rule = Candidate { fits: true, class: 1, kinds: u32::MAX, ..Candidate::default() };
        let titled = Candidate { title: 1, ..rule };
        let vague = Candidate { title: 2, ..rule };
        assert_eq!(best(&[], false, false), None);
        // A rule for the whole program isn't one for the window, and the other way round it's a bad one.
        assert_eq!(best(&[rule], false, false), None);
        assert_eq!(best(&[rule], true, false), Some(0));
        assert_eq!(best(&[Candidate { kinds: 1, ..rule }], true, false), None);
        assert_eq!(best(&[rule, vague, titled, titled], false, false), Some(2));
        assert_eq!(best(&[Candidate { class: 2, ..titled }, Candidate { fits: false, ..titled }], false, false), None);
        assert_eq!(best(&[titled, Candidate { kinds: 4, ..titled }], false, false), Some(1));
        assert_eq!(best(&[titled, Candidate { kinds: 5, ..titled }], false, false), Some(0));
        assert_eq!(best(&[Candidate { kinds: 4, ..rule }], false, false), None);
        let child = Candidate { parent: 1, has_parent: true, ..titled };
        assert_eq!(best(&[titled, child], false, true), Some(1));
        assert_eq!(best(&[titled, child], false, false), Some(0));
    }

    #[test]
    fn new_rules() {
        let text = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
        let new = |name, role, kind, whole| fresh(&text(name), &text("mail"), &text(role), kind, whole);
        assert_eq!(new("mail", "main", 5, false), Fresh { kinds: 32, whole: false, role: true, title: false });
        assert_eq!(new("mail", "unnamed", -1, false), Fresh { kinds: 1, whole: false, role: false, title: true });
        assert_eq!(new("work", "", 0, false), Fresh { kinds: 1, whole: true, role: false, title: false });
        assert_eq!(new("work", "main", 0, true), Fresh { kinds: u32::MAX, whole: true, role: false, title: false });
    }
}
