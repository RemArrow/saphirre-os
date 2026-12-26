# The panel that asks which screens to use, ours and KDE's. Run with OUTPUTS=2 NO_SHELL=1 (or OUTPUTS=1, OUTPUTS=3).
ok() { local what=$1; shift; if "$@"; then echo "ok    $what"; else echo "FAIL  $what"; fi; }
until_ok() { for _ in $(seq 60); do "$@" && return; sleep 0.1; done; return 1; }
name=org.kde.kscreen.osdService
there() { busctl --user status $name >/dev/null 2>&1; }
gone() { ! there; }
show() { busctl --user call $name /org/kde/kscreen/osdService $name showActionSelector; }
cat > /tmp/state.py <<'P'
import json, subprocess
all = json.loads(subprocess.run(["kscreen-doctor", "-j"], capture_output=True, text=True).stdout)["outputs"]
names = {o["id"]: o["name"] for o in all}
def one(o):
    if not o["enabled"]: return f'{o["name"]} off'
    size = next((m["size"] for m in o["modes"] if m["id"] == o["currentModeId"]), {"width": 0, "height": 0})
    source = names.get(o.get("replicationSource"), "")
    return f'{o["name"]} {o["priority"]} at {o["pos"]["x"]},{o["pos"]["y"]} {size["width"]}x{size["height"]}/{o["scale"]:.2f}' + (f" shows {source}" if source else "")
print("; ".join(one(o) for o in sorted(all, key=lambda o: o["name"])))
P
state() { python3 /tmp/state.py; }
count=$(python3 /tmp/state.py | tr -cd ';' | wc -c)
begin() { # everything on, next to each other, the first one with larger text
  local n x=0 all=()
  for n in $(seq $((count + 1))); do all+=("output.$n.enable" "output.$n.mirror.none" "output.$n.position.$x,0" "output.$n.priority.$n"); x=$((x + W)); done
  kscreen-doctor "${all[@]}" >/dev/null 2>&1; kscreen-doctor output.1.scale.1.25 >/dev/null 2>&1; sleep 0.7
}
if [[ ! -x /usr/lib/saphirre/kscreen_osd_service ]]; then echo "FAIL  ours isn't installed"; fi
begin; echo "RESULT start: $(state)"
for who in ${WHO:-ours kde}; do
  [[ $who == ours ]] && program=/usr/lib/saphirre/kscreen_osd_service || program=/usr/lib/kscreen_osd_service
  for choice in ${CHOICES:-0 1 2 3 4 5}; do
    begin; before=$(state)
    $program >/tmp/log 2>&1 & pid=$!
    until_ok there || { echo "FAIL  $who doesn't start"; cat /tmp/log; continue; }
    show; sleep 1.5
    [[ $choice != [02] ]] || { shot "$who-$choice" 0.2; }
    [[ $choice != 0 ]] || { grep "^\(Rss\|Private_\(Clean\|Dirty\)\)" /proc/$pid/smaps_rollup | tr -s ' ' | tr '\n' ' '; cut -d' ' -f14,15 /proc/$pid/stat; }
    # The key that shows it goes on to the next one, and so do the arrows.
    for step in $(seq $choice); do if ((step % 2)); then show; else input key right; fi; sleep 0.25; done
    shot "$who-chosen-$choice" 0.2; input key enter
    until_ok gone || { echo "FAIL  $who doesn't end after $choice"; kill $pid; }
    wait $pid; code=$?; sleep 0.8; after=$(state); [[ "$after" != "$before" ]] || after=unchanged
    echo "RESULT $who-$choice: $code $after"; grep -v "^qt.qpa\|propagateSizeHints" /tmp/log | head -5
  done
  begin; $program >/tmp/log 2>&1 & pid=$!
  until_ok there; show; sleep 1.5; input key esc; if until_ok gone; then echo "RESULT $who-escape: ends"; else echo "RESULT $who-escape: stays"; kill $pid; fi
  $program >/tmp/log 2>&1 & pid=$!
  until_ok there; show; sleep 1.5; busctl --user call $name /org/kde/kscreen/osdService $name hideOsd; ok "$who can be hidden" until_ok gone
done
begin; show; sleep 2; ok "the bus starts ours" test "$(readlink /proc/$(busctl --user status $name | sed -n 's/^PID=//p')/exe)" = /usr/lib/saphirre/kscreen_osd_service
busctl --user call $name /org/kde/kscreen/osdService $name hideOsd; until_ok gone
busctl --user call $name / org.freedesktop.DBus.Peer Ping; ok "it doesn't wait for good" bash -c 'for _ in $(seq 130); do busctl --user status '$name' >/dev/null 2>&1 || exit 0; sleep 0.1; done; exit 1'
