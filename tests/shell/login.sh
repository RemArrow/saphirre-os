# The window of the login screen, ours and KDE's. Run with LOGIN=1 NO_SHELL=1 OWN_FACET=1 LIMIT=300. The service behind it is made up, and so is the login service.
#   WHO=ours|kde    only one of them
ok() { local what=$1; shift; if "$@"; then echo "ok    $what"; else echo "FAIL  $what"; fi; }
until_ok() { for _ in $(seq 80); do "$@" && return; sleep 0.1; done; return 1; }
cat > /tmp/made-up.py <<'P'
"""The service for logins: one password is right, and it writes down what the window wants."""
import json, os, socket, struct, sys, threading
from gi.repository import Gio, GLib
path = "/tmp/login-socket"
if os.path.exists(path): os.remove(path)
listener = socket.socket(socket.AF_UNIX); listener.bind(path); listener.listen()
def note(*what): open("/tmp/wishes", "a").write(" ".join(map(str, what)) + "\n")
def read(s, n):
    data = b""
    while len(data) < n:
        more = s.recv(n - len(data))
        if not more: raise EOFError
        data += more
    return data
number = lambda s: struct.unpack(">I", read(s, 4))[0]
def text(s):
    n = number(s)
    return "" if n == 0xffffffff else read(s, n).decode("utf-16-be")
def says(t):
    t = t.encode("utf-16-be")
    return struct.pack(">II", 2, len(t)) + t
def serve(s):
    try:
        while True:
            if number(s) == 0:
                note("hello"); continue
            user, password, kind, session = text(s), text(s), number(s), text(s)
            note("login", user, password, kind, session)
            threading.Event().wait(0.5)
            if password == "long":
                s.sendall(struct.pack(">I", 1) + says("Please wait. " * 150))
            elif password in ("right", ""):
                s.sendall(struct.pack(">I", 0))
            else:
                s.sendall(struct.pack(">I", 1) + (says("The account is locked due to 3 failed logins.") if password == "locked" else b""))
    except EOFError:
        note("closed")
def accept():
    while True:
        s, _ = listener.accept(); threading.Thread(target=serve, args=(s,), daemon=True).start()
threading.Thread(target=accept, daemon=True).start()
can = ["CanPowerOff", "CanReboot", "CanSuspend", "CanHibernate", "CanHybridSleep", "CanSuspendThenHibernate", "CanMultiSession"]
does = ["PowerOff", "Reboot", "Suspend", "Hibernate"]
xml = "".join(f'<method name="{m}"><arg type="s" direction="out"/></method>' for m in can)
xml += "".join(f'<method name="{m}"><arg type="b" direction="in"/></method>' for m in does)
xml += '<method name="ListInhibitors"><arg type="a(ssssuu)" direction="out"/></method>'
node = Gio.DBusNodeInfo.new_for_xml(f'<node><interface name="org.freedesktop.login1.Manager">{xml}</interface></node>')
def call(bus, who, path, interface, method, given, reply):
    if method in can:
        reply.return_value(GLib.Variant("(s)", ("no" if method == "CanHibernate" else "yes",)))
    elif method == "ListInhibitors":
        busy = [("shutdown", "Saphirre Updates", "Installing 12 packages", "block", 0, 7)] if os.path.exists("/tmp/busy") else []
        reply.return_value(GLib.Variant("(a(ssssuu))", (busy,)))
    else:
        note(method); reply.return_value(None)
