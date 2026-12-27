# The search field that Alt+Space opens, ours and KDE's, in the compositor. Run with LIMIT=190, and once more with OUTPUTS=2.
#   krunner.sh krunner-ours ours    only one, if the computer is too slow for both
#   krunner.sh krunner kde ours    in this order. The first one fills Mesa's cache, and that makes the second one faster.
ok() { local what=$1; shift; if "$@"; then echo "ok    $what"; else echo "FAIL  $what"; fi; }
until_ok() { for _ in $(seq 80); do "$@" && return; sleep 0.05; done; return 1; }
name=org.kde.krunner
there() { busctl --user status $name >/dev/null 2>&1; }
gone() { ! there; }
tell() { local method=$1; shift; busctl --user call $name /App $name.App "$method" "$@"; }
kwin() { # what the compositor says to this piece of JavaScript
  local id n; n=$(date +%s%N); echo "print('answer $n ' + ($1));" > /tmp/ask-$n.js
  id=$(qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.loadScript /tmp/ask-$n.js ask-$n)
  qdbus6 org.kde.KWin "/Scripting/Script$id" org.kde.kwin.Script.run
  for _ in $(seq 50); do grep -q "answer $n " "$OUT/$TAG.log" && break; sleep 0.02; done
  sed -n "s/.*answer $n //p" "$OUT/$TAG.log" | tail -1; qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.unloadScript ask-$n >/dev/null
}
all="workspace.windowList().filter(w => w.resourceClass == '$name' || w.resourceName.includes('krunner'))"
where() { kwin "$all.map(w => [w.x, w.y, w.width, w.height, w.output.name, w.layer, w.active, w.skipTaskbar, w.demandsAttention].join(' ')).join('; ')"; }
is_open() { [[ -n "$(where)" ]]; }
is_closed() { ! is_open; }
memory() { awk '/^Private/ {p += $2} /^Pss:/ {s = $2} /^Rss:/ {r = $2} END {print p " kB of its own, " s " kB with its part of what it shares, " r " kB in all"}' /proc/$1/smaps_rollup; }
who_is() { busctl --user status $name | sed -n 's/^PID=//p'; }
# Says when a window comes. The clock of the compositor is the same as ours.
echo "workspace.windowAdded.connect(w => print('window ' + Date.now() + ' ' + w.resourceClass));" > /tmp/windows.js
qdbus6 org.kde.KWin "/Scripting/Script$(qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.loadScript /tmp/windows.js windows)" org.kde.kwin.Script.run
came() { grep -c "window [0-9]* .*krunner" "$OUT/$TAG.log"; }
opens_in() { # milliseconds from the call to the window
  local before start; before=$(came); start=$(date +%s%3N); tell display
  until_ok eval '(($(came) > before))'; echo $(($(sed -n 's/.*window \([0-9]*\) .*krunner.*/\1/p' "$OUT/$TAG.log" | tail -1) - start))
}
# kwriteconfig6 can say this by itself, but one time in ten it ends before the bus has heard it.
settings() {
  kwriteconfig6 --file krunnerrc --group General --key "$1" "$2"
  busctl --user emit /krunnerrc org.kde.kconfig.notify ConfigChanged "a{saay}" 1 General 1 ${#1} $(printf %s "$1" | od -An -v -tu1); sleep 0.3
}
two_screens() { # it comes where somebody is working, and goes with its screen
  local pid x floating; $program --daemon >/tmp/log-$1 2>&1 & pid=$!; until_ok there; sleep 1
  for floating in false true; do
    settings FreeFloating $floating
    for x in 800 2400 800; do input click $x 600; sleep 0.3; tell query s 1+1; sleep 1; echo "RESULT $1, in the middle: $floating, the mouse at $x: $(where)"; shot $1-$floating-$x; input key esc; until_ok is_closed; done
    input click 2400 600; tell display; sleep 0.7; kscreen-doctor output.Virtual-1.disable >/dev/null 2>&1; sleep 1.5; echo "RESULT $1 without its screen: $(where)"
    ok "$1 opens on the other one" eval 'is_closed || { input key esc; until_ok is_closed; }; tell display; until_ok is_open'; echo "RESULT $1: $(where)"; input key esc; ok "$1 closes" until_ok is_closed
    kscreen-doctor output.Virtual-1.enable output.Virtual-1.position.1600,0 >/dev/null 2>&1; sleep 1.5
  done
  kill $pid; wait $pid 2>/dev/null; until_ok gone
}
mkdir -p ~/.config ~/.local/share
shift
for who in ${@:-ours kde}; do
  [[ $who == ours ]] && program=/usr/lib/saphirre/krunner || program=/usr/bin/krunner
  rm -f ~/.config/krunnerrc ~/.local/share/krunnerstaterc
  if [[ ${OUTPUTS:-1} == 2 ]]; then two_screens $who; continue; fi
  start=$(date +%s%3N); $program --daemon >/tmp/log-$who 2>&1 & pid=$!
  until_ok there || { echo "FAIL  $who doesn't start"; cat /tmp/log-$who; continue; }
  echo "RESULT $who: on the bus after $(($(date +%s%3N) - start)) ms"
  sleep 1.5; ok "$who stays closed" is_closed; echo "RESULT $who, never opened: $(memory $pid)"
  echo "RESULT $who: the first window after $(opens_in) ms"; sleep 1
  echo "RESULT $who at first: $(where)"; shot $who-1-open
  input type "2+2*10"; sleep 1.2; echo "RESULT $who with a sum: $(where)"; shot $who-2-sum
  input key esc; ok "$who: Escape closes it" until_ok is_closed
  for _ in 1 2 3 4 5; do printf 'RESULT %s: again after %s ms\n' $who "$(opens_in)"; sleep 0.5; input key esc; until_ok is_closed; done
  tell toggleDisplay; sleep 1; shot $who-3-again; tell toggleDisplay; ok "$who: the same key closes it" until_ok is_closed
  tell query s kwrite; sleep 1.5; echo "RESULT $who with a program: $(where)"; shot $who-4-program
  input key enter; ok "$who: Enter closes it" until_ok is_closed; ok "$who starts the program" until_ok pgrep -x kwrite; sleep 1; pkill -x kwrite
  tell display; sleep 0.7; input key ctrl+a -- key delete -- wait 0.3 -- key down; sleep 0.7; echo "RESULT $who with the history: $(where)"; shot $who-5-history
  input key esc -- wait 0.2 -- key esc; ok "$who: Escape closes the history, too" until_ok is_closed
  tell querySingleRunner ss calculator 6*7; sleep 1; shot $who-6-single; input key esc; until_ok is_closed
  tell query s "?"; sleep 1; shot $who-7-help
  input click 100 800; ok "$who: a click somewhere else closes it" until_ok is_closed
  settings FreeFloating true; tell query s 2+3; sleep 1; echo "RESULT $who in the middle: $(where)"; shot $who-8-middle
  settings FreeFloating false; sleep 0.3; echo "RESULT $who back at the edge: $(where)"; settings FreeFloating true; input key esc; until_ok is_closed; settings FreeFloating false
  tell display; sleep 0.7; input click 1067 23; sleep 0.5; shot $who-9-pinned; input click 100 800; sleep 0.7; ok "$who: pinned, it stays" is_open
  input click 1067 23; sleep 0.3; input click 100 800; ok "$who: and then it doesn't" until_ok is_closed
  echo "6*7" > /tmp/sum.txt; kwrite /tmp/sum.txt 2>/dev/null & sleep 2.5; input key ctrl+a; sleep 0.3; tell displayWithClipboardContents; sleep 1; shot $who-10-selection; input key esc; until_ok is_closed; pkill -x kwrite
  echo "RESULT $who, after all that: $(memory $pid), $(cut -d' ' -f14,15 /proc/$pid/stat) ticks"
  $program --replace --daemon >>/tmp/log-$who 2>&1 & new=$!
  wait $pid; echo "RESULT $who: the old one ends with $?"; until_ok there; ok "$who takes the place of $who" test "$(who_is)" = $new
  $program 5*5; echo "RESULT $who: a second start ends with $?"; sleep 1; ok "$who: and opens the first one" is_open
  busctl --user call $name /MainApplication org.qtproject.Qt.QCoreApplication quit; wait $new; echo "RESULT $who: it quits with $?"
  ok "$who is gone" until_ok gone; echo "RESULT $who remembers:"; cat ~/.local/share/krunnerstaterc
  grep -v "^$" /tmp/log-$who | cut -c1-200 | sort | uniq -c | head -12
done
is_ours() { [[ "$(readlink /proc/$(who_is)/exe)" == /usr/lib/saphirre/krunner ]]; }
input key alt+space; ok "Alt+Space starts something" until_ok there; ok "and it's ours" is_ours; ok "with a window" until_ok is_open; sleep 0.5; shot shortcut
input key alt+space; ok "Alt+Space closes it" until_ok is_closed; busctl --user call $name /MainApplication org.qtproject.Qt.QCoreApplication quit; until_ok gone
tell display; ok "the bus starts ours" is_ours
ok "with a window" until_ok is_open
krunner; ok "by its name, it's the same" until_ok is_closed
