# Do panels keep what the user did to them, on two screens? Run with OUTPUTS=2.
bad=0
ok() { if "${@:2}"; then echo "ok    $1"; else echo "FAIL  $1"; bad=1; fi; }
# Plasma lists widgets by number; index is the place.
get='const order = p => Array.from(p.widgets()).sort((a, b) => a.index - b.index);
  const get = (w, g, k) => { w.currentConfigGroup = g; return w.readConfig(k) }; const put = (w, g, k, v) => { w.currentConfigGroup = g; w.writeConfig(k, v); w.reloadConfig && w.reloadConfig() };
  const icon = t => { t.currentConfigGroup = ["Applets"]; return Array.from(t.configGroups).filter(i => get(t, ["Applets", i], "plugin") === "org.kde.plasma.clipboard")[0] };'
see() { shell "$get"'print(panels().map(p => p.screen + ":" + p.location + ":" + order(p).map(w => {
  const t = w.type.split(".").pop();
  return t === "tasks" ? "tasks(" + String(get(w, ["General"], "launchers")).replace(/applications:|.desktop/g, "") + ")" : t === "digitalclock" ? "clock(" + get(w, ["Appearance"], "fontSize") + ")"
    : t === "launcher" ? "launcher(" + get(w, ["General"], "columns") + ")" : t }).join(" ")).sort().join("\n"))'; }
is() { local now; now="$(see | grep -v "^$")"; if [[ "$now" == "$2" ]]; then echo "ok    $1"; else echo "FAIL  $1"; diff <(echo "$2") <(echo "$now"); bad=1; fi; }
sleep 3
shell "$get"'
  const p = panels()[0]; put(p.widgets("org.saphirre.launcher")[0], ["General"], "columns", 7);
  put(p.widgets("org.saphirre.tasks")[0], ["General"], "launchers", ["applications:a.desktop"]);
  put(p.addWidget("org.kde.plasma.digitalclock"), ["Appearance"], "fontSize", 15);
  const tray = p.widgets("org.kde.plasma.systemtray")[0]; put(tray, ["General"], "hiddenItems", ["org.kde.plasma.volume"]); put(tray, ["Applets", icon(tray), "Configuration", "Test"], "kept", 5);
  p.widgets("org.saphirre.launcher")[0].globalShortcut = "Meta+Z";
  const q = new Panel(); q.screen = 1; q.location = "bottom"; q.height = 44; put(q, ["Saphirre"], "placed", "0");
  const t = q.addWidget("org.saphirre.tasks"); put(t, ["General"], "launchers", ["applications:b.desktop"]); put(t, ["Saphirre"], "placed", "yes");
  const own = new Panel(); own.screen = 1; own.location = "left"; own.addWidget("org.kde.plasma.trash");'
sleep 1
start="0:bottom:launcher(7) panelspacer tasks(a) panelspacer pip systemtray clock(11) clock(15)
1:bottom:tasks(b)
1:left:trash"
is "as set up" "$start"
ok "onyx applies" saphirre-rice apply onyx; sleep 2; shot onyx 1
is "each bar keeps its apps, the launcher its columns, and the user's clock and panel stay" "0:top:launcher(7) appmenu panelspacer tasks(a) panelspacer pager pip clock(15) systemtray clock(9)
1:left:trash
1:top:launcher() appmenu panelspacer tasks(b) panelspacer pager pip systemtray clock(9)"
more() { shell "$get"'const p = panels().filter(p => p.screen === 0)[0], t = p.widgets("org.kde.plasma.systemtray")[0];
  print(get(t, ["General"], "hiddenItems") + " " + get(t, ["Applets", icon(t), "Configuration", "Test"], "kept") + " " + p.widgets("org.saphirre.launcher")[0].globalShortcut)'; }
ok "the tray keeps its hidden icons, the launcher its shortcut" test "$(more | grep .)" = "org.kde.plasma.volume 5 Meta+Z"; more
ok "back" saphirre-rice back; sleep 3; shot back 1
is "everything is back" "$start"
ok "and again" saphirre-rice back; sleep 3
ok "to the top" grep -q "^0:top:launcher(7)" <<<"$(see)"

# A desktop that was KDE's.
shell "$get"'panels().forEach(p => p.remove()); const p = new Panel(); p.location = "bottom";
  for (const t of ["kickoff", "pager", "icontasks", "marginsseparator", "trash", "systemtray", "digitalclock", "showdesktop"]) p.addWidget("org.kde.plasma." + t);
  put(p.widgets("org.kde.plasma.icontasks")[0], ["General"], "launchers", ["applications:c.desktop"]);'
sleep 1
ok "emerald applies" saphirre-rice apply emerald; sleep 2
ok "KDE's widgets are replaced, the user's isn't" grep -qx "0:bottom:launcher() tasks(c) pip trash systemtray clock([0-9]*)" <<<"$(see)"; see
ok "the desktop is still running" qdbus6 org.kde.plasmashell /PlasmaShell
[[ $bad == 0 ]] && echo "PASS" || echo "FAILED"
