# The compositor locks the screen by itself and starts our lock window. Run with LOCKS=1 NO_SHELL=1 OWN_FACET=1 LIMIT=400.
#   OUTPUTS=2    two screens, and somebody clicks on either, or unplugs one in the dark
ok() { local what=$1; shift; if "$@"; then echo "ok    $what"; else echo "FAIL  $what"; fi; }
until_ok() { for _ in $(seq 100); do "$@" && return; sleep 0.1; done; return 1; }
saver() { qdbus6 org.freedesktop.ScreenSaver /ScreenSaver "$@" 2>&1; }
locked() { [[ $(saver GetActive) == true ]]; }
open() { [[ $(saver GetActive) == false ]]; }
window() { pgrep -x lock-window > /dev/null; }
theirs() { pgrep -x kscreenlocker_g > /dev/null; }
echo root:right | chpasswd
echo 'auth required pam_unix.so nodelay nullok' > /etc/pam.d/kde
kwriteconfig6 --file kdeglobals --group KDE --key CursorBlinkRate 0
kwrite /etc/os-release > /dev/null 2>&1 & sleep 3; shot before
ok "open at first" open
saver Lock; ok "locked" until_ok locked; ok "our window runs" until_ok window; sleep 3; shot locked
input type wrong -- key enter; sleep 2; ok "a wrong password keeps it locked" locked
input type right -- key enter; ok "the right password opens it" until_ok open; sleep 1; shot open; ok "our window is gone" until_ok eval '! window'
saver Lock; until_ok window; sleep 2; pkill -KILL -x lock-window; sleep 0.3; shot killed; ok "still locked after its end" locked
ok "a new window comes" until_ok window; sleep 3; shot again
input type right -- key enter; ok "and opens" until_ok open
# Escape turns the screens off, and the power service does so after a while. The key that turns them on again is the first letter
# of the password, as it is while they are on. Escape again and a space only turn them on.
after() { # WHAT COMMAND...: does this while it's locked, and then somebody types the password
  local what=$1; shift
  saver Lock > /dev/null; until_ok window; sleep 2.5; "$@"; ${TYPES:-slowly}; ok "$what" until_ok open
  open || { sleep 2; slowly; ok "      only the second time" until_ok open; }
  open || { sleep 2; slowly; ok "      only the third time" until_ok open; }
}
slowly() { input type right -- key enter; }
# All keys at once, as they come when the computer is busy
rushed() { python3 -Bc 'import sys, time; sys.path.insert(0, "/src/tests/shell"); from input import Input; one, rest = Input(), time.sleep; time.sleep = lambda s: None; one.type("right"); one.key("enter"); rest(0.3)'; }
off() { kscreen-doctor --dpms off > /dev/null 2>&1; sleep 1; }
after "Escape, and the password at once" input key esc
after "Escape, and the password a second later" input key esc -- wait 1
after "a few letters, Escape, the password" input type wro -- wait 0.5 -- key esc -- wait 1
after "a wrong password, Escape, the right one" input type wrong -- key enter -- wait 1.5 -- key esc -- wait 1
after "Escape twice, the password" input key esc -- wait 0.5 -- key esc -- wait 1
after "Escape three times, the password" input key esc -- wait 0.5 -- key esc -- wait 0.5 -- key esc -- wait 1
after "Escape, a space, the password" input key esc -- wait 1 -- key space -- wait 1
after "screens that something else turned off, the password" off
# The card goes after ten seconds. Letters bring it back on the screen that has the keyboard, wherever the mouse is.
after "a wrong password, 14 seconds, the right one" input type wrong -- key enter -- wait 14
TYPES=rushed after "a wrong password, 14 seconds, the right one quickly" input type wrong -- key enter -- wait 14
no_mouse() { pkill -f "input.py wait 1000"; sleep 1; }
after "no mouse, the password" no_mouse
TYPES=rushed after "no mouse, the password quickly, and a mouse comes" sleep 0
after "no mouse, Escape, the password" input key esc -- wait 1
python3 /src/tests/shell/input.py wait 1000 & sleep 1
if [[ ${OUTPUTS:-1} == 2 ]]; then
  for x in $((W / 2)) $((W + W / 2)); do after "a click at $x, Escape, the password" input click $x 200 -- wait 0.5 -- key esc -- wait 1; done
  TYPES=true after "the password on one screen, the mouse to the other, Enter" input click $((W / 2)) 200 -- type right -- wait 0.5 -- move $((W + W / 2)) $((H / 2)) -- wait 0.5 -- key enter
  unplugged() { input key esc -- wait 1; kscreen-doctor output.Virtual-1.disable > /dev/null 2>&1; sleep 1.5; }
  after "Escape, a screen goes, the password" unplugged
  back() { input key esc -- wait 1; kscreen-doctor output.Virtual-1.enable > /dev/null 2>&1; sleep 1.5; }
  after "Escape, a screen comes, the password" back
fi
# Ours fails twice at once: KDE's takes over, and the screen never opens by itself.
mv /usr/lib/saphirre/lock-window /usr/lib/saphirre/lock-window.real; printf '#!/bin/sh\nexit 1\n' > /usr/lib/saphirre/lock-window; chmod +x /usr/lib/saphirre/lock-window
saver Lock; ok "KDE's takes over" until_ok theirs; ok "locked all the time" locked; sleep 3; shot theirs
input type right -- key enter; ok "KDE's opens it" until_ok open
# Exit code 0 from something that is no lock window: as with KDE's, that is what opens. Only the file's owner, root, can put it there.
mv -f /usr/lib/saphirre/lock-window.real /usr/lib/saphirre/lock-window
saver Lock; until_ok window; sleep 2; pkill -TERM -x lock-window; sleep 1; ok "ending it from outside doesn't open" locked; until_ok window; sleep 2.5
input type right -- key enter; ok "opens in the end" until_ok open
# Keys while no window is there go nowhere: the text behind the lock stays as it was.
saver Lock; until_ok window; sleep 2; pkill -KILL -x lock-window; input type zzzz; until_ok window; sleep 3
input type right -- key enter; ok "opens after keys into nothing" until_ok open; sleep 1; shot untouched
# Nothing can be started at all: the text, and locked for good. This has to be the last case.
for program in /usr/lib/saphirre/lock-window /usr/lib/kscreenlocker_greet; do printf '#!/bin/sh\nexit 1\n' > $program; chmod +x $program; done
saver Lock; sleep 4; ok "locked when nothing starts" locked; shot text; sleep 2; ok "and it stays so" locked
