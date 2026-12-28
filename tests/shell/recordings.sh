# Screens and windows for a program: KDE's window at the left and ours at the right, then ours with real keys and a real
# pointer, an area across two screens, the sign in the panel, the front half, a locked screen, and a portal that dies.
# Run with LOCKS=1 LIMIT=420 OUTPUTS=2, and again with recordings-german behind the name of the script.
ok() { local what=$1; shift; if "$@"; then echo "ok    $what"; else echo "FAIL  $what"; fi; }
until_ok() { for _ in $(seq 120); do "$@" && return; sleep 0.1; done; return 1; }
kwin() { # what the compositor says to this piece of JavaScript
  local id n; n=$(date +%s%N); echo "print('answer $n ' + ($1));" > /tmp/ask-$n.js
  id=$(qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.loadScript /tmp/ask-$n.js ask-$n)
  qdbus6 org.kde.KWin "/Scripting/Script$id" org.kde.kwin.Script.run
  for _ in $(seq 50); do grep -q "answer $n " "$OUT/$TAG.log" && break; sleep 0.02; done
  sed -n "s/.*answer $n //p" "$OUT/$TAG.log" | tail -1; qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.unloadScript ask-$n >/dev/null
}
echo "workspace.windowAdded.connect(w => print('window ' + Date.now() + ' ' + w.resourceClass));" > /tmp/windows.js
qdbus6 org.kde.KWin "/Scripting/Script$(qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.loadScript /tmp/windows.js windows)" org.kde.kwin.Script.run
back=org.freedesktop.impl.portal.desktop
declare -A names=([kde]=$back.kde [ours]=$back.saphirre.window)
all() { echo "workspace.windowList().filter(w => w.resourceClass == '${names[$1]}')"; }
is_open() { [[ $(kwin "$(all $1).length") -gt 0 ]]; }
is_closed() { ! is_open $1; }
memory() { awk '/^Private/ {p += $2} /^Pss:/ {s = $2} /^Rss:/ {r = $2} END {print p " kB of its own, " s " kB with its part of what it shares, " r " kB in all"}' /proc/$1/smaps_rollup; }
kde() { pgrep -f '^/usr/lib/xdg-desktop-portal-kde'; }
portal() { pgrep -f '^/usr/lib/saphirre/portal$'; }
nodes() { pw-dump | python3 -Ic 'import json, sys; print(sum(1 for o in json.load(sys.stdin) if o["type"].endswith("Node") and "kwin" in o["info"]["props"].get("node.name", "").lower()))'; }
has_nodes() { [[ $(nodes) == "$1" ]]; }
# A program that wants to see something. It stays until somebody ends it: share.py WHO NAME TYPES MULTIPLE [KEEPS]
cat > /tmp/share.py <<'PY'
import sys
from gi.repository import Gio, GLib
who, name, types, multiple, keeps = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4] == "yes", int((sys.argv[5:] or ["0"])[0])
V, path = GLib.Variant, "/org/freedesktop/portal/desktop"
bus, loop = Gio.bus_get_sync(Gio.BusType.SESSION), GLib.MainLoop()
request, session = path + "/request/1_1/" + name, path + "/session/1_1/" + name
bus.signal_subscribe(None, "org.freedesktop.impl.portal.Session", "Closed", session, None, Gio.DBusSignalFlags.NONE, lambda *a: (print("closed", flush=True), loop.quit()))
def call(method, body):
    return bus.call_sync("org.freedesktop.impl.portal.desktop." + {"kde": "kde", "ours": "saphirre"}[who], path, "org.freedesktop.impl.portal.ScreenCast", method, body, None, Gio.DBusCallFlags.NONE, 200000)
call("CreateSession", V("(oosa{sv})", (request, session, "org.kde.kwrite", {})))
call("SelectSources", V("(oosa{sv})", (request, session, "org.kde.kwrite", {"types": V("u", types), "multiple": V("b", multiple), "cursor_mode": V("u", 2), "persist_mode": V("u", keeps)})))
said = call("Start", V("(oossa{sv})", (request, session, "org.kde.kwrite", "", {})))
print(said.print_(True), flush=True)
if said.unpack()[0] == 0:
    loop.run()
