# The portal's small windows: KDE's at the left and ours at the right, then ours with what they do, a parent and a locked
# screen. Run with LOCKS=1 LIMIT=300.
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
cat > /tmp/ask.py <<'PY'
import sys, glob
from gi.repository import Gio, GLib
who, what, parent = sys.argv[1], sys.argv[2], (sys.argv[3:] or [""])[0]
V, path, program = GLib.Variant, "/org/freedesktop/portal/desktop/request/1_1/%s" % sys.argv[2], "org.kde.kwrite"
picture = open((glob.glob("/usr/share/icons/*/apps/*/kwrite.svg") + ["/tmp/picture.png"])[0], "rb").read()
choices = [("a", "Which camera", [("one", "The one above the screen"), ("two", "Another one")], "two"), ("b", "Remember this", [], "true")]
calls = {
    "access": ("Access", "AccessDialog", V("(osssssa{sv})", (path, program, parent, "Use the camera?", "KWrite wants to use a camera.", "This can be changed in the settings.", {"icon": V("s", "camera-web"), "grant_label": V("s", "Allow"), "deny_label": V("s", "Never"), "choices": V("a(ssa(ss)s)", choices)}))),
    "account": ("Account", "GetUserInformation", V("(ossa{sv})", (path, program, parent, {"reason": V("s", "So that others know who writes <b>this</b>.")}))),
    "launcher": ("DynamicLauncher", "PrepareInstall", V("(osssva{sv})", (path, program, parent, "A website", V("(sv)", ("bytes", V("ay", picture))), {"launcher_type": V("u", 2), "target": V("s", "https://example.org/a"), "editable_icon": V("b", True)}))),
    "programs": ("AppChooser", "ChooseApplication", V("(ossasa{sv})", (path, program, parent, ["org.kde.kwrite", "org.kde.gwenview"], {"content_type": V("s", "image/png"), "filename": V("s", "A <b>picture</b>.png"), "last_choice": V("s", "org.kde.kwrite")}))),
    "wallpaper": ("Wallpaper", "SetWallpaperURI", V("(osssa{sv})", (path, program, parent, "file:///tmp/picture.png", {"show-preview": V("b", True), "set-on": V("s", "both")}))),
    "usb": ("Usb", "AcquireDevices", V("(ossa(sa{sv}a{sv})a{sv})", (path, parent, program, [("d%d" % i, {"properties": V("a{sv}", {"ID_MODEL_FROM_DATABASE": V("s", m), "ID_VENDOR_FROM_DATABASE": V("s", v)})}, {"writable": V("b", True)}) for i, (m, v) in enumerate([("A radio", "Its maker"), ("A small computer", "Somebody else")])], {}))),
    "screenshot": ("Screenshot", "Screenshot", V("(ossa{sv})", (path, program, parent, {"interactive": V("b", True)}))),
    "whole": ("Screenshot", "Screenshot", V("(ossa{sv})", (path, program, parent, {}))),
    "color": ("Screenshot", "PickColor", V("(ossa{sv})", (path, program, parent, {}))),
}
part, method, body = calls[what]
name = "org.freedesktop.impl.portal.desktop." + {"kde": "kde", "ours": "saphirre"}[who]
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
try:
    print(bus.call_sync(name, "/org/freedesktop/portal/desktop", "org.freedesktop.impl.portal." + part, method, body, None, Gio.DBusCallFlags.NONE, 200000).print_(True), flush=True)
except GLib.Error as e:
    print("error", e.message, flush=True)
