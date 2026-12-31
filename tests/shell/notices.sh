# Notifications and a job with the real popups, but our server takes them: NO_SHELL=1 LIMIT=180 tools/preview.sh tests/shell/notices.sh
# Programs that say something before the panel is there aren't forgotten, and a click comes back to the right one.
ok() { if "${@:2}"; then echo "ok    $1"; else echo "FAIL  $1"; fi; }
until_ok() { for _ in {1..100}; do "$@" >/dev/null 2>&1 && return; sleep 0.1; done; return 1; }
owner() { gdbus call --session --dest org.freedesktop.DBus --object-path /org/freedesktop/DBus --method org.freedesktop.DBus.GetConnectionUnixProcessID "$1" 2>/dev/null | tr -dc '0-9 ' | cut -d' ' -f2; }
runs() { [[ "$(tr '\0' ' ' < "/proc/$(owner "$1")/cmdline")" == *"$2"* ]]; }
rows() { gdbus call --session --dest org.freedesktop.Notifications --object-path /org/saphirre/Notices --method "org.saphirre.Notices1.$1"; }
bash /src/packages/saphirre-services/notices.sh / /src/.build/target/release
/usr/lib/saphirre/notices > "$OUT/$TAG-notices.log" 2>&1 & ours=$!
until_ok runs org.freedesktop.Notifications saphirre/notices
cat > /tmp/say.py <<'PY'
import sys
from gi.repository import Gio, GLib
bus, loop = Gio.bus_get_sync(Gio.BusType.SESSION), GLib.MainLoop()
place = ("org.freedesktop.Notifications", "/org/freedesktop/Notifications", "org.freedesktop.Notifications")
def heard(bus, sender, path, interface, member, what):
    print(member, *what, flush=True)
bus.signal_subscribe(None, None, None, place[1], None, Gio.DBusSignalFlags.NONE, heard)
bus.signal_subscribe(None, "org.kde.JobViewV3", None, None, None, Gio.DBusSignalFlags.NONE, heard)
def notify(app, title, text, actions=(), icon="", **hints):
    hints = {k.replace("_", "-"): v for k, v in hints.items()}
    what = GLib.Variant("(susssasa{sv}i)", (app, 0, icon, title, text, list(actions), hints, 0))
    return bus.call_sync(*place, "Notify", what, None, Gio.DBusCallFlags.NONE, -1, None)[0]
def early():
    print("early", notify("Mail", "Lunch?", "Said before the panel was there. Who comes along at twelve?", ("yes", "Yes", "no", "No")), flush=True)
def late():
    notify("Battery", "Battery almost empty", "The computer <b>goes to sleep</b> soon", icon="battery-010", urgency=GLib.Variant("y", 2))
    red = bytes((200 if (x // 8 + y // 8) % 2 else 40, 60, 90)[c] for y in range(64) for x in range(64) for c in range(3))
    notify("Photos", "A new picture", "<script>x</script>64 points wide", image_data=GLib.Variant("(iiibiiay)", (64, 64, 192, False, 8, 3, red)))
    print("all", flush=True)
def job():
    hints = {"title": GLib.Variant("s", "Copying a big folder"), "destUrl": GLib.Variant("s", "file:///tmp"), "totalBytes": GLib.Variant("t", 4 << 30)}
    path = bus.call_sync(place[0], "/JobViewServer", "org.kde.JobViewServerV2", "requestView", GLib.Variant("(sia{sv})", ("org.kde.dolphin", 3, hints)), None, Gio.DBusCallFlags.NONE, -1, None)[0]
    news = {"processedBytes": GLib.Variant("t", 3 << 29), "percent": GLib.Variant("u", 37), "speed": GLib.Variant("t", 90 << 20)}
    bus.call_sync(place[0], path, "org.kde.JobViewV3", "update", GLib.Variant("(a{sv})", (news,)), None, Gio.DBusCallFlags.NONE, -1, None)
globals()[sys.argv[1]]()
loop.run()
PY
python3 -I /tmp/say.py early > /tmp/early 2>&1 &
ok "a program doesn't wait for the panel" until_ok grep -q early /tmp/early
LD_PRELOAD=/usr/lib/saphirre/libsaphirre_panel_names.so plasmashell --no-respawn > "$OUT/$TAG-shell.log" 2>&1 & panel=$!
until_ok qdbus6 org.kde.plasmashell /PlasmaShell
ok "the panel has its own names" until_ok runs org.saphirre.panel.Notifications plasmashell
ok "ours has the real ones" runs org.freedesktop.Notifications saphirre/notices
ok "and those for jobs" runs org.kde.JobViewServer saphirre/notices
ok "programs that the panel starts don't get our library" sh -c "! LD_PRELOAD=/usr/lib/saphirre/libsaphirre_panel_names.so env | grep -q panel_names"
shot early 4
python3 -I /tmp/say.py late > /tmp/heard 2>&1 &
python3 -I /tmp/say.py job > /tmp/job 2>&1 &
until_ok grep -q all /tmp/heard
shot popups 3
# The "Yes" button of the question. CLICK says where it is if this changes.
at=${CLICK:-1502 512}
input click $at
ok "the program hears of the click" until_ok grep -q "ActionInvoked.*yes" /tmp/early
ok "and that it's over" until_ok grep -q "NotificationClosed.*3" /tmp/early
shot clicked 1
ok "the job is still there" sh -c "gdbus call --session --dest org.freedesktop.Notifications --object-path /org/saphirre/Notices --method org.saphirre.Notices1.Jobs | grep -q 'Copying a big folder'"
# The panel ends and starts again.
kill $panel; wait $panel 2>/dev/null
LD_PRELOAD=/usr/lib/saphirre/libsaphirre_panel_names.so plasmashell --no-respawn > "$OUT/$TAG-shell-2.log" 2>&1 & panel=$!
until_ok runs org.saphirre.panel.Notifications plasmashell
shot again 5
ok "ours is the same as before" kill -0 $ours
echo "$(grep -E '^(Private|Rss)' /proc/$ours/smaps_rollup | tr -s ' ' | tr '\n' ' ')" "$(cut -d' ' -f14,15 /proc/$ours/stat) hundredths of a second"
kill $ours
