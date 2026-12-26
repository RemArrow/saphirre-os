# The question before the end of a session, ours and KDE's. Run with NO_SHELL=1. The login service is made up.
ok() { local what=$1; shift; if "$@"; then echo "ok    $what"; else echo "FAIL  $what"; fi; }
until_ok() { for _ in $(seq 60); do "$@" && return; sleep 0.1; done; return 1; }
there() { busctl --user status org.kde.LogoutPrompt >/dev/null 2>&1; }
gone() { ! there; }
prompt() { busctl --user call org.kde.LogoutPrompt /LogoutPrompt org.kde.LogoutPrompt "$1"; }
cat > /tmp/made-up.py <<'P'
"""made-up.py login: the login service. made-up.py shutdown: ends sessions, but only on paper."""
import json, sys
from gi.repository import Gio, GLib
what = sys.argv[1]
state = lambda: json.load(open("/tmp/state.json"))
can = ["CanPowerOff", "CanReboot", "CanSuspend", "CanHibernate", "CanHybridSleep", "CanSuspendThenHibernate"]
does = ["PowerOff", "Reboot", "Suspend", "Hibernate"]
if what == "login":
    name, path, interface = "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager"
    xml = "".join(f'<method name="{m}"><arg type="s" direction="out"/></method>' for m in can)
    xml += "".join(f'<method name="{m}"><arg type="b" direction="in"/></method>' for m in does)
    xml += '<method name="ListInhibitors"><arg type="a(ssssuu)" direction="out"/></method>'
    xml += "".join(f'<property name="RebootTo{n}" type="{t}" access="read"/>' for n, t in (("FirmwareSetup", "b"), ("BootLoaderMenu", "t"), ("BootLoaderEntry", "s")))
else:
    name = interface = "org.kde.Shutdown"; path = "/Shutdown"
    xml = "".join(f'<method name="{m}"/>' for m in ("logout", "logoutAndShutdown", "logoutAndReboot"))
node = Gio.DBusNodeInfo.new_for_xml(f'<node><interface name="{interface}">{xml}</interface></node>')
loop = GLib.MainLoop()
def call(bus, who, path, interface, method, given, reply):
    if method in can:
        reply.return_value(GLib.Variant("(s)", (state().get(method, "yes"),)))
    elif method == "ListInhibitors":
        reply.return_value(GLib.Variant("(a(ssssuu))", ([tuple(i) for i in state().get("inhibitors", [])],)))
    else:
        open("/tmp/calls", "a").write(f"{method} {given.unpack() if given.n_children() else ''}\n")
        reply.return_value(None)
        if what == "shutdown":
            GLib.timeout_add(200, loop.quit)
def get(bus, who, path, interface, name):
    all = {"RebootToFirmwareSetup": ("b", False), "RebootToBootLoaderMenu": ("t", 2**64 - 1), "RebootToBootLoaderEntry": ("s", "")}
    kind, usual = all[name]
    return GLib.Variant(kind, state().get(name, usual))
bus = Gio.bus_get_sync(Gio.BusType.SYSTEM if what == "login" else Gio.BusType.SESSION)
bus.register_object(path, node.interfaces[0], call, get, None)
Gio.bus_own_name_on_connection(bus, name, 0, None, None)
loop.run()
P
export DBUS_SYSTEM_BUS_ADDRESS=$(dbus-daemon --session --fork --print-address)
echo '{}' > /tmp/state.json; python3 /tmp/made-up.py login & sleep 0.5
printf '[D-BUS Service]\nName=org.kde.Shutdown\nExec=/usr/bin/python3 /tmp/made-up.py shutdown\n' > /usr/local/share/dbus-1/services/org.kde.Shutdown.service
busctl --user call org.freedesktop.DBus / org.freedesktop.DBus ReloadConfig
kwriteconfig6 --file plasmashellrc --group Shell --key ShellPackage "${SHELL_PACKAGE:-org.saphirre.desktop}"
one() { # NAME PROGRAM WHAT KEY
  : > /tmp/calls; $2 >/tmp/log 2>&1 & local pid=$!
  until_ok there || { echo "FAIL  $1 doesn't start"; cat /tmp/log; return; }
  prompt "$3"; shot "$1" 1.6
  [[ $3 != promptAll ]] || { grep "^\(Rss\|Private_\(Clean\|Dirty\)\)" /proc/$pid/smaps_rollup | tr -s ' ' | tr '\n' ' '; cut -d' ' -f14,15 /proc/$pid/stat; }
  input key $4; until_ok gone || echo "FAIL  $1 doesn't end"; wait $pid; echo "RESULT $1: $? $(tr '\n' ';' < /tmp/calls)"
  sleep 0.5
}
blocked='{"inhibitors": [["shutdown:sleep", "Saphirre Updates", "Installing 12 packages", "block", 0, 7], ["sleep", "Music", "plays", "block", 0, 8]]}'
for who in ${WHO:-ours kde}; do
  [[ $who == ours ]] && program=/usr/lib/saphirre/ksmserver-logout-greeter || program=/usr/lib/ksmserver-logout-greeter
  echo '{}' > /tmp/state.json
  one $who-all $program promptAll enter
  one $who-off $program promptShutDown enter
  one $who-again $program promptReboot enter
  one $who-out $program promptLogout enter
  one $who-escape $program promptLogout esc
  echo '{"CanHibernate": "no", "RebootToFirmwareSetup": true, "CanSuspend": "na"}' > /tmp/state.json
  one $who-less $program promptAll esc
  echo '{"CanPowerOff": "no"}' > /tmp/state.json
  one $who-never $program promptAll enter
  echo "$blocked" > /tmp/state.json
  one $who-blocked $program promptShutDown enter
  one $who-blocked-all $program promptAll esc
done
echo '{}' > /tmp/state.json; prompt promptAll
ok "the bus starts ours" test "$(readlink /proc/$(busctl --user status org.kde.LogoutPrompt | sed -n 's/^PID=//p')/exe)" = /usr/lib/saphirre/ksmserver-logout-greeter
prompt promptLogout; sleep 0.5; ok "one at a time" there
input key esc; ok "Escape" until_ok gone
for program in /usr/lib/saphirre/ksmserver-logout-greeter /usr/lib/ksmserver-logout-greeter; do
  $program & until_ok there; prompt promptAll; sleep 1.5; konsole & sleep 2.5
  if there; then echo "RESULT $program: stays when another program starts"; input key esc; until_ok gone; else echo "RESULT $program: ends when another program starts"; fi
done
/usr/lib/saphirre/ksmserver-logout-greeter & pid=$!; sleep 11; ok "it doesn't wait for good" gone
