# The windows that the compositor opens: a program doesn't answer, and a window has lost its border. Ours and KDE's, with
# the real compositor, which starts them, and the program that says what it knows about a window. Run with NO_SHELL=1 and
# LIMIT=400. tests/services/kwin-helpers.sh makes KDE's.
#   helpers.sh helpers-dark ours    only one of the two
ok() { local what=$1; shift; if "$@"; then echo "ok    $what"; else echo "FAIL  $what"; fi; }
until_ok() { local end=$((SECONDS + 15)); while ((SECONDS < end)); do "$@" && return; sleep 0.05; done; return 1; }
kwin() { # what the compositor says to this piece of JavaScript
  local id n; n=$(date +%s%N); echo "print('answer $n ' + ($1));" > /tmp/ask-$n.js
  id=$(qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.loadScript /tmp/ask-$n.js ask-$n)
  qdbus6 org.kde.KWin "/Scripting/Script$id" org.kde.kwin.Script.run
  for _ in $(seq 50); do grep -aq "answer $n " "$OUT/$TAG.log" && break; sleep 0.02; done
  sed -n "s/.*answer $n //p" "$OUT/$TAG.log" | tail -1; qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.unloadScript ask-$n >/dev/null
}
# Its place, whose window it's above, and whether it has the keyboard
helper="workspace.windowList().filter(w => w.desktopFileName.startsWith('org.kde.kwin.'))"
where() { kwin "$helper.map(w => [w.desktopFileName, w.caption, w.width + 'x' + w.height, w.transient ? 'above ' + w.transientFor.resourceClass : 'alone', w.modal, w.active].join(', ')).join('; ')"; }
is_open() { [[ -n "$(where)" ]]; }
is_closed() { ! is_open; }
victim="workspace.windowList().find(w => w.resourceClass.includes('kwrite'))"
open() { kwrite "$@" >/dev/null 2>&1 & pid=$!; until_ok eval '[[ "$(kwin "!!($victim)")" == true ]]'; sleep 1; }
close_it() { kwin "$victim.closeWindow()" >/dev/null; }
is_gone() { ! kill -0 $pid 2>/dev/null; }
# The compositor only asks if it was chosen in the menu, More Actions, and not for a shortcut.
choose() { kwin "workspace.activeWindow = $victim" >/dev/null; qdbus6 org.kde.kglobalaccel /component/kwin invokeShortcut "Window Operations Menu" >/dev/null; sleep 0.5; input key m; sleep 0.3; input key $1; }
mkdir -p -m1777 /tmp/.X11-unix # systemd does it otherwise
{ declare -f ok until_ok kwin where is_open is_closed close_it input shot; declare -p helper victim; cat <<'I'; } > /tmp/x.sh
who=$1; exec > /tmp/x-said 2>&1
QT_QPA_PLATFORM=xcb kwrite & pid=$!
ok "$who: a window for X" until_ok eval '[[ "$(kwin "!!($victim)")" == true ]]'; sleep 1
kill -STOP $pid; close_it; ok "$who: a question about a program for X" until_ok is_open; echo "RESULT $who: $(where)"; shot $who-6-x 1
input key enter; ok "$who: Enter waits" until_ok is_closed; close_it; ok "$who: and asks again" until_ok is_open
is_open || kill -KILL $pid # KDE's never does, and nobody would end it
input key alt+t; ok "$who: it closes" until_ok is_closed; wait $pid; echo "RESULT $who: the program has ended with $?"
I
shift
for who in ${@:-ours kde}; do
  if [[ $who == kde ]]; then rm -f /usr/lib/kwin_{killer,dialog}_helper; cp /src/.build/kwin-helpers/bin/kwin_{killer,dialog}_helper /usr/lib/; cp /src/.build/kwin-helpers/bin/kwindowprop /usr/bin/; fi
  rm -f ~/.config/kwin_dialogsrc
  open; kwindowprop > /tmp/facts & facts=$!; sleep 1; input click 800 450; wait $facts
  echo "RESULT $who: kwindowprop ends with $?, $(wc -l < /tmp/facts) lines"; grep "^\(caption\|desktopFile\|pid\|width\|desktops\)" /tmp/facts
  kwindowprop > /tmp/facts & facts=$!; sleep 1; input key esc; wait $facts; echo "RESULT $who: after Escape with $?, $(wc -l < /tmp/facts) lines"
  kwindowprop > /tmp/facts & facts=$!; sleep 1; timeout 10 kwindowprop > /tmp/second; echo "RESULT $who: a second one at the same time ends with $?"; input click 800 450
  ok "$who: the first one gets its answer" until_ok eval '! kill -0 $facts 2>/dev/null'; kill $facts 2>/dev/null; wait $facts; ok "$who: about the window" grep -q "^caption" /tmp/facts

  kill -STOP $pid; start=$(date +%s%3N); close_it
  ok "$who: a question" until_ok is_open; echo "RESULT $who: after $(($(date +%s%3N) - start)) ms: $(where)"; shot $who-1-question 1
  kill -CONT $pid; ok "$who: it goes when the program answers" until_ok is_closed; ok "$who: and the program closes" until_ok is_gone

  open; kill -STOP $pid; close_it; until_ok is_open; sleep 0.7
  input key enter; ok "$who: Enter waits" until_ok is_closed; ok "$who: the program is still there" kill -0 $pid
  close_it; ok "$who: the next question" until_ok is_open; sleep 0.7; input key alt+d; shot $who-2-details 0.5
  input key alt+t; shot $who-3-ending 0.5; ok "$who: it closes" until_ok is_closed; wait $pid; echo "RESULT $who: the program has ended with $?"

  open; choose n
  ok "$who: what to do without a border" until_ok is_open; echo "RESULT $who: $(where)"; shot $who-4-border 1
  input key tab; input key enter; ok "$who: it closes" until_ok is_closed; sleep 0.3; echo "RESULT $who: without a border: $(kwin "$victim.noBorder")"
  choose f
  ok "$who: what to do with a full screen" until_ok is_open; shot $who-5-full 1
  input key enter; ok "$who: it closes" until_ok is_closed; echo "RESULT $who: a full screen: $(kwin "$victim.fullScreen")"
  kwin "$victim.fullScreen = false" >/dev/null; sleep 0.5 # KWrite remembers it
  kill $pid; until_ok is_gone

  # The same for a program for X, in a second compositor that has X
  mkdir -p -m700 /run/user/x-$who
  TAG=$TAG-x XDG_RUNTIME_DIR=/run/user/x-$who dbus-run-session -- env -u WAYLAND_DISPLAY -u DISPLAY kwin_wayland_wrapper --virtual --width 1000 --height 700 \
    --no-lockscreen --xwayland --exit-with-session "bash /tmp/x.sh $who" > "$OUT/$TAG-x.log" 2>&1
  cat /tmp/x-said
done