PY
ask() { rm -f /tmp/said-$1; python3 -I /tmp/ask.py "$@" > /tmp/said-$1 2>&1 & }
said() { grep -q -- "$2" /tmp/said-$1 2>/dev/null; }
opens_in() { # WHO WHAT: milliseconds from the call to the window
  local before start; came() { grep -c "window [0-9]* ${names[$1]}\$" "$OUT/$TAG.log"; }
  before=$(came $1); start=$(date +%s%3N); ask $1 $2
  until_ok eval '(($(came '$1') > before))'; echo $(($(sed -n "s/.*window \([0-9]*\) ${names[$1]}\$/\1/p" "$OUT/$TAG.log" | tail -1) - start))
}
memory() { awk '/^Private/ {p += $2} /^Pss:/ {s = $2} /^Rss:/ {r = $2} END {print p " kB of its own, " s " kB with its part of what it shares, " r " kB in all"}' /proc/$1/smaps_rollup; }
kde() { pgrep -f '^/usr/lib/xdg-desktop-portal-kde'; }
until_ok pgrep -f '^/usr/lib/saphirre/portal$' >/dev/null || gdbus call --session --dest $back.saphirre --object-path /org/freedesktop/portal/desktop --method org.freedesktop.DBus.Peer.Ping
shot wallpaper-file; cp "$OUT/$TAG-wallpaper-file.png" /tmp/picture.png
[[ -z "${GERMAN:-}" ]] || plasma-apply-colorscheme BreezeDark >/dev/null 2>&1
ours=$(pgrep -f '^/usr/lib/saphirre/portal$'); echo "RESULT ours at first: $(memory $ours)"
for what in access account launcher programs wallpaper usb screenshot; do
  echo "RESULT $what: our window after $(opens_in ours $what) ms"
  [[ $what != access ]] || echo "RESULT our window: $(memory $(pgrep -x portal-window))"
  kde >/dev/null && was=1 || was=
  [[ $what != access || -z $was ]] || echo "FAIL  KDE's program runs without a reason"
  echo "RESULT $what: KDE's window after $(opens_in kde $what) ms${was:+, already running}"
  sleep 0.7; kwin "$(all kde).forEach(w => w.frameGeometry = {x: 60, y: 60, width: w.width, height: w.height})" >/dev/null
  kwin "$(all ours).forEach(w => w.frameGeometry = {x: 830, y: 60, width: w.width, height: w.height})" >/dev/null
  shot $what 0.7
  for who in kde ours; do
    kwin "workspace.activeWindow = $(all $who)[0]" >/dev/null; sleep 0.3; input key esc; ok "$what: $who closes" until_ok is_closed $who
    ok "$what: $who says no" until_ok said $who '^(uint32 1'
  done
