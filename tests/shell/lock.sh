# The lock screen, ours and KDE's, with the same keys and passwords. Run with NO_SHELL=1 OWN_FACET=1 LIMIT=400. The pictures have to be the same.
#   WHO=ours|kde    only one of them      OUTPUTS=2    two screens, and one of them goes away and comes back
ok() { local what=$1; shift; if "$@"; then echo "ok    $what"; else echo "FAIL  $what"; fi; }
until_ok() { for _ in $(seq 80); do "$@" && return; sleep 0.1; done; return 1; }
cat > /tmp/look.py <<'P'
"""look.py same A B: are two pictures the same? look.py time PROGRAM...: when it covers the screen, in ms."""
import os, re, subprocess, sys, time
if sys.argv[1] == "same":
    import gi
    gi.require_version("GdkPixbuf", "2.0")
    from gi.repository import GdkPixbuf
    a, b = (GdkPixbuf.Pixbuf.new_from_file(f) for f in sys.argv[2:])
    def far(a, b):
        x, y = a.get_pixels(), b.get_pixels()
        return [abs(p - q) for p, q in zip(x, y) if p != q] if len(x) == len(y) else [255]
    # Text gets coloured or grey edges, depending on the moment in which it appears, and KDE's worker is there earlier. In a small
    # picture, both are the same: 20 at most, and 45 if a word is only one pixel further to the right.
    small = [p.scale_simple(p.get_width() // 4, p.get_height() // 4, GdkPixbuf.InterpType.BILINEAR) for p in (a, b)]
    all, blurred = far(a, b), max(far(*small), default=0)
    if all: print(f"      {len(all)} values are different, by {max(all)} at most, and by {blurred} in a small picture")
    sys.exit(blurred > 30)
else:
    day = 86400 * 10**6
    start = time.time_ns() // 1000 % day
    with open("/tmp/wire", "w") as log:
        p = subprocess.Popen(sys.argv[2:], stdout=subprocess.PIPE, stderr=log, env={**os.environ, "WAYLAND_DEBUG": "client"})
        p.stdout.readline()
        said = time.time_ns() // 1000 % day
        time.sleep(2)
        p.terminate()
        p.wait()
    surface = None
    for line in open("/tmp/wire", errors="replace"):
        # A window with a role that covers the screen, and then its first picture
        if m := re.search(r"get_layer_surface\(new id \S+, (wl_surface[#@]\d+)", line): surface = m[1]
        if surface and f"{surface}.attach(wl_buffer" in line:
            hours, minutes, seconds = re.match(r"\[(\d+):(\d+):([\d.]+)\]", line).groups()
            at = round((int(hours) * 3600 + int(minutes) * 60 + float(seconds)) * 10**6)
            print(f"{(at - start) % day // 1000} ms until the first picture, {(said - start) % day // 1000} ms until the line")
            break
P
gcc -O2 -shared -fPIC -o /tmp/clock.so /src/tests/services/clock.c
gcc -shared -fPIC -o /usr/lib/security/questions.so /src/crates/lock-window/tests/questions.c
python3 -c 'open("/tmp/clock", "wb").write((1800000000 * 10**9).to_bytes(8, "little"))'
echo root:right | chpasswd
# A cursor that blinks is a different one in each picture.
kwriteconfig6 --file kdeglobals --group KDE --key CursorBlinkRate 0
# The compositor isn't locked here, so Ctrl+F10 is its own shortcut too: it shows all windows, and that view takes the keys.
qdbus6 org.kde.KWin /Effects org.kde.kwin.Effects.unloadEffect windowview
# No pause after a wrong password, so that both show the message at the same time.
quick='auth required pam_unix.so nodelay nullok'; echo "$quick" > /etc/pam.d/kde; echo 'auth required questions.so unavailable' > /etc/pam.d/kde-fingerprint
program() { [[ $1 == ours ]] && echo /usr/lib/saphirre/lock-window || echo /usr/lib/kscreenlocker_greet; }
start() { # WHO [VARIABLE=...]
  local who=$1; shift
  env LD_PRELOAD=/tmp/clock.so CLOCK=/tmp/clock "$@" $(program $who) ${OPTIONS:---immediateLock} > /tmp/out 2> /tmp/log & pid=$!
  until_ok grep -q "^Locked at " /tmp/out || { echo "FAIL  $who doesn't start"; cat /tmp/log; }; sleep "${WAIT:-2.5}"
}
gone() { ! kill -0 $pid 2>/dev/null; }
opens() { until_ok gone || kill -KILL $pid; wait $pid; local code=$?; ok "$1" test $code = 0; }
stays() { sleep 1.5; if gone; then echo "FAIL  $1: it's gone"; else echo "ok    $1"; fi; }
complaints() { grep -v "^$" /tmp/log | cut -c1-200 | sort | uniq -c | sed "s/^/$1/" | head -12; }
memory() { # WHAT
  for p in $pid $(ps --ppid $pid -o pid=); do awk -v w="$1 $(tr '\0' ' ' < /proc/$p/cmdline | cut -c1-40)" '/^Private/ {p += $2} /^Pss:/ {s = $2} END {print "      " w ": " p " kB of its own, " s " kB with its part of what it shares"}' /proc/$p/smaps_rollup; done
}
for who in ${WHO:-ours kde}; do
  echo "== $who"
  start $who; shot $who-idle; memory "$who, nobody there"
  # The click brings the keyboard along: nothing is locked here, and KDE's window sometimes doesn't have it by itself.
  input click 100 100 -- key ctrl; sleep 1; shot $who-awake; memory "$who, awake"
  input type wrong; sleep 0.5; shot $who-typed; input key enter; sleep 1.2; shot $who-refused
  stays "$who: a wrong password"; sleep 2.5
  input type right -- key enter; opens "$who: the right password after a wrong one"; complaints $who
  start $who; input type right -- key enter; opens "$who: typing wakes it up, and the first letter counts"
  echo 'auth required questions.so two' > /etc/pam.d/kde
  start $who; input key ctrl; sleep 1; shot $who-question; input type wrong -- key enter; stays "$who: a wrong answer"; kill $pid; wait $pid; ok "$who: the end from outside" test $? = 1
  passwd -d root > /dev/null; echo "$quick" > /etc/pam.d/kde
  start $who; input key ctrl; sleep 1; shot $who-nobody; stays "$who: without a password, somebody has to press the button"
  input key enter; opens "$who: without a password"
  echo root:right | chpasswd; echo "$quick" > /etc/pam.d/kde
  start $who QT_QUICK_BACKEND=software; input key ctrl; sleep 1; shot $who-software; input type right -- key enter; opens "$who: without the graphics card"
done
if [[ -z ${WHO:-} ]]; then
  for picture in idle awake typed refused question nobody software; do
    ok "the same picture: $picture" python3 /tmp/look.py same "$OUT/$TAG-ours-$picture.png" "$OUT/$TAG-kde-$picture.png"
  done
  for _ in 1 2 3; do for who in kde ours; do echo "      $who: $(python3 /tmp/look.py time $(program $who) --immediateLock)"; done; done
fi
if [[ ${WHO:-ours} == ours ]]; then
  # A key that is held down only wakes the hidden screen. PAM notes each password that it was given.
  printf '#!/bin/sh\necho x >> /tmp/tried\n' > /tmp/tried.sh; chmod +x /tmp/tried.sh
  printf '%s\nauth optional pam_exec.so /tmp/tried.sh\n' "$quick" > /etc/pam.d/kde
  start ours; input hold space -- wait 1.5; sleep 0.5; input type right -- key enter; opens "a held space only wakes it up"
  start ours; : > /tmp/tried; input hold enter -- wait 1.5; sleep 1.5; ok "a held Enter tries no password: $(wc -l < /tmp/tried) tries" test ! -s /tmp/tried
  input type right -- key enter; opens "and then it takes the right one"
  echo "$quick" > /etc/pam.d/kde
  # Themes with mistakes
  theme=~/.local/share/plasma/shells/broken; mkdir -p $theme/contents/lockscreen
  echo '{"KPackageStructure": "Plasma/Shell", "KPlugin": {"Id": "broken", "Name": "Broken"}, "X-Plasma-APIVersion": "2"}' > $theme/metadata.json
  cp ~/.config/plasmashellrc /tmp/before 2>/dev/null; kwriteconfig6 --file plasmashellrc --group Shell --key ShellPackage broken
  echo 'import QtQuick; Item { something: nobody.knows }' > $theme/contents/lockscreen/LockScreen.qml
  start ours; shot ours-plain; input type wrong -- key enter; sleep 1; shot ours-plain-refused; input type right -- key enter; opens "a theme that doesn't load"
  echo 'import QtQuick; Rectangle { color: "darkred" }' > $theme/contents/lockscreen/LockScreen.qml
  start ours; input type right -- key enter; stays "a theme without a place for the password"; input key ctrl+f10; sleep 0.5; shot ours-key; input type right -- key enter; opens "Ctrl+F10 helps"
  if [[ -f /tmp/before ]]; then cp /tmp/before ~/.config/plasmashellrc; else rm ~/.config/plasmashellrc; fi
fi
if [[ ${OUTPUTS:-1} == 2 ]]; then
  for who in ${WHO:-ours kde}; do
    # With the mouse on it and a letter in the field, the card stays. Without, it goes after ten seconds, and on a busy
    # computer that is before the last picture.
    start $who; input move $((W / 2)) 200 -- move $((W / 2 + 9)) 200 -- type x; sleep 1; shot $who-two
    kscreen-doctor output.Virtual-1.disable > /dev/null 2>&1; sleep 1.5; shot $who-one; kscreen-doctor output.Virtual-1.enable > /dev/null 2>&1; sleep 2; shot $who-back
    stays "$who: a screen goes and comes"
    # Here, the compositor isn't locked, and KDE's window doesn't ask for the keyboard again. The desktop may get the keys.
    if [[ $who == ours ]]; then input key ctrl+a -- type right -- key enter; opens "$who: the right password after that"; else kill $pid; wait $pid; fi
  done
  [[ -n ${WHO:-} ]] || for picture in two one back; do ok "the same picture: $picture" python3 /tmp/look.py same "$OUT/$TAG-ours-$picture.png" "$OUT/$TAG-kde-$picture.png"; done
fi