PY
ask() { rm -f /tmp/said-$2; python3 -I /tmp/share.py "$@" > /tmp/said-$2 2>&1 & }
said() { grep -q -- "$2" /tmp/said-$1 2>/dev/null; }
opens_in() { # WHO NAME ...: milliseconds from the call to the window
  local before start; came() { grep -c "window [0-9]* ${names[$1]}\$" "$OUT/$TAG.log"; }
  before=$(came $1); start=$(date +%s%3N); ask "$@"
  until_ok eval '(($(came '$1') > before))'; echo $(($(sed -n "s/.*window \([0-9]*\) ${names[$1]}\$/\1/p" "$OUT/$TAG.log" | tail -1) - start))
}
if [[ $TAG == *german ]]; then
  localedef -i de_DE -f UTF-8 de_DE.UTF-8; export LANG=de_DE.UTF-8 LANGUAGE=de; dbus-update-activation-environment LANG LANGUAGE
  for id in $(portal; kde); do kill $id; done; sleep 0.5; gdbus call --session --dest $back.saphirre --object-path /org/freedesktop/portal/desktop --method org.freedesktop.DBus.Peer.Ping
fi
until_ok portal >/dev/null || gdbus call --session --dest $back.saphirre --object-path /org/freedesktop/portal/desktop --method org.freedesktop.DBus.Peer.Ping
kwrite /etc/os-release >/dev/null 2>&1 & dolphin /usr/share >/dev/null 2>&1 &
sleep 3; ours=$(portal); echo "RESULT ours at first: $(memory $ours)"
for what in "all 7 no 2" "screens 1 yes 0" "windows 2 no 0" "virtual 4 no 0"; do
  read -r name types multiple keeps <<< "$what"
  echo "RESULT $name: our window after $(opens_in ours ours_$name $types $multiple $keeps) ms"
  [[ $name != all ]] || { sleep 1; echo "RESULT our window: $(memory $(pgrep -x portal-window))"; ok "nobody has KDE's program" sh -c "! pgrep -f '^/usr/lib/xdg-desktop-portal-kde'"; }
  echo "RESULT $name: KDE's window after $(opens_in kde kde_$name $types $multiple $keeps) ms"
  sleep 0.7; kwin "$(all kde).forEach(w => w.frameGeometry = {x: 40, y: 40, width: w.width, height: w.height})" >/dev/null
  kwin "$(all ours).forEach(w => w.frameGeometry = {x: 820, y: 40, width: w.width, height: w.height})" >/dev/null
  shot $name 1.5
  [[ $name != all ]] || echo "RESULT KDE's with its window: $(memory $(kde))"
  for who in kde ours; do
    kwin "workspace.activeWindow = $(all $who)[0]" >/dev/null; sleep 0.3; input key esc; ok "$name: $who says no" until_ok said ${who}_$name '^(uint32 1'
  done