done
echo "RESULT ours after that: $(memory $ours), $(cut -d' ' -f14,15 /proc/$ours/stat) ticks"
echo "RESULT KDE's after that: $(memory $(kde)), $(cut -d' ' -f14,15 /proc/$(kde)/stat) ticks"
kill $(kde); sleep 0.5
# The whole screen, by both
rm -rf ~/Pictures; ask ours whole; ok "ours takes a picture" until_ok said ours 'file:///root/Pictures/Screenshot_'; mv ~/Pictures/*.png "$OUT/$TAG-whole-ours.png"
ask kde whole; until_ok said kde 'file:///root/Pictures/Screenshot_'; mv ~/Pictures/*.png "$OUT/$TAG-whole-kde.png"; kill $(kde); sleep 0.5
# A window for a picture, with the keyboard only
ask ours screenshot; until_ok is_open ours; sleep 1.2
input key tab -- key tab -- key tab -- key tab -- key space; sleep 2; shot taken
input key tab -- key enter; ok "a picture that somebody has seen" until_ok said ours 'file:///root/Pictures/Screenshot_'
ok "only one" test "$(ls ~/Pictures | wc -l)" = 1; mv ~/Pictures/*.png "$OUT/$TAG-seen.png"; ok "nothing is left" sh -c "! ls -d $XDG_RUNTIME_DIR/saphirre-portal*"
# The active window: that's never the question itself, but the one below it, which is wider.
kwrite >/dev/null 2>&1 & under=$!; wide="workspace.windowList().find(w => w.resourceClass.includes('kwrite'))"
until_ok eval '[[ "$(kwin "!!($wide)")" == true ]]'; sleep 1; kwin "$wide.frameGeometry = {x: 100, y: 100, width: 1000, height: 500}" >/dev/null; sleep 0.5
ask ours screenshot; until_ok is_open ours; sleep 1.2; ok "the question is the active window" test "$(kwin "$(all ours)[0].active")" = true
input key tab -- key down -- key down -- key tab -- key tab -- key tab -- key tab -- key space; sleep 2; shot active
input key tab -- key enter; ok "a picture of the active window" until_ok said ours 'file:///root/Pictures/Screenshot_'
size=$(python3 -Ic 'import glob, struct; print(*struct.unpack(">II", open(glob.glob("/root/Pictures/*.png")[0], "rb").read(24)[16:]))'); echo "RESULT the active window: $size"
ok "and not of the question" test "${size% *}" -ge 1000; mv ~/Pictures/*.png "$OUT/$TAG-active-only.png"; kill $under
# "Open with", with the keyboard: a word, and Enter for the only one that is left
ask ours programs; until_ok is_open ours; sleep 1; input type kwri; sleep 0.7; shot word; input key enter
ok "a program" until_ok said ours "'choice': <'org.kde.kwrite'>"; cat /tmp/said-ours
# A colour
ask ours color; sleep 1.5; shot color; input click 800 450; ok "a colour" until_ok said ours "'color': <("; cat /tmp/said-ours
ask ours color; for _ in $(seq 10); do sleep 1; input key esc; said ours '^(uint32 1' && break; done; ok "no colour" said ours '^(uint32 1'
# From the front half, which asks first
cat > /tmp/front.py <<'PY'
from gi.repository import Gio, GLib
bus, loop = Gio.bus_get_sync(Gio.BusType.SESSION), GLib.MainLoop()
bus.signal_subscribe(None, "org.freedesktop.portal.Request", "Response", None, None, Gio.DBusSignalFlags.NONE, lambda *a: (print("answer", a[5], flush=True), loop.quit()))
bus.call_sync("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Account", "GetUserInformation", GLib.Variant("(sa{sv})", ("", {"reason": GLib.Variant("s", "For the front")})), None, Gio.DBusCallFlags.NONE, -1)
loop.run()
PY
python3 -I /tmp/front.py > /tmp/front 2>&1 &
ok "the front half gets our window" until_ok is_open ours; sleep 1; shot front; input key tab -- key enter
ok "and the answer" until_ok grep -q "answer (uint32 0, " /tmp/front; cat /tmp/front
ok "all without KDE's program" sh -c "! pgrep -f '^/usr/lib/xdg-desktop-portal-kde'"
# Behind the lock, and still there afterwards
echo root:right | chpasswd; echo 'auth required pam_unix.so nodelay nullok' > /etc/pam.d/kde
saver() { qdbus6 org.freedesktop.ScreenSaver /ScreenSaver "$@" 2>&1; }
ask ours access; until_ok is_open ours; sleep 0.5; saver Lock; until_ok pgrep -x lock-window >/dev/null; sleep 3; shot locked
ask kde whole; sleep 1
ok "still no answer" sh -c "! test -s /tmp/said-ours"; input type right -- key enter; ok "open again" until_ok eval '[[ $(saver GetActive) == false ]]'
sleep 1; shot unlocked; ok "still there" is_open ours; input key esc; ok "no" until_ok said ours '^(uint32 1'
# In front of the window of the program that asks
export QT_QPA_PLATFORMTHEME=xdgdesktopportal; busctl --user monitor $back.kde org.freedesktop.portal.Desktop > /tmp/calls 2>&1 & sleep 0.5
kwrite >/dev/null 2>&1 & sleep 2.5; input key ctrl+o; until_ok grep -q 'STRING "wayland:' /tmp/calls; parent=$(grep -o 'wayland:[^"]*' /tmp/calls | head -1); echo "parent: $parent"
ask ours access "$parent"; until_ok is_open ours; sleep 1; shot parent
echo "RESULT it belongs to: $(kwin "$(all ours).map(w => w.transientFor ? w.transientFor.caption : 'nothing')")"; input key esc
