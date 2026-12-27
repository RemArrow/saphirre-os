# The compositor locks the screen by itself and starts our lock window. Run with LOCKS=1 NO_SHELL=1 OWN_FACET=1 LIMIT=150.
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
