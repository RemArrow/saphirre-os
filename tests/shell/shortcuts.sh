# Keys for a program: KDE's window at the left and ours at the right, then ours through the front half, with real keys, a
# conflict, the settings and a locked screen. Run with LOCKS=1 LIMIT=300.
ok() { local what=$1; shift; if "$@"; then echo "ok    $what"; else echo "FAIL  $what"; fi; }
until_ok() { for _ in $(seq 120); do "$@" && return; sleep 0.1; done; return 1; }
kwin() { # what the compositor says to this piece of JavaScript
  local id n; n=$(date +%s%N); echo "print('answer $n ' + ($1));" > /tmp/ask-$n.js
  id=$(qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.loadScript /tmp/ask-$n.js ask-$n)
  qdbus6 org.kde.KWin "/Scripting/Script$id" org.kde.kwin.Script.run
  for _ in $(seq 50); do grep -q "answer $n " "$OUT/$TAG.log" && break; sleep 0.02; done
  sed -n "s/.*answer $n //p" "$OUT/$TAG.log" | tail -1; qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.unloadScript ask-$n >/dev/null
}
back=org.freedesktop.impl.portal.desktop
declare -A names=([kde]=$back.kde [ours]=$back.saphirre.window [settings]=systemsettings [kwrite]=org.kde.kwrite)
all() { echo "workspace.windowList().filter(w => w.resourceClass == '${names[$1]}')"; }
is_open() { [[ $(kwin "$(all $1).length") -gt 0 ]]; }
is_closed() { ! is_open $1; }
memory() { awk '/^Private/ {p += $2} /^Pss:/ {s = $2} /^Rss:/ {r = $2} END {print p " kB of its own, " s " kB with its part of what it shares, " r " kB in all"}' /proc/$1/smaps_rollup; }
kde() { pgrep -f '^/usr/lib/xdg-desktop-portal-kde'; }
# One of the two portals, without the front half
cat > /tmp/direct.py <<'PY'
import sys, time
from gi.repository import Gio, GLib
who, V = sys.argv[1], GLib.Variant
bus, path = Gio.bus_get_sync(Gio.BusType.SESSION), "/org/freedesktop/portal/desktop"
def call(method, body):
    return bus.call_sync("org.freedesktop.impl.portal.desktop." + {"kde": "kde", "ours": "saphirre"}[who], path, "org.freedesktop.impl.portal.GlobalShortcuts", method, body, None, Gio.DBusCallFlags.NONE, 200000).print_(True)
request, session = path + "/request/1_1/" + who, path + "/session/1_1/" + who
call("CreateSession", V("(oosa{sv})", (request, session, "org.kde.kwrite", {})))
wanted = [("mute", "Mute the <b>microphone</b>", "CTRL+ALT+m"), ("record", "Start or stop the recording", "LOGO+F9"), ("talk", "Push to talk, for as long as the key is down", ""), ("overview", "Something with keys that are taken", "LOGO+w")]
print(call("BindShortcuts", V("(ooa(sa{sv})sa{sv})", (request, session, [(i, {"description": V("s", t), "preferred_trigger": V("s", k)}) for i, t, k in wanted], "", {}))), flush=True)
PY
# A program that uses the front half. It says its name first, as one without a sandbox can.
cat > /tmp/program.py <<'PY'
import sys
from gi.repository import Gio, GLib
V, front, path = GLib.Variant, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop"
bus, loop = Gio.bus_get_sync(Gio.BusType.SESSION), GLib.MainLoop()
call = lambda interface, method, body: bus.call_sync(front, path, interface, method, body, None, Gio.DBusCallFlags.NONE, -1)
keys = lambda method, body: call("org.freedesktop.portal.GlobalShortcuts", method, body)
def answered(*a):
    number, results = a[5].unpack()
    print("answer", number, results, flush=True)
    if "session_handle" in results:
        global session
        session = results["session_handle"]
        keys("BindShortcuts", V("(oa(sa{sv})sa{sv})", (session, [("camera", {"description": V("s", "Switch the camera off"), "preferred_trigger": V("s", "CTRL+ALT+j")})], "", {})))
    elif "settings" in sys.argv:
        keys("ConfigureShortcuts", V("(osa{sv})", (session, "", {})))
