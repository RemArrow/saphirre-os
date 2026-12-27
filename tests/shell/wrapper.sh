# What starts the compositor and keeps it alive, ours and KDE's, with the real compositor: a second one inside the
# preview, with a bus and a folder of its own. Run with NO_SHELL=1 and LIMIT=150. tests/services/kwin-helpers.sh makes KDE's.
#   wrapper.sh wrapper ours    only one of the two
ok() { local what=$1; shift; if "$@"; then echo "ok    $what"; else echo "FAIL  $what"; fi; }
until_ok() { for _ in $(seq 200); do "$@" && return; sleep 0.05; done; return 1; }
cat > /tmp/nested.sh <<'I'
  who=$1 program=$2; dir=$XDG_RUNTIME_DIR
  there() { busctl --user status org.kde.KWinWrapper >/dev/null 2>&1; }
  answers() { busctl --user call org.kde.KWin /KWin org.kde.KWin supportInformation >/dev/null 2>&1; }
  child() { pgrep -P $wrapper -x kwin_wayland; }
  another() { [[ -n "$(child)" && "$(child)" != "$first" ]]; }
  windows() {
    echo "print('windows: ' + workspace.windowList().filter(w => w.normalWindow).map(w => w.resourceClass).sort().join(' '));" > /tmp/list.js
    id=$(qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.loadScript /tmp/list.js list$RANDOM); qdbus6 org.kde.KWin "/Scripting/Script$id" org.kde.kwin.Script.run
    sleep 0.3; grep -a "windows: " $dir/log | tail -1 | sed 's/.*windows: //'
  }
  is_shown() { [[ "$(windows)" == *konsole* ]]; }
  picture() { WAYLAND_DISPLAY=$display spectacle -b -n -f -o "$OUT/$TAG-$who-$1.png" 2>/dev/null; echo "picture: out/preview/$TAG-$who-$1.png"; }
  start=$(date +%s%3N)
  env -u WAYLAND_DISPLAY -u DISPLAY -u XAUTHORITY $program --virtual --width 900 --height 600 --no-lockscreen --xwayland > $dir/log 2>&1 & wrapper=$!
  ok "$who: it has its name" until_ok there; ok "$who: the compositor answers" until_ok answers
  echo "RESULT $who: all there after $(($(date +%s%3N) - start)) ms"
  display=$(basename $dir/wayland-*.lock .lock); x=$(tr '\0' '\n' < /proc/$(child)/cmdline | sed -n '/^--xwayland-display$/{n;p}'); auth=$(ls $dir/xauth_*)
  echo "RESULT $who: $display $x, $(stat -c %a $auth) $(stat -c %a $dir/$display)"
  awk -v who="$who" '/^Private/ {p += $2} /^Pss:/ {s = $2} END {print "RESULT " who ": " p " kB of its own, " s " kB with its part of what it shares"}' /proc/$wrapper/smaps_rollup
  export WAYLAND_DISPLAY=$display DISPLAY=$x XAUTHORITY=$auth QT_WAYLAND_RECONNECT=1
  konsole --separate -e bash -c 'echo still here; sleep 1000' 2>/dev/null & program_pid=$!
  ok "$who: a program for X connects" until_ok xprop -root _NET_SUPPORTING_WM_CHECK
  ok "$who: the window is there" until_ok is_shown; picture 1-before
  for signal in SEGV KILL; do
    first=$(child); kill -$signal $first
    ok "$who: another one after $signal" until_ok another; ok "$who: it answers" until_ok answers
    ok "$who: the program is still there" kill -0 $program_pid; ok "$who: its window, too" until_ok is_shown
    ok "$who: X works again" until_ok xprop -root _NET_SUPPORTING_WM_CHECK
    echo "RESULT $who: $(tr '\0' '\n' < /proc/$(child)/environ | grep KWIN_RESTART_COUNT)"; picture 2-after-$signal
  done
  first=$(child); kill -HUP $wrapper
  ok "$who: another one because systemd says so" until_ok another; ok "$who: it answers" until_ok answers; ok "$who: the window is there" until_ok is_shown
  echo "RESULT $who: $(tr '\0' '\n' < /proc/$(child)/environ | grep KWIN_RESTART_COUNT)"
  first=$(child); start=$(date +%s%3N); kill $wrapper; wait $wrapper; echo "RESULT $who: ends with $? after $(($(date +%s%3N) - start)) ms"
  ok "$who: no compositor is left" eval '! kill -0 $first 2>/dev/null'
  ok "$who: nothing is left in the folder" eval '! ls $dir/wayland-* $dir/xauth_* 2>/dev/null'
  ok "$who: nor of X" eval '! ls /tmp/.X${x#:}-lock /tmp/.X11-unix/X${x#:} 2>/dev/null'
  kill $program_pid 2>/dev/null
  grep -a "wrapper" $dir/log | head -12
I
declare -f ok until_ok > /tmp/functions.sh
mkdir -p -m1777 /tmp/.X11-unix # systemd does it otherwise
shift
for who in ${@:-ours kde}; do
  [[ $who == ours ]] && program=/usr/bin/kwin_wayland_wrapper || program=/src/.build/kwin-helpers/bin/kwin_wayland_wrapper
  mkdir -p -m700 /run/user/nested-$who
  # The compositor's crash is made up, and nobody has to hear about it.
  XDG_RUNTIME_DIR=/run/user/nested-$who KDE_DEBUG=1 timeout 60 dbus-run-session -- bash -c '. /tmp/functions.sh; . /tmp/nested.sh' nested $who $program
done