done
kill $(kde); sleep 0.5; ok "nobody records" has_nodes 0
# With the keyboard only: a word, Enter for the only one that is left, and Enter for yes
ask ours keys 7 no; until_ok is_open ours; sleep 1.2; input type os-rel; sleep 0.5; input key enter; sleep 0.5; shot keys; input key enter
ok "a window" until_ok said keys '^(uint32 0.*source_type.: <uint32 2>'; cat /tmp/said-keys; ok "one recording" until_ok has_nodes 1
echo "RESULT ours while a program records: $(memory $ours)"
sleep 1; shot sign
sign=$(gdbus call --session --dest org.kde.StatusNotifierWatcher --object-path /StatusNotifierWatcher --method org.freedesktop.DBus.Properties.Get org.kde.StatusNotifierWatcher RegisteredStatusNotifierItems); echo "signs: $sign"
qdbus6 org.freedesktop.Notifications /org/freedesktop/Notifications org.freedesktop.DBus.Properties.Get org.freedesktop.Notifications Inhibited
# The front half goes away.
kill %?share.py 2>/dev/null; pkill -f /tmp/share.py; for id in $(pgrep -f '/xdg-desktop-portal$'); do kill $id; done
gdbus call --session --dest $back.saphirre --object-path /org/freedesktop/portal/desktop/session/1_1/keys --method org.freedesktop.impl.portal.Session.Close
ok "nothing is left" until_ok has_nodes 0; shot no-sign 0.5
# An area across two screens: the middle of both is at 1600. In German, its name is also the end of another one.
if [[ $TAG != *german ]]; then
ask ours area 1 no; until_ok is_open ours; sleep 1.2; input type region; sleep 0.4; input key enter; sleep 0.4; input key enter; sleep 1.5; shot area
input down 1300 300 -- move 1500 500 -- move 1900 700 -- wait 2.5 -- up 1900 700 & sleep 1; shot drawing; wait $!
ok "an area" until_ok said area "'size': <(600, 400)>"; cat /tmp/said-area; ok "is recorded" until_ok has_nodes 1
# Whatever happens to the portal, nothing goes on.
kill -9 $ours; ok "a portal that dies ends everything" until_ok has_nodes 0; pkill -f /tmp/share.py
gdbus call --session --dest $back.saphirre --object-path /org/freedesktop/portal/desktop --method org.freedesktop.DBus.Peer.Ping >/dev/null; until_ok portal >/dev/null
ask ours leave 1 no; until_ok is_open ours; sleep 1.2; input type region; sleep 0.4; input key enter; sleep 0.4; input key enter; sleep 1.2; input key esc
ok "back from the area" until_ok is_open ours; sleep 0.6; shot back; input key esc; ok "no" until_ok said leave '^(uint32 1'
fi
# A new screen
ask ours new 4 no; until_ok is_open ours; sleep 1.2; input key tab -- key tab -- key tab -- key tab; sleep 0.3; shot focus
before=$(kwin workspace.screens.length); for _ in 1 2 3 4 5; do said new uint32 && break; input key tab -- key enter; sleep 0.5; done
ok "a new screen" until_ok said new "Virtual-virtual-xdp-kde-org.kde.kwrite"; ok "one more" test "$(kwin workspace.screens.length)" = $((before + 1))
gdbus call --session --dest $back.saphirre --object-path /org/freedesktop/portal/desktop/session/1_1/new --method org.freedesktop.impl.portal.Session.Close
sleep 0.5; ok "gone again" test "$(kwin workspace.screens.length)" = "$before"
# Through the front half: the second time without a question, and the third time with one, because the window is gone.
cat > /tmp/front.py <<'PY'
import sys
from gi.repository import Gio, GLib
V, bus = GLib.Variant, Gio.bus_get_sync(Gio.BusType.SESSION)
def call(member, body, options):
    loop, answer = GLib.MainLoop(), []
    options["handle_token"] = V("s", member)
    path = "/org/freedesktop/portal/desktop/request/%s/%s" % (bus.get_unique_name()[1:].replace(".", "_"), member)
    sub = bus.signal_subscribe(None, "org.freedesktop.portal.Request", "Response", path, None, Gio.DBusSignalFlags.NONE, lambda *a: (answer.append(a[5].unpack()), loop.quit()))
    bus.call_sync("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.ScreenCast", member, body(options), None, Gio.DBusCallFlags.NONE, -1)
    loop.run()
    bus.signal_unsubscribe(sub)
    return answer[0]
token = (sys.argv[1:] or [""])[0]
session = call("CreateSession", lambda o: V("(a{sv})", (o,)), {"session_handle_token": V("s", "s")})[1]["session_handle"]
wanted = {"types": V("u", 7), "persist_mode": V("u", 2)}
if token:
    wanted["restore_token"] = V("s", token)
