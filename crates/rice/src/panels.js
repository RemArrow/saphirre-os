// Made by saphirre-rice.
var wanted = @PANELS@, replace = @REPLACE@;
// KDE's own versions of what a rice places.
var twins = {
    "org.kde.plasma.kickoff": "org.saphirre.launcher", "org.kde.plasma.kicker": "org.saphirre.launcher", "org.kde.plasma.kickerdash": "org.saphirre.launcher",
    "org.kde.plasma.icontasks": "org.saphirre.tasks", "org.kde.plasma.taskmanager": "org.saphirre.tasks"
};
// What a panel of KDE's has by itself. In a panel without our mark, these are no choice of the user's.
var usual = Object.keys(twins).concat(["org.kde.plasma.pager", "org.kde.plasma.marginsseparator", "org.kde.plasma.systemtray", "org.kde.plasma.digitalclock",
    "org.kde.plasma.showdesktop", "org.kde.plasma.panelspacer"]);

// Panels and widgets a rice placed carry a mark: the place of the panel in the rice, or "yes".
function read(from, group, key) { from.currentConfigGroup = group; return from.readConfig(key); }
function write(to, group, key, value) { to.currentConfigGroup = group; to.writeConfig(key, value); }
function mark(of) { var m = read(of, ["Saphirre"], "placed"); return m === undefined || m === null ? "" : String(m); }

// Settings of a widget, from the group `path` down. Plasma can also move a widget itself, but one that moved loses sight of its
// settings until the next start.
function copy(from, path) {
    var groups = [];
    function walk(path) {
        from.currentConfigGroup = path;
        var keys = from.configKeys.slice(), below = from.configGroups.slice();
        groups.push([path, keys.map(function (k) { return [k, from.readConfig(k)]; })]);
        if (path.length < 7) below.forEach(function (g) { walk(path.concat([g])); });
    }
    walk(path);
    return groups;
}
function paste(groups, to) {
    groups.forEach(function (g) {
        to.currentConfigGroup = g[0];
        g[1].forEach(function (v) { to.writeConfig(v[0], v[1]); });
    });
}
// The tray contains widgets of its own. They are new too, and get the settings of the old ones of their kind.
function icons(tray) {
    var found = {};
    tray.currentConfigGroup = ["Applets"];
    tray.configGroups.slice().forEach(function (id) { found[read(tray, ["Applets", id], "plugin")] = id; });
    return found;
}
function copyTray(from, to) {
    paste(copy(from, ["General"]), to);
    ["popupWidth", "popupHeight"].forEach(function (k) { var v = read(from, [], k); if (v) write(to, [], k, v); });
    to.reloadConfig();
    var had = icons(from), has = icons(to);
    Object.keys(had).filter(function (p) { return has[p]; }).forEach(function (p) {
        paste(copy(from, ["Applets", had[p], "Configuration"]).map(function (g) { return [["Applets", has[p]].concat(g[0].slice(2)), g[1]]; }), to);
    });
}

var old = [];
if (replace) {
    var all = panels(), ours = all.filter(function (p) { return mark(p) !== ""; });
    // On a screen that isn't connected they stay as they are. Without any of ours the desktop was KDE's: all panels are replaced.
    var from = ours.length ? ours.filter(function (p) { return p.screen >= 0; }) : all;
    if (!from.length) from = ours;
    old = from.map(function (p) {
        return { panel: p, screen: p.screen, place: mark(p) || "0", size: p.height, widgets: p.widgets().map(function (w) {
            var placed = mark(w) !== "" || (!ours.length && usual.indexOf(w.type) >= 0);
            return { widget: w, type: w.type, marked: mark(w) !== "", placed: placed, used: false, size: p.height };
        }) };
    });
}

// A second screen that had a copy of a panel gets one again.
function screensFor(place) {
    var on = function (n) { return old.filter(function (o) { return o.place === String(n); }).map(function (o) { return o.screen; }); };
    var list = on(place);
    if (!list.length) list = on(0);
    if (!list.length) list = old.length ? [old[0].screen] : [-1];
    return list.filter(function (s, i) { return list.indexOf(s) === i; });
}

