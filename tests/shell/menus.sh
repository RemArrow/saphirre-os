# The menus of a program next to a button in its title bar, with mouse and keys (1600x900, default rice).
ok() { if "${@:2}"; then echo "ok    $1"; else echo "FAIL  $1"; fi; }
kwin() {
  local id n; n=$(date +%s%N); echo "print('answer $n ' + ($1));" > /tmp/ask-$n.js
  id=$(qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.loadScript /tmp/ask-$n.js ask-$n)
  qdbus6 org.kde.KWin "/Scripting/Script$id" org.kde.kwin.Script.run
  for _ in $(seq 50); do grep -q "answer $n " "$OUT/$TAG.log" && break; sleep 0.1; done
  sed -n "s/.*answer $n //p" "$OUT/$TAG.log" | tail -1
}
# How often the compositor has heard that a menu came or went.
says() { [ "$(grep -c "member=$1" /tmp/said)" = "$2" ]; }
/usr/lib/saphirre/modules 2>"$OUT/$TAG-modules.log" &
wait_for busctl --user status org.kde.kappmenu
dbus-monitor --session "interface=org.kde.kappmenu" > /tmp/said 2>/dev/null &
sleep 4; kwriteconfig6 --file kwinrc --group org.kde.kdecoration2 --key ButtonsOnLeft MN
qdbus6 org.kde.KWin /KWin reconfigure; sleep 1.5
echo "buttons: $(kreadconfig6 --file kwinrc --group org.kde.kdecoration2 --key ButtonsOnLeft)"
ok "title bars ask for menus" sh -c 'qdbus6 | grep -q com.canonical.AppMenu.Registrar'
echo "one two three" > /tmp/text; kwrite /tmp/text 2>/dev/null & program=$!; sleep 4
read -r x y w _ <<<"$(kwin "[workspace.activeWindow.frameGeometry.x, workspace.activeWindow.frameGeometry.y, workspace.activeWindow.frameGeometry.width, 0].map(Math.round).join(' ')")"
echo "window at $x $y, $w wide"; bx=$((x + ${BUTTON:-50})) by=$((y + 15))
input click $bx $by; shot first 1.5
ok "the menu opens" says menuShown 1
input key esc; sleep 0.5
ok "Escape closes it" says menuHidden 1
input click $bx $by; shot second 0.4
ok "it opens again" says menuShown 2
input key down -- wait 0.3 -- key right -- wait 0.5; shot inside 0.3
input key down; shot next 0.3
input key esc -- wait 0.2 -- key esc; sleep 0.5
ok "Escape closes both" says menuHidden 2
ok "the program is still in front" [ "$(kwin "workspace.activeWindow.resourceClass")" = org.kde.kwrite ]
# The first menu has "Quit" at the end.
input click $bx $by -- wait 0.6 -- key down -- key right -- wait 0.5 -- key up -- wait 0.3; shot quit 0.2
input key enter; sleep 1.5
ok "Quit ends the program" sh -c "! pgrep -x kwrite"
grep "member=" /tmp/said | sed 's/.*member=//' | sort | uniq -c
