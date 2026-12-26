# Our index of files with KDE's programs that look into it, and our own part of the launcher. Run with LIMIT=240.
ok() { if "${@:2}"; then echo "ok    $1"; else echo "FAIL  $1"; fi; }
until_ok() { for _ in {1..150}; do "$@" 2>/dev/null && return; sleep 0.1; done; return 1; }
finds() { baloosearch6 "$1" 2>/dev/null | grep -q "$2"; }
finds_not() { ! finds "$@"; }
mkdir -p ~/Documents/letters ~/.secret
echo "Der blaue Saphir liegt im Schrank." > ~/Documents/letters/anna.txt
echo "Saphir" > ~/.secret/hidden.txt
/usr/lib/saphirre/search > /tmp/search.log 2>&1 & search=$!
ok "a name" until_ok finds anna letters/anna.txt
ok "a word in a file" until_ok finds saphir letters/anna.txt
ok "nothing hidden" finds_not saphir hidden.txt
# From now on, it hears what happens.
# KDE's reader takes very short texts for UTF-16, so these are a bit longer.
echo "Ein roter Rubin liegt neben der Lampe auf dem Tisch am Fenster." > ~/Documents/letters/ben.md
ok "a new file" until_ok finds rubin letters/ben.md
mv ~/Documents/letters ~/Documents/mail
ok "a folder that moves" until_ok finds rubin mail/ben.md
mkdir ~/Documents/mail/new; echo "Ein Smaragd ist so gruen wie das Gras hinter dem alten Haus." > ~/Documents/mail/new/carl.txt
ok "something new in there" until_ok finds smaragd mail/new/carl.txt
setfattr -n user.xdg.tags -v gems ~/Documents/mail/ben.md 2>/dev/null || python3 -c 'import os; os.setxattr(os.path.expanduser("~/Documents/mail/ben.md"), "user.xdg.tags", b"gems")'
ok "a tag" until_ok finds tag:gems mail/ben.md
rm ~/Documents/mail/ben.md
ok "a file that's gone" until_ok finds_not rubin ben.md
echo "$(balooctl6 status 2>&1 | head -8)"
ok "KDE's tool talks to it" sh -c 'balooctl6 status | grep -qi "running"'
ok "it only sleeps" sh -c "[ \$(busctl --user get-property org.kde.baloo /scheduler org.kde.baloo.scheduler state | cut -d' ' -f2) = 0 ]"
# The launcher finds what is in files, too.
input key meta; shot launcher 1.5; input type "Saphir"; shot found 3; input key esc -- key esc
finder() { busctl --user status org.kde.runners.baloo 2>/dev/null | sed -n "s/^PID=//p"; }
ok "ours finds it" test "$(readlink /proc/$(finder)/exe)" = /usr/lib/saphirre/search
grep "^Private_Dirty" /proc/$(finder)/smaps_rollup
# A program only runs when somebody says so, and not after one Enter too many.
printf '#!/bin/sh\n# Zirkon\ntouch /tmp/ran\n' > ~/Documents/zirkon.sh; chmod +x ~/Documents/zirkon.sh
until_ok finds zirkon zirkon.sh
search() { sleep 1; input key meta; sleep 1; input type "$1"; sleep 2; input key enter; sleep 3; }
question() { pgrep -f /usr/lib/saphirre/ask-window >/dev/null; }
search zirkon; shot question; ok "it asks" question; input key enter; sleep 1
ok "Enter means no" sh -c '! pgrep -f "^/usr/lib/saphirre/ask-window" && ! test -e /tmp/ran && ! pgrep -x kate'
search zirkon; input key shift+tab; shot next 0.3; input key enter; sleep 3; shot answered
echo "after Shift+Tab and Enter: $(ls /tmp/ran 2>/dev/null) $(pgrep -l "kate|kwrite|kioclient")"; pkill -x kate; pkill -x kwrite
used=$SECONDS
kcmshell6 kcm_baloofile >/dev/null 2>&1 & shot settings 6; pkill -x kcmshell6
cp ~/Documents/mail/anna.txt ~/Documents/later.txt; kill $search; wait $search; echo "it ended with $?"
# While it doesn't run, a file goes and another one comes.
rm ~/Documents/later.txt; echo "Ein Opal hat viele Farben, je nachdem, wie das Licht auf ihn scheint." > ~/Documents/dora.txt
/usr/lib/saphirre/search >> /tmp/search.log 2>&1 &
ok "what has come meanwhile" until_ok finds opal dora.txt
ok "what has gone meanwhile" until_ok finds_not later later.txt
sleep $((used + 65 - SECONDS > 0 ? used + 65 - SECONDS : 0))
ok "nobody searches any more" test -z "$(finder)"
cat /tmp/search.log