bus.signal_subscribe(front, "org.freedesktop.portal.Request", "Response", None, None, Gio.DBusSignalFlags.NONE, answered)
bus.signal_subscribe(front, "org.freedesktop.portal.GlobalShortcuts", None, path, None, Gio.DBusSignalFlags.NONE, lambda *a: print("news", a[4], a[5].unpack()[1:], flush=True))
call("org.freedesktop.host.portal.Registry", "Register", V("(sa{sv})", ("org.kde.kwrite", {})))
keys("CreateSession", V("(a{sv})", ({"session_handle_token": V("s", "a"), "handle_token": V("s", "b")},)))
loop.run()
PY
# Who has Meta+F9 and Meta+W already, for the service itself
cat > /tmp/who.py <<'PY'
from gi.repository import Gio, GLib
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
call = lambda method, body: bus.call_sync("org.kde.kglobalaccel", "/kglobalaccel", "org.kde.KGlobalAccel", method, body, None, Gio.DBusCallFlags.NONE, -1).unpack()[0]
for name, key in ("Meta+F9", 0x11000038), ("Meta+W", 0x10000057):
    keys = ([key, 0, 0, 0],)
    print(name, "is free" if call("globalShortcutAvailable", GLib.Variant("((ai)s)", (keys, ""))) else "is taken by", [(i[1], i[3]) for i in call("globalShortcutsByKey", GLib.Variant("((ai)(i))", (keys, (0,))))])
PY
said() { grep -q -- "$2" /tmp/said-$1 2>/dev/null; }
until_ok pgrep -f '^/usr/lib/saphirre/portal$' >/dev/null || gdbus call --session --dest $back.saphirre --object-path /org/freedesktop/portal/desktop --method org.freedesktop.DBus.Peer.Ping
ours=$(pgrep -f '^/usr/lib/saphirre/portal$'); echo "RESULT ours at first: $(memory $ours)"
# The compositor gives some keys back in its first seconds.
sleep 4
for who in ours kde; do
  echo "before the window of $who: $(python3 -I /tmp/who.py 2>&1 | tail -2 | paste -sd ' ')"
  start=$(date +%s%3N); python3 -I /tmp/direct.py $who > /tmp/said-$who 2>&1 &
  start=$(date +%s%3N); until_ok is_open $who; echo "RESULT the window of $who after $(($(date +%s%3N) - start)) ms, with a script that looks for it"
  [[ $who == kde ]] || { ok "KDE's program isn't needed" sh -c "! pgrep -f '^/usr/lib/xdg-desktop-portal-kde'"; echo "RESULT our window: $(memory $(pgrep -x portal-window))"; }