call("SelectSources", lambda o: V("(oa{sv})", (session, o)), wanted)
number, results = call("Start", lambda o: V("(osa{sv})", (session, "", o)), {})
print(number, results.get("restore_token", ""), [s[1].get("source_type") for s in results.get("streams", [])], flush=True)
sys.stdin.read()
PY
front() { rm -f /tmp/front-$1; { sleep 60 & echo $! > /tmp/wait-$1; wait; } | python3 -I /tmp/front.py ${2:-} > /tmp/front-$1 2>&1 & }
through() { grep -q '^[0-9]' /tmp/front-$1; }
front one; until_ok is_open ours; sleep 1.2; input type os-rel; sleep 0.5; input key enter; sleep 0.5; input key enter
ok "through the front half" until_ok through one; cat /tmp/front-one; token=$(cut -d' ' -f2 /tmp/front-one); ok "recorded" until_ok has_nodes 1
pkill -f /tmp/front.py; ok "over when the program is gone" until_ok has_nodes 0
front two $token; ok "again" until_ok through two; ok "without a question" is_closed ours; cat /tmp/front-two; ok "recorded" until_ok has_nodes 1
token=$(cut -d' ' -f2 /tmp/front-two); pkill -f /tmp/front.py; pkill kwrite; ok "over" until_ok has_nodes 0
front three $token; ok "a question, because the window is gone" until_ok is_open ours; sleep 1; ok "no answer yet" sh -c "! test -s /tmp/front-three"; input key esc; until_ok through three; ok "nothing is recorded" until_ok has_nodes 0; cat /tmp/front-three
ok "all without KDE's program" sh -c "! pgrep -f '^/usr/lib/xdg-desktop-portal-kde'"
# Behind the lock
echo root:right | chpasswd; echo 'auth required pam_unix.so nodelay nullok' > /etc/pam.d/kde
saver() { qdbus6 org.freedesktop.ScreenSaver /ScreenSaver "$@" 2>&1; }
saver Lock; until_ok pgrep -x lock-window >/dev/null; sleep 2; ask ours locked 7 no; sleep 2.5; shot locked
ok "no answer yet" sh -c "! test -s /tmp/said-locked"
input type right -- key enter; ok "open again" until_ok eval '[[ $(saver GetActive) == false ]]'
sleep 1.5; shot unlocked; ok "the question is there" is_open ours; ok "the Enter after the password was no yes" sh -c "! test -s /tmp/said-locked"; input key esc; ok "no" until_ok said locked '^(uint32 1'
# What somebody who controls this computer from afar can do with KDE's part: control.py types the key codes that it reads.
cat > /tmp/control.py <<'PY'
import sys, time
from gi.repository import Gio, GLib
V, path, bus = GLib.Variant, "/org/freedesktop/portal/desktop", Gio.bus_get_sync(Gio.BusType.SESSION)
request, session = path + "/request/1_1/control", path + "/session/1_1/control"
def call(method, body):
    return bus.call_sync("org.freedesktop.impl.portal.desktop.saphirre", path, "org.freedesktop.impl.portal.RemoteDesktop", method, body, None, Gio.DBusCallFlags.NONE, 200000)
call("CreateSession", V("(oosa{sv})", (request, session, "org.kde.dolphin", {})))
call("SelectDevices", V("(oosa{sv})", (request, session, "org.kde.dolphin", {"types": V("u", 3)})))
print(call("Start", V("(oossa{sv})", (request, session, "org.kde.dolphin", "", {}))).print_(True), flush=True)
for line in sys.stdin:
    for code in map(int, line.split()):
        for state in (1, 0):
            call("NotifyKeyboardKeycode", V("(oa{sv}iu)", (session, {}, code, state)))
            time.sleep(0.03)
PY
rm -f /tmp/keys /tmp/said-control; mkfifo /tmp/keys; python3 -I /tmp/control.py < /tmp/keys > /tmp/said-control 2>&1 & exec 7> /tmp/keys
until_ok is_open kde; sleep 1.2; shot control; for _ in 1 2 3 4; do said control uint32 && break; input key tab; sleep 0.2; input key enter; sleep 0.6; done; cat /tmp/said-control
ask ours answered 7 no; until_ok is_open ours; sleep 1.2; input type dolphin; sleep 0.5; echo "28" >&7; sleep 0.6; echo "28" >&7; sleep 1.5
echo "RESULT control from afar answers our question: $(cat /tmp/said-answered)"; pkill -f /tmp/share.py; input key esc
saver Lock; until_ok pgrep -x lock-window >/dev/null; sleep 2; echo "19 23 34 35 20 28" >&7; sleep 3
echo "RESULT locked after control from afar has typed the password: $(saver GetActive)"; exec 7>&-
