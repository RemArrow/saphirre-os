# A window rule remembers a size, also after somebody has cancelled logging out.
ok() { if "${@:2}"; then echo "ok    $1"; else echo "FAIL  $1"; fi; }
kwin() {
  local id n; n=$(date +%s%N); echo "print('answer $n ' + ($1));" > /tmp/ask-$n.js
  id=$(qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.loadScript /tmp/ask-$n.js ask-$n)
  qdbus6 org.kde.KWin "/Scripting/Script$id" org.kde.kwin.Script.run
  for _ in $(seq 50); do grep -q "answer $n " "$OUT/$TAG.log" && break; sleep 0.1; done
  sed -n "s/.*answer $n //p" "$OUT/$TAG.log" | tail -1
}
remembered() { kreadconfig6 --file kwinrulesrc --group 1 --key size; }
size() { kwin "workspace.activeWindow.frameGeometry = {x: 100, y: 100, width: $1, height: $2}" > /dev/null; sleep 2.5; }
state() { qdbus6 org.kde.KWin /Session org.kde.KWin.Session.setState "$1"; }
sleep 4
printf '%s\n' '[General]' count=1 rules=1 '[1]' Description=Test wmclass=org.kde.kwrite wmclassmatch=1 size=700,500 sizerule=4 position=60,60 positionrule=5 tearing=true tearingrule=2 > "$HOME/.config/kwinrulesrc"
qdbus6 org.kde.KWin /KWin reconfigure; sleep 1
kwrite 2>/dev/null & sleep 4
size 640 480; ok "a new size is remembered: $(remembered)" [ "$(remembered)" = 640,480 ]
state 1; size 800 600; ok "but not while the session is saved: $(remembered)" [ "$(remembered)" = 640,480 ]
state 2; size 820 620; ok "it is again while programs are closed: $(remembered)" [ "$(remembered)" = 820,620 ]
state 1; state 0; size 720 520; ok "and after it was cancelled: $(remembered)" [ "$(remembered)" = 720,520 ]
ok "the rest of the rule is still there" [ "$(kreadconfig6 --file kwinrulesrc --group 1 --key tearingrule)" = 2 ]
ok "what counts only once is gone" [ "$(kreadconfig6 --file kwinrulesrc --group 1 --key positionrule)" != 5 ]
