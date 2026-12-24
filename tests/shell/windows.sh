# What Facet does in Rust, with real windows on two screens next to each other. Run it with OUTPUTS=2.
bad=0; ok() { if "${@:2}"; then echo "ok   $1"; else echo "FAIL $1"; bad=1; fi; }
# Runs a line of KWin script and prints what it gives. KWin writes that to its log.
kwin() {
  local id n; n=$(date +%s%N); echo "print('answer $n ' + ($1));" > /tmp/ask-$n.js
  id=$(qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.loadScript /tmp/ask-$n.js ask-$n)
  qdbus6 org.kde.KWin "/Scripting/Script$id" org.kde.kwin.Script.run
  for _ in $(seq 50); do grep -q "answer $n " "$OUT/$TAG.log" && break; sleep 0.1; done
  sed -n "s/.*answer $n //p" "$OUT/$TAG.log" | tail -1
}
frames="workspace.stackingOrder.filter(w => w.normalWindow).map(w => [w.frameGeometry.x, w.frameGeometry.y, w.frameGeometry.width, w.frameGeometry.height].map(Math.round).join(',')).join(' ')"
top() { kwin "$frames" | tr ' ' '\n' | tail -1 | tr ',' ' '; }
move() { python3 - "$@" <<'P'
import math, struct, sys, time
sys.path.insert(0, "/src/tests/shell"); sys.argv, args = sys.argv[:1], sys.argv[1:]
from input import Input
i = Input()
if args[0] == "by":  # as a real mouse: only how far, and in small steps
    x, y, steps = map(float, args[1:])
    for _ in range(int(steps)):
        i.send(4, 1, struct.pack("<ii", int(x * 256), int(y * 256))); time.sleep(0.02)
else:  # takes hold, goes there, and then swings to and fro for some seconds
    x, y, to_x, to_y, seconds = map(float, args[1:])
    i.move(x, y); i.button("left", 1)
    for step in range(1, 21): i.move(x + (to_x - x) * step / 20, y + (to_y - y) * step / 20)
    end = time.time() + seconds
    while time.time() < end: i.move(to_x + 160 * math.sin((end - time.time()) * 7), to_y)
    time.sleep(0.1); i.button("left", 0)
P
}
sleep 2; for _ in 1 2 3; do konsole 2>/dev/null & sleep 1.2; done; sleep 1.5
all=$(kwin "$frames"); echo "windows: $all"
ok "three windows are open" [ "$(wc -w <<<"$all")" = 3 ]
ok "none covers another completely" [ "$(tr ' ' '\n' <<<"$all" | sort -u | wc -l)" = 3 ]

# Close to the edge, a window snaps to it. The pointer holds the middle of the title bar.
read -r x y w h <<<"$(top)"; px=$((x + w / 2)) py=$((y + 14))
move drag $px $py $((px - x + 6)) $((py + 40)) 0; sleep 0.8
read -r x2 _ w2 _ <<<"$(top)"; echo "moved from $x to $x2"
ok "it snaps to the left edge" [ "$x2" = 0 ]
ok "it keeps its size" [ "$w2" = "$w" ]

# Wobbly windows. In the picture, the window has to be bent; at the end, it is straight again.
ok "wobbly windows load" [ "$(qdbus6 org.kde.KWin /Effects org.kde.kwin.Effects.loadEffect wobblywindows)" = true ]
read -r x y w h <<<"$(top)"; px=$((x + w / 2)) py=$((y + 14))
move drag $px $py $((px + 420)) $((py + 60)) 3 & sleep 1; shot wobbling 0; wait $!; shot straight 2
qdbus6 org.kde.KWin /Effects org.kde.kwin.Effects.unloadEffect wobblywindows

# The barrier between two screens: a small push doesn't get through, a long one does.
pointer="[workspace.cursorPos.x, workspace.screenAt(workspace.cursorPos).name].join(' ')"
input move $((W - 20)) 400; first=$(kwin "$pointer")
move by 4 0 15; held=$(kwin "$pointer"); move by 4 0 60; through=$(kwin "$pointer")
echo "pointer: $first -> $held -> $through"
ok "the edge holds the pointer" [ "${held#* }" = "${first#* }" ]
ok "pushing on gets it to the other screen" [ "${through#* }" != "${first#* }" ]
exit $bad