// The widget that did this job before: from the same panel, or another on this screen, or anywhere.
function take(type, place, screen) {
    var best = null, points = 0;
    old.forEach(function (o) {
        o.widgets.forEach(function (w) {
            if (w.used || (w.type !== type && twins[w.type] !== type)) return;
            // One the user added is only used when there is no other, and stays on its screen.
            if (!w.placed && o.screen !== screen) return;
            var p = 1 + (o.place === String(place) ? 1 : 0) + (o.screen === screen ? 2 : 0) + (w.placed ? 4 : 0) + (w.type === type ? 8 : 0);
            if (p > points) { best = w; points = p; }
        });
    });
    if (best) best.used = true;
    return best;
}

var jobs = [], shortcuts = [];
wanted.forEach(function (want, place) { screensFor(place).forEach(function (screen) { jobs.push({ want: want, place: place, screen: screen, got: [] }); }); });
// All jobs are given out before anything moves, so that what is left is known.
jobs.forEach(function (job) {
    job.got = job.want.widgets.map(function (type) { return type === "org.kde.plasma.panelspacer" ? null : take(type, job.place, job.screen); });
});

// A new widget with everything the old one had.
function again(had, panel) {
    if (knownWidgetTypes.indexOf(had.type) < 0) return null;
    var widget = panel.addWidget(had.type);
    if (/systemtray/.test(had.type)) copyTray(had.widget, widget); else { paste(copy(had.widget, []), widget); widget.reloadConfig(); }
    if (had.widget.globalShortcut) shortcuts.push([had.widget, widget, had.widget.globalShortcut]);
    return widget;
}

function extras(job, panel) {
    old.forEach(function (o) {
        // To the first new panel on its screen, or just the first one.
        var home = jobs.filter(function (j) { return j.screen === o.screen; })[0] || jobs[0];
        if (home !== job) return;
        o.widgets.forEach(function (w) { if (!w.used && !w.placed) { w.used = true; again(w, panel); } });
    });
}

function clock(widget, before, size) {
    var fit = function (s) { return Math.max(8, Math.min(16, Math.round(s / 4))); }, group = ["Appearance"];
    // By itself it fills the whole panel. A size the user chose stays.
    if (before && Number(read(widget, group, "fontSize")) !== fit(before)) return;
    write(widget, group, "autoFontAndSize", false);
    write(widget, group, "fontSize", fit(size));
    if (!before) write(widget, group, "fontWeight", 500);
    widget.reloadConfig();
}

jobs.forEach(function (job) {
    var want = job.want, panel = new Panel(), last = want.widgets.length - 1, placed = false;
    if (job.screen >= 0) panel.screen = job.screen;
    panel.location = want.edge;
    panel.height = want.size;
    panel.floating = want.floating;
    panel.floatingApplets = want.floating;
    panel.lengthMode = want.length;
    panel.alignment = want.align;
    panel.hiding = want.hide;
    write(panel, ["Saphirre"], "placed", String(job.place));
    want.widgets.forEach(function (type, i) {
        // What the user added goes in front of the tray and clock.
        if (!placed && (i === last || /systemtray/.test(type))) { extras(job, panel); placed = true; }
        // Optional ones, like Pip, may not be installed.
        if (knownWidgetTypes.indexOf(type) < 0) return;
        var had = job.got[i], same = had && had.type === type, widget = same ? again(had, panel) : panel.addWidget(type);
        if (!widget) return;
        if (had && !same && type === "org.saphirre.tasks") {
            var pins = read(had.widget, ["General"], "launchers");
            if (pins !== undefined && pins !== null && String(pins).length) write(widget, ["General"], "launchers", String(pins).split(","));
        }
        // Plasma notes what a tray is a second late. Another switch within that second would save one that is nothing.
        if (/systemtray/.test(type)) write(widget, [], "plugin", type);
        // Without a mark it stays the user's own at the next switch.
        if (!same || had.placed) write(widget, ["Saphirre"], "placed", "yes");
        // A clock of KDE's own panel wasn't set up by anyone.
        if (type === "org.kde.plasma.digitalclock") clock(widget, same && (had.marked || !had.placed) ? had.size : 0, want.size);
    });
    if (!placed) extras(job, panel);
});
// One widget at a time can have a shortcut.
shortcuts.forEach(function (s) { s[0].globalShortcut = ""; s[1].globalShortcut = s[2]; });
old.forEach(function (o) { o.panel.remove(); });
print("done\n");
