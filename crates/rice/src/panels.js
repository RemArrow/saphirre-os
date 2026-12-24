// Made by saphirre-rice.
var wanted = @PANELS@, known = @KNOWN@, replace = @REPLACE@;

function copy(from) {
    var out = { type: from.type, groups: [] };
    function walk(path) {
        from.currentConfigGroup = path;
        var keys = from.configKeys.slice(), groups = from.configGroups.slice(), values = [];
        for (var i = 0; i < keys.length; ++i) values.push([keys[i], from.readConfig(keys[i])]);
        out.groups.push([path, values]);
        for (var g = 0; g < groups.length; ++g) if (path.length < 4) walk(path.concat([groups[g]]));
    }
    walk([]);
    return out;
}

function paste(saved, to) {
    for (var g = 0; g < saved.groups.length; ++g) {
        to.currentConfigGroup = saved.groups[g][0];
        var values = saved.groups[g][1];
        for (var i = 0; i < values.length; ++i) to.writeConfig(values[i][0], values[i][1]);
    }
    to.reloadConfig();
}

var kept = [], pinned = null, old = replace ? panels() : [];
for (var p = 0; p < old.length; ++p) {
    var there = old[p].widgets();
    for (var w = 0; w < there.length; ++w) {
        if (/tasks|taskmanager/.test(there[w].type) && pinned === null) {
            there[w].currentConfigGroup = ["General"];
            var list = there[w].readConfig("launchers");
            if (list && String(list).length) pinned = String(list);
        }
        if (known.indexOf(there[w].type) < 0) kept.push(copy(there[w]));
    }
}

for (var n = 0; n < wanted.length; ++n) {
    var want = wanted[n], panel = new Panel();
    panel.location = want.edge;
    panel.height = want.size;
    panel.floating = want.floating;
    panel.floatingApplets = want.floating;
    panel.lengthMode = want.length;
    panel.alignment = want.align;
    panel.hiding = want.hide;
    var end = want.widgets.length - 1;
    for (var i = 0; i <= end; ++i) {
        // What the user added goes in front of the tray and clock of the first panel.
        if (n === 0 && kept.length && (i === end || /systemtray/.test(want.widgets[i]))) {
            for (var k = 0; k < kept.length; ++k) if (knownWidgetTypes.indexOf(kept[k].type) >= 0) paste(kept[k], panel.addWidget(kept[k].type));
            kept = [];
        }
        // Optional ones, like Pip, may not be installed.
        if (knownWidgetTypes.indexOf(want.widgets[i]) < 0) continue;
        var widget = panel.addWidget(want.widgets[i]);
        if (widget && widget.type === "org.kde.plasma.digitalclock") {
            // By itself the clock fills the whole panel.
            widget.currentConfigGroup = ["Appearance"];
            widget.writeConfig("autoFontAndSize", false);
            widget.writeConfig("fontSize", Math.max(8, Math.min(16, Math.round(want.size / 4))));
            widget.writeConfig("fontWeight", 500);
            widget.reloadConfig();
        }
        if (pinned && widget && widget.type === "org.saphirre.tasks") {
            widget.currentConfigGroup = ["General"];
            widget.writeConfig("launchers", pinned.split(","));
        }
    }
}
for (var o = 0; o < old.length; ++o) old[o].remove();