bus = Gio.bus_get_sync(Gio.BusType.SYSTEM)
bus.register_object("/org/freedesktop/login1", node.interfaces[0], call, None, None)
Gio.bus_own_name_on_connection(bus, "org.freedesktop.login1", 0, None, None)
GLib.MainLoop().run()
P
# The window reads passwd, and only the made-up service sees the answers.
# This also works in a preview with just one mapped user.
printf 'anna:x:1500:1500:Anna Example,,555:/home/anna:/bin/bash\nben:x:1501:1501:Ben:/home/ben:/bin/bash\ncarl::1502:1502::/home/carl:/bin/bash\n' >> /etc/passwd
mkdir -p /usr/share/wayland-sessions; cp /usr/share/saphirre/plasma.desktop /usr/share/wayland-sessions/
printf '[Desktop Entry]\nName=Another One\nExec=/usr/bin/true\n' > /usr/share/wayland-sessions/another.desktop
export DBUS_SYSTEM_BUS_ADDRESS=$(dbus-daemon --session --fork --print-address) SDDM_SOCKET=/tmp/login-socket
export HOME=/tmp/login-home XDG_CONFIG_HOME=/tmp/login-home/.config XDG_STATE_HOME=/tmp/login-home/.local/state; mkdir -p "$XDG_CONFIG_HOME" "$XDG_STATE_HOME"
python3 /tmp/made-up.py & until_ok test -S /tmp/login-socket; sleep 0.3
wishes() { tr '\n' ';' < /tmp/wishes; : > /tmp/wishes; }
expect() { # NAME WISH
  until_ok grep -qF -- "$2" /tmp/wishes; ok "$1: $(tr '\n' ';' < /tmp/wishes)" grep -qF -- "$2" /tmp/wishes; : > /tmp/wishes
}
# The window turns the screens off itself, five minutes after the last key.
dark() { kscreen-doctor --dpms off > /dev/null 2>&1; sleep 1; }
start() { : > /tmp/wishes; "$@" > /tmp/log 2>&1 & pid=$!; until_ok grep -q hello /tmp/wishes || { echo "FAIL  it doesn't start"; cat /tmp/log; }; sleep "${WAIT:-1.5}"; : > /tmp/wishes; }
stop() { kill $pid; wait $pid 2>/dev/null; grep -v "^$" /tmp/log | cut -c1-220 | sort | uniq -c | head -20; }
memory() { awk '/^Private/ {p += $2} /^Pss:/ {s = $2} END {print p " kB of its own, " s " kB with its part of what it shares"}' /proc/$1/smaps_rollup; }
if [[ ${WHO:-ours} == ours ]]; then
  start /usr/lib/saphirre/login-window
  shot ours-begin; memory $pid
  input type wrong -- key enter -- key enter right; sleep 0.2; shot ours-busy; expect "a wrong password" "login anna wrong 1 plasma.desktop"; sleep 0.8; shot ours-wrong
  input type long -- key enter; sleep 1; expect "a long message" "login anna long"; shot ours-long
  input type locked -- key enter; sleep 1.5; expect "a locked account" "login anna locked"; shot ours-locked
  sleep 5; shot ours-locked-still
  input key right; sleep 0.8; shot ours-ben; input type xx -- key backspace backspace -- key right; sleep 0.8; shot ours-carl; input key enter; expect "no password" "login carl  1 plasma.desktop"; sleep 0.5; shot ours-welcome
  stop; cat "$XDG_STATE_HOME/plasma-login-greeterstaterc"
  sed -i 's/carl/ben/g' "$XDG_STATE_HOME/plasma-login-greeterstaterc"
  start /usr/lib/saphirre/login-window; shot ours-again
  input key esc; sleep 1; shot ours-clock; input move 300 300; sleep 0.5; input move 340 300; sleep 0.8; shot ours-moved; input key esc; sleep 1
  input type right; sleep 0.5; shot ours-typed; input key ctrl+a -- type right -- key enter; expect "typing wakes it up" "login ben right"
  stop
  # A right password is the last thing that the window hears, so these are wrong ones. Ben is the one who was here last.
  start /usr/lib/saphirre/login-window
  in_dark() { dark; input "$@" -- type wrong -- key enter; expect "$what" "login ben wrong"; sleep 2; }
  clock() { input key esc; sleep 1; }
  clock; what="typing wakes the screens up, and the first letter counts" in_dark wait 0
  what="also with the card behind the dark" in_dark wait 0
  clock; what="Escape in the dark, the password" in_dark key esc -- wait 0.5
  clock; what="a space in the dark, the password" in_dark key space -- wait 0.5
  # With the screens on, too, a key that is held down only wakes the window.
  clock; input hold space -- wait 1.5; sleep 0.5; input type wrong -- key enter; expect "a held space only wakes it up" "login ben wrong"; sleep 2
  clock; : > /tmp/wishes; input hold enter -- wait 1.5; sleep 1.5; ok "a held Enter tries no password: $(cat /tmp/wishes)" test ! -s /tmp/wishes
  stop
  touch /tmp/busy; start /usr/lib/saphirre/login-window; input click 705 605; sleep 1; shot ours-blocked; ok "nothing happens while it is blocked: $(cat /tmp/wishes)" test ! -s /tmp/wishes; rm /tmp/busy
  stop
  printf '[Greeter]\nPreselectedUser=anna\nPreselectedSession=another.desktop\nShowClock=false\n[Greeter][Wallpaper][org.kde.image][General]\nImage=file:///usr/share/wallpapers/Next/\n' > /etc/plasmalogin.conf
  start /usr/lib/saphirre/login-window; shot ours-settings; input type right -- key enter; expect "the settings" "login anna right 1 another.desktop"
  stop; rm /etc/plasmalogin.conf
  for i in $(seq 8); do echo "more$i:x:160$i:160$i::/home/more$i:/bin/bash" >> /etc/passwd; done
  start /usr/lib/saphirre/login-window; shot ours-many; input type right -- key enter; expect "many users" "login ben right"
  stop; rm "$XDG_STATE_HOME/plasma-login-greeterstaterc"
  start /usr/lib/saphirre/login-window; input key esc; sleep 0.5; input type ben -- key enter -- type right -- key enter; expect "many users, and nobody was here" "login ben right"
  stop; rm -f "$XDG_STATE_HOME/plasma-login-greeterstaterc"
  start /usr/lib/saphirre/login-window; input key esc; sleep 1; dark; input type ben -- key enter -- type right -- key enter; expect "a name in the dark" "login ben right"
  stop
  printf '[Greeter]\nPreselectedUser=anna\n' > /etc/plasmalogin.conf
  mkdir -p /home/more1; mkfifo /home/more1/.face.icon
  # A user whose picture can't be read mustn't hold up the login screen.
  (sleep 5; timeout 1 sh -c 'echo x > /home/more1/.face.icon') &
  start /usr/lib/saphirre/login-window; shot ours-many-chosen; input type right -- key enter; expect "many users with a preselection" "login anna right"
  stop; rm /etc/plasmalogin.conf
  sed -i '/^more[1-8]:x:160[1-8]:/d' /etc/passwd
  localedef -i de_DE -f UTF-8 de_DE.UTF-8
  LC_ALL=de_DE.UTF-8 LANGUAGE=de start /usr/lib/saphirre/login-window; shot ours-german; stop
fi
if [[ ${WHO:-kde} == kde ]]; then
  /usr/bin/plasma-login-wallpaper >/dev/null 2>&1 & paper=$!
  start /usr/lib/plasma-login-greeter; shot kde-begin; memory $pid; memory $paper; input key ctrl; sleep 1; shot kde-awake
  input type wrong -- key enter; expect "a wrong password" "login anna wrong 1 plasma.desktop"; sleep 0.8; shot kde-wrong
  input type right -- key enter; expect "a right password" "login anna right"; sleep 1; stop; kill $paper
  cat "$XDG_STATE_HOME/plasma-login-greeterstaterc"
fi
