# Switching rices in a running desktop: does everything follow, and does going back restore it?
bad=0
ok() { if "${@:2}"; then echo "ok    $1"; else echo "FAIL  $1"; bad=1; fi; }
not() { ! "$@"; }
says() { [[ "$(kreadconfig6 --file "$1" --group "$2" --key "$3")" == "$4" ]]; }
panels() { shell 'const order = p => Array.from(p.widgets()).sort((a, b) => a.index - b.index);
  print(panels().map(p => p.location + ":" + order(p).map(w => w.type).join(",")).join(" "))'; }
pins() { shell 'for (const p of panels()) for (const w of p.widgets(["org.saphirre.tasks"])) { w.currentConfigGroup = ["General"]; print(String(w.readConfig("launchers"))) }'; }
wallpaper() { shell 'for (const d of desktops()) { d.currentConfigGroup = ["Wallpaper", "org.kde.image", "General"]; print(d.readConfig("Image")) }'; }
sleep 3
first="$(panels)"; echo "panels: $first"
ok "starts as the default rice" bash -c 'saphirre-rice list | grep -q "^\* saphirre "'
ok "the default panel is the rice's" grep -q "bottom:org.saphirre.launcher,.*org.saphirre.tasks,.*systemtray,.*digitalclock" <<<"$first"

# The user pins something and adds a widget of their own.
shell 'const p = panels()[0]; const t = p.widgets(["org.saphirre.tasks"])[0]; t.currentConfigGroup = ["General"]; t.writeConfig("launchers", ["applications:org.kde.gwenview.desktop", "applications:firefox.desktop"]); t.reloadConfig();
  const n = p.addWidget("org.kde.plasma.trash"); n.currentConfigGroup = ["Test"]; n.writeConfig("kept", 17);'
sleep 0.5
ok "onyx applies" saphirre-rice apply onyx
sleep 1.5
ok "panel moved to the top" grep -q "^top:org.saphirre.launcher" <<<"$(panels)"
ok "only one panel is left" test "$(panels | wc -w)" = 1
ok "pinned apps came along" test "$(pins)" = "applications:org.kde.gwenview.desktop,applications:firefox.desktop"
ok "the user's widget came along" grep -q "org.kde.plasma.trash" <<<"$(panels)"
ok "with its settings" test "$(shell 'const w = panels()[0].widgets(["org.kde.plasma.trash"])[0]; w.currentConfigGroup = ["Test"]; print(w.readConfig("kept"))')" = 17
ok "app colours follow" says kdeglobals Colors:Window BackgroundNormal "$(kreadconfig6 --file /usr/share/color-schemes/rice-onyx.colors --group Colors:Window --key BackgroundNormal)"
ok "app style follows" says kdeglobals KDE unionStyle rice-onyx
ok "panel style follows" says plasmarc Theme name rice-onyx
ok "window frames follow" says kwinrc org.kde.kdecoration2 theme __aurorae__svg__rice-onyx
ok "wallpaper follows" grep -q rice-onyx <<<"$(wallpaper)"
ok "the list knows" bash -c 'saphirre-rice list | grep -q "^\* onyx "'

# A rice of the user's own, changed while in use.
ok "new rice" saphirre-rice new mine
sed -i 's/^accent *=.*/accent = "#7a2ce0"/' ~/.local/share/saphirre/rices/mine/rice.toml
ok "own rice applies" saphirre-rice apply mine
one="$(kreadconfig6 --file plasmarc --group Theme --key name)"
sed -i 's/^accent *=.*/accent = "#a02ce0"/' ~/.local/share/saphirre/rices/mine/rice.toml
ok "changed rice applies" saphirre-rice apply mine
two="$(kreadconfig6 --file plasmarc --group Theme --key name)"
ok "a change gets a new name, so nothing old is shown ($one, $two)" test "$one" != "$two"
ok "the version before stays, for going back" test -e ~/.local/share/plasma/desktoptheme/"$one"
sed -i 's/^accent *=.*/accent = "#c02ce0"/' ~/.local/share/saphirre/rices/mine/rice.toml
ok "changed once more" saphirre-rice apply mine
ok "older versions are cleaned up" test ! -e ~/.local/share/plasma/desktoptheme/"$one"
two="$(kreadconfig6 --file plasmarc --group Theme --key name)"
ok "a rice in use can't be removed" not saphirre-rice remove mine

# Full rices contain programs.
d=~/.local/share/saphirre/rices/coded; mkdir -p "$d/widgets/org.test.w/contents/ui"
sed 's/^kind *=.*/kind = "full"/; s/^name *=.*/name = "Coded"/' /usr/share/saphirre/rices/saphirre/rice.toml > "$d/rice.toml"
echo '{"KPackageStructure":"Plasma/Applet","KPlugin":{"Id":"org.test.w","Name":"W"},"X-Plasma-API-Minimum-Version":"6.0"}' > "$d/widgets/org.test.w/metadata.json"
echo 'import org.kde.plasma.plasmoid; PlasmoidItem {}' > "$d/widgets/org.test.w/contents/ui/main.qml"
ok "a rice with programs is refused at first" not saphirre-rice apply coded
ok "and changes nothing" says plasmarc Theme name "$two"
ok "it applies when allowed" saphirre-rice apply coded --allow-code
ok "its widget is there" test -L ~/.local/share/plasma/plasmoids/org.test.w
kwriteconfig6 --file kwinrc --group Windows --key FocusPolicy FocusFollowsMouse
ok "back" saphirre-rice back
ok "the look from before is back" says plasmarc Theme name "$two"
ok "a setting changed since then stays" says kwinrc Windows FocusPolicy FocusFollowsMouse
ok "widgets of the full rice are gone" test ! -e ~/.local/share/plasma/plasmoids/org.test.w
ok "the panels are back" grep -q "^top:org.saphirre.launcher.*trash.*systemtray.*digitalclock$" <<<"$(panels)"
ok "back again" saphirre-rice back
ok "the full rice is back, with its widget" test -L ~/.local/share/plasma/plasmoids/org.test.w
ok "back to a system rice" saphirre-rice apply saphirre
ok "widgets of the full rice are gone" test ! -e ~/.local/share/plasma/plasmoids/org.test.w
sleep 1
ok "bottom panel again" grep -q "^bottom:org.saphirre.launcher" <<<"$(panels)"
ok "the desktop is still running" qdbus6 org.kde.plasmashell /PlasmaShell
[[ $bad == 0 ]] && echo "PASS" || echo "FAILED"
