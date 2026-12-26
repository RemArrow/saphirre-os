# What programs in a sandbox ask for: settings, a window to open files, staying awake. KDE's portal only runs for windows,
# and GTK's not at all.
ok() { if "${@:2}"; then echo "ok    $1"; else echo "FAIL  $1"; fi; }
until_ok() { for _ in {1..80}; do "$@" 2>/dev/null && return; sleep 0.1; done; return 1; }
front=(--session --dest org.freedesktop.portal.Desktop --object-path /org/freedesktop/portal/desktop)
back=(--session --dest org.freedesktop.impl.portal.desktop.saphirre --object-path /org/freedesktop/portal/desktop)
ask() { gdbus call "${front[@]}" --method "org.freedesktop.portal.$1" "${@:2}" 2>&1; }
says() { local wanted=$1; shift; local got; got=$("$@"); [[ $got == *"$wanted"* ]] || { echo "      $got"; return 1; }; }
heard() { grep -q "$1" /tmp/news; }
kde() { pgrep -f '^/usr/lib/xdg-desktop-portal-kde' >/dev/null; }
no_kde() { ! kde; }
gdbus monitor --session --dest org.freedesktop.portal.Desktop > /tmp/news & sleep 0.5
gdbus monitor --session --dest org.freedesktop.impl.portal.desktop.saphirre > /tmp/own-news & sleep 0.5
plasma-apply-colorscheme BreezeLight >/dev/null 2>&1
ok "light" until_ok says "uint32 2" ask Settings.ReadOne org.freedesktop.appearance color-scheme
ok "light for GTK, too" until_ok says "prefer-light" ask Settings.ReadOne org.gnome.desktop.interface color-scheme
ok "settings of KDE and GTK" says "gtk-theme" ask Settings.ReadAll "['org.gnome.desktop.interface', 'org.kde.kdeglobals.General']"
ok "all parts are there" says "<uint32 6>" gdbus call "${front[@]}" --method org.freedesktop.DBus.Properties.Get org.freedesktop.portal.ScreenCast version
ok "without KDE's program" no_kde
ok "without GTK's program" sh -c "! pgrep -f ^/usr/lib/xdg-desktop-portal-gtk"
ok "nobody finds out where we are" says "Location services disabled" ask Location.CreateSession "{}"
plasma-apply-colorscheme BreezeDark >/dev/null 2>&1
ok "it gets dark" until_ok heard "color-scheme.*uint32 1"
ok "dark for GTK, too" until_ok says "prefer-dark" ask Settings.ReadOne org.gnome.desktop.interface color-scheme
ok "dark" says "uint32 1" ask Settings.ReadOne org.freedesktop.appearance color-scheme
# A window comes from KDE's program.
cat > /tmp/ask.py <<'PY'
from gi.repository import Gio, GLib
bus, loop = Gio.bus_get_sync(Gio.BusType.SESSION), GLib.MainLoop()
def answer(bus, sender, path, interface, member, what):
    print("answer", what[0], flush=True)
    loop.quit()
bus.signal_subscribe(None, "org.freedesktop.portal.Request", "Response", None, None, Gio.DBusSignalFlags.NONE, answer)
bus.call_sync("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.FileChooser", "OpenFile",
              GLib.Variant("(ssa{sv})", ("", "A file for a sandbox", {})), None, Gio.DBusCallFlags.NONE, -1)
loop.run()
PY
python3 -I /tmp/ask.py > /tmp/asked 2>&1 &
ok "KDE's program for the window" until_ok kde
shot files 2.5
input key esc
ok "nothing chosen" until_ok grep -q "answer 1" /tmp/asked
# This one is gone as soon as it has asked, and so should its window.
ask FileChooser.OpenFile "" "A window without a program" "{}"
shot gone 2
# A program in a sandbox: it finds this file in its root folder.
mkdir -p /tmp/box $XDG_RUNTIME_DIR/.flatpak/4711
for i in /*; do
  if [[ -L $i ]]; then cp -a "$i" /tmp/box; elif [[ -d $i && $i != /tmp ]]; then mkdir -p "/tmp/box$i"; mount --rbind "$i" "/tmp/box$i"; fi
done
mkdir -p /tmp/box/tmp; printf '[Application]\nname=org.example.Box\nruntime=x\n' > /tmp/box/.flatpak-info
sleep 0.5; : > /tmp/own-news
chroot /tmp/box kwrite >/tmp/kwrite 2>&1 &
state() { gdbus call "${back[@]}" --method org.freedesktop.impl.portal.Background.GetAppState; }
ok "a program in a sandbox" until_ok says "'org.example.Box': <uint32 2>" state
ok "somebody hears about it" until_ok grep -q RunningApplicationsChanged /tmp/own-news
sleep 1; : > /tmp/own-news
konsole >/dev/null 2>&1 & other=$!
ok "a program without one" until_ok says "org.kde.konsole" state
says "'org.example.Box': <uint32 1>" state && echo "ok    another window is the active one"
kill $other; sleep 1
ok "nobody hears about others" sh -c "! grep -q RunningApplicationsChanged /tmp/own-news"
pkill -f "^kwrite"
ok "its last window" until_ok grep -q RunningApplicationsChanged /tmp/own-news
ok "it's gone" sh -c "! gdbus call ${back[*]} --method org.freedesktop.impl.portal.Background.GetAppState | grep -q Box"
rm -r $XDG_RUNTIME_DIR/.flatpak/4711
p=$(pgrep -f ^/usr/lib/saphirre/portal)
echo "$(grep -E '^(Private|Rss)' /proc/$p/smaps_rollup | tr -s ' ' | tr '\n' ' ')" "$(cut -d' ' -f14,15 /proc/$p/stat) hundredths of a second"
p=$(pgrep -f '^/usr/lib/xdg-desktop-portal-kde') && echo "KDE's: $(grep -E '^(Private|Rss)' /proc/$p/smaps_rollup | tr -s ' ' | tr '\n' ' ')" "$(cut -d' ' -f14,15 /proc/$p/stat)"
