# The compositor locks the screen by itself and starts our lock window. Run with LOCKS=1 NO_SHELL=1 OWN_FACET=1 LIMIT=900.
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
cp /etc/os-release /tmp/notes; kwrite /tmp/notes > /dev/null 2>&1 & sleep 3; shot before
ok "open at first" open
kscreen-doctor --dpms off > /dev/null 2>&1; sleep 1; input type xyz -- wait 0.3 -- key ctrl+s
ok "in front of an open desktop, the key that turns the screens on does nothing else" until_ok grep -q ^yz /tmp/notes; cp /tmp/notes /tmp/behind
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
  for gap in 0 0.02 0.1; do
    TYPES=true after "the mouse goes to the other screen in the middle of the password, $gap s after a key" input click $((W / 2)) 200 -- wait 0.5 -- type ri -- wait $gap -- move $((W + W / 2)) $((H / 2)) -- type ght -- key enter
  done
  # The same with everything at once. With KWin's, more than half of these lose a letter.
  hurried() {
    input click $((W / 2)) 200 -- wait 0.5
    python3 -Bc 'import sys, time; sys.path.insert(0, "/src/tests/shell"); from input import Input; one, rest = Input(), time.sleep; time.sleep = lambda s: None; one.type("ri"); one.move(*map(float, sys.argv[1:])); one.type("ght"); one.key("enter"); rest(0.3)' $((W + W / 2)) $((H / 2))
  }
  for i in 1 2 3 4; do TYPES=true after "the mouse goes to the other screen in the middle of a hurried password ($i)" hurried; done
fi
# PAM can need a while. Its answer counts, also when the card is gone meanwhile, but not after Escape or for a password that somebody types anew.
printf 'auth required pam_unix.so nodelay nullok\nauth optional pam_exec.so quiet /usr/bin/sleep 2\n' > /etc/pam.d/kde
kwriteconfig6 --file kscreenlockerrc --group Greeter --group LnF --group General --key alwaysShowClock false
keeps() { # WHAT COMMAND...: after this, it's still locked, and the right password opens it
  local what=$1; shift
  saver Lock > /dev/null; until_ok window; sleep 2.5; "$@"; sleep 4; ok "$what" locked
  input key esc -- wait 0.5 -- type right -- key enter; ok "      and then the password" until_ok open; sleep 0.5
}
TYPES=true after "a slow check" input type right -- key enter
keeps "a slow check, Escape" input type right -- key enter -- wait 0.7 -- key esc
keeps "a slow check, a letter" input type right -- key enter -- wait 0.7 -- type x
keeps "a slow check, a letter less" input click $((W / 2)) 200 -- type right -- key enter -- wait 0.7 -- click $((W / 2)) 200 -- key shift+tab -- key backspace
keeps "a slow check, locked again" sh -c 'python3 /src/tests/shell/input.py type right -- key enter -- wait 0.7; qdbus6 org.freedesktop.ScreenSaver /ScreenSaver Lock > /dev/null'
TYPES=true after "a slow check of a wrong password, the right one meanwhile" input type wrong -- key enter -- wait 0.7 -- type right -- key enter
# The card goes after ten seconds, but not while the mouse rests on a screen with letters in the field, and here it always
# does. Without that, and sooner, it goes while PAM is still thinking.
ui=/usr/share/plasma/shells/org.saphirre.desktop/contents/lockscreen/LockScreenUi.qml; cp $ui /tmp/ui
sed -i -e 's/property bool blockUI: containsMouse &&/property bool blockUI: false \&\&/' -e 's/interval: 10000$/interval: 3000/' $ui
TYPES=true after "a slow check, and the card goes meanwhile" input type right -- wait 1.5 -- key enter
saver Lock > /dev/null; until_ok window; sleep 2.5; input type wrong -- wait 1.5 -- key enter -- wait 5
input key ctrl; sleep 0.7; shot missed; sleep 5; input key ctrl; sleep 0.7; shot missed-later
ok "a no that comes without the card is there with the next one" python3 -c 'import sys; from gi.repository import GdkPixbuf; a, b = (GdkPixbuf.Pixbuf.new_from_file(f).get_pixels() for f in sys.argv[1:]); sys.exit(sum(p != q for p, q in zip(a, b)) < 500)' "$OUT/$TAG-missed.png" "$OUT/$TAG-missed-later.png"
input type right -- key enter; ok "      and then the password" until_ok open
cp /tmp/ui $ui
python3 /src/tests/shell/input.py wait 1000 & sleep 1
if [[ ${OUTPUTS:-1} == 2 ]]; then
  over() { input click $((W / 2)) 200 -- type "$1" -- key enter -- wait 1.2 -- move $((W + W / 2)) $((H / 2)) -- move $((W + W / 2 + 9)) $((H / 2)) "${@:2}"; }
  TYPES=true after "a slow check, and the mouse goes to the other screen" over right
  keeps "a slow check, the mouse to the other screen, Escape" over right -- wait 0.1 -- key esc
  keeps "a slow check, the mouse to the other screen, a letter" over right -- wait 0.1 -- type x
fi
echo 'auth required pam_unix.so nodelay nullok' > /etc/pam.d/kde; kwriteconfig6 --file kscreenlockerrc --group Greeter --group LnF --group General --key alwaysShowClock --delete
# Ours fails twice at once: KDE's takes over, and the screen never opens by itself.
mv /usr/lib/saphirre/lock-window /usr/lib/saphirre/lock-window.real; printf '#!/bin/sh\nexit 1\n' > /usr/lib/saphirre/lock-window; chmod +x /usr/lib/saphirre/lock-window
saver Lock; ok "KDE's takes over" until_ok theirs; ok "locked all the time" locked; sleep 3; shot theirs
# KDE's loses what comes before PAM asks, and on a busy computer PAM asks late.
input key ctrl; sleep 4; input type right -- key enter; ok "KDE's opens it" until_ok open
# Exit code 0 from something that is no lock window: as with KDE's, that is what opens. Only the file's owner, root, can put it there.
mv -f /usr/lib/saphirre/lock-window.real /usr/lib/saphirre/lock-window
saver Lock; until_ok window; sleep 2; pkill -TERM -x lock-window; sleep 1; ok "ending it from outside doesn't open" locked; until_ok window; sleep 2.5
input type right -- key enter; ok "opens in the end" until_ok open
# Keys while no window is there go nowhere: the text behind the lock stays as it was.
saver Lock; until_ok window; sleep 2; pkill -KILL -x lock-window; input type zzzz; until_ok window; sleep 3
input type right -- key enter; ok "opens after keys into nothing" until_ok open; sleep 1; shot untouched
input key ctrl+s; sleep 0.5; ok "no key has reached the text behind it" cmp /tmp/notes /tmp/behind
# Nothing can be started at all: the text, and locked for good. This has to be the last case.
for program in /usr/lib/saphirre/lock-window /usr/lib/kscreenlocker_greet; do printf '#!/bin/sh\nexit 1\n' > $program; chmod +x $program; done
saver Lock; sleep 4; ok "locked when nothing starts" locked; shot text; sleep 2; ok "and it stays so" locked
