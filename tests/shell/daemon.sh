# Our stand-in for KDE's kded6 in the real desktop (1600x900, default rice). The bus starts it when somebody calls it.
ok() { if "${@:2}"; then echo "ok    $1"; else echo "FAIL  $1"; fi; }
kded() { busctl --user call org.kde.kded6 "$1" "${@:2}" 2>&1; }
has() { kded /kded org.kde.kded6 loadedModules | grep -q "\"$1\""; }
sleep 4
# The preview has neither a bus for the system nor sound for programs that know PulseAudio. The desktop has started ours already.
mkdir -p /run/dbus; dbus-daemon --system --fork --nopidfile
pipewire-pulse >/dev/null 2>&1 & wait_for pactl info
pkill -f ^/usr/lib/saphirre/modules; sleep 1
kded /kded org.kde.kded6 loadedModules >/dev/null; sleep 3
echo "runs: $(kded /kded org.kde.kded6 loadedModules)"
program="$(busctl --user status org.kde.kded6 | sed -n 's/^PID=//p')"
ok "it's ours" [ "$(readlink "/proc/$program/exe")" = /usr/lib/saphirre/modules ]
ok "nobody else" sh -c '! pgrep -x kded6'
ok "no program for others" sh -c '! pgrep -f ^/usr/lib/saphirre/guests'
for one in networkmanagement audioshortcutsservice bluedevil gtkconfig devicenotifications printmanager; do ok "$one" has $one; done
ok "nobody needs this yet" sh -c '! busctl --user call org.kde.kded6 /kded org.kde.kded6 loadedModules | grep -q soliduiserver'
kded /modules/soliduiserver org.freedesktop.DBus.Peer Ping >/dev/null
ok "a call starts it" has soliduiserver
# The keys for the volume, with a picture of what the desktop shows
volume() { wpctl get-volume @DEFAULT_AUDIO_SINK@; }
pactl load-module module-null-sink sink_name=out >/dev/null; pactl set-default-sink out; sleep 0.5; wpctl set-volume @DEFAULT_AUDIO_SINK@ 40%; sleep 1
before="$(volume)"; input key volumeup; shot volume 0.5; after="$(volume)"
echo "volume: $before, then $after"
ok "louder" [ "$before" != "$after" ]
# System Settings asks it for its list, and shows the page for GTK programs only if that part runs.
kcmshell6 kcm_kded >/dev/null 2>&1 & shot services 7; input click 1090 449; shot stopped 1.5
ok "the page can stop one" sh -c '! busctl --user call org.kde.kded6 /kded org.kde.kded6 loadedModules | grep -q accentcolor'
pkill -x kcmshell6; sleep 1
systemsettings kcm_style >/dev/null 2>&1 & shot style 7; pkill -x systemsettings; sleep 1
# It ends when it's told to, and then the next call starts it again.
kill "$program"; sleep 1.5
ok "it has ended" [ ! -e "/proc/$program" ]
kded /kded org.kde.kded6 loadedModules >/dev/null; sleep 1
ok "it's back" has statusnotifierwatcher