done
sleep 0.7; kwin "$(all kde).forEach(w => w.frameGeometry = {x: 60, y: 60, width: w.width, height: w.height})" >/dev/null
kwin "$(all ours).forEach(w => w.frameGeometry = {x: 830, y: 60, width: w.width, height: w.height})" >/dev/null; shot pair 0.7
# Meta+W is taken. KDE's shows a sign, and says yes all the same.
kwin "workspace.activeWindow = $(all kde)[0]" >/dev/null; sleep 0.3; input key ctrl+enter; sleep 1; is_open kde && { input key enter; sleep 1; }; is_open kde && input key esc
until_ok is_closed kde; echo "RESULT KDE's with keys that are taken: $(cut -c1-700 /tmp/said-kde)"
echo "after the yes in KDE's: $(python3 -I /tmp/who.py 2>&1 | tail -2 | paste -sd ' ')"
for id in mute record talk overview; do qdbus6 org.kde.kglobalaccel /kglobalaccel org.kde.KGlobalAccel.unregister org.kde.kwrite $id; done
kwin "workspace.activeWindow = $(all ours)[0]" >/dev/null; sleep 0.3; input key ctrl+enter; sleep 0.5; input key enter; sleep 0.5; ok "ours doesn't agree to keys that are taken" is_open ours
input key esc; ok "ours closes" until_ok is_closed ours; ok "ours says no" until_ok said ours '^(uint32 1'
echo "RESULT ours after that: $(memory $ours)"; echo "RESULT KDE's after that: $(memory $(kde))"; kill $(kde)
# With the keyboard only: the field for the keys, new keys, and then the button
python3 -I /tmp/program.py > /tmp/said-program 2>&1 & program=$!
ok "a window for the program" until_ok is_open ours; sleep 1; shot program
input key tab -- key space; sleep 0.4; shot recording; input key ctrl+alt+k; sleep 1.2; shot recorded
input key tab -- key tab -- key tab; shot button 0.4; input key enter; ok "yes, with other keys" until_ok said program "answer 0 .*Ctrl+Alt+K"; cat /tmp/said-program
kwrite >/dev/null 2>&1 & until_ok is_open kwrite; sleep 1
input key ctrl+alt+k; ok "the keys work in front of another window" until_ok said program "news Activated ('camera'"; ok "and end" until_ok said program "news Deactivated ('camera'"
before=$(grep -c news /tmp/said-program); input key ctrl+alt+j; sleep 0.5; ok "those of the program don't" test "$(grep -c news /tmp/said-program)" = "$before"
# Behind the lock
echo root:right | chpasswd; echo 'auth required pam_unix.so nodelay nullok' > /etc/pam.d/kde
saver() { qdbus6 org.freedesktop.ScreenSaver /ScreenSaver "$@" 2>&1; }
saver Lock; until_ok pgrep -x lock-window >/dev/null; sleep 2; input key ctrl+alt+k; sleep 0.5
ok "nothing while the screen is locked" test "$(grep -c news /tmp/said-program)" = "$before"
input key ctrl+a -- key backspace -- type right -- key enter; ok "open again" until_ok eval '[[ $(saver GetActive) == false ]]'; sleep 1
input key ctrl+alt+k; sleep 0.5; ok "and they work again" test "$(grep -c news /tmp/said-program)" -gt "$before"
# The program ends without a word, and comes back.
state() { qdbus6 --literal org.kde.kglobalaccel /component/org_kde_kwrite org.kde.kglobalaccel.Component.allShortcutInfos | grep -o '"camera".*' | cut -c1-160; }
kill $program; sleep 0.5; echo "in the settings: $(state)"; before=$(grep -c news /tmp/said-program)
python3 -I /tmp/program.py settings > /tmp/said-program 2>&1 & program=$!
ok "nobody is asked again" until_ok said program "answer 0 .*Ctrl+Alt+K"; ok "really" is_closed ours
ok "the settings open" until_ok is_open settings; sleep 4; shot settings; kwin "$(all settings).forEach(w => w.closeWindow())" >/dev/null
# Keys that something else has: people can take them away from it.
python3 -I /tmp/direct.py ours > /tmp/said-ours 2>&1; ok "after a no, there are no keys" said ours '^(uint32 0' ; cat /tmp/said-ours | cut -c1-300
qdbus6 org.kde.kglobalaccel /kglobalaccel org.kde.KGlobalAccel.unregister org.kde.kwrite overview; python3 -I /tmp/direct.py ours > /tmp/said-ours 2>&1 &
ok "a question for the one that is gone" until_ok is_open ours; sleep 1; input key tab -- key space; sleep 0.4; input key meta+w; sleep 1.5; shot conflict
input key enter; sleep 1; shot solved; echo "windows: $(kwin "workspace.windowList().map(w => w.resourceClass + ' ' + w.caption).join(', ')")"
input key esc; sleep 0.5; input key esc; ok "it's over" until_ok is_closed ours; cat /tmp/said-ours | cut -c1-300
