# The lock screen: only the wallpaper, awake, with letters, after a wrong password. Run with NO_SHELL=1.
/usr/lib/kscreenlocker_greet --testing > /tmp/lock.txt 2>&1 & pid=$!
sleep 4; shot idle; input key ctrl; sleep 1; shot awake
input type wrong; sleep 0.5; shot typed; input key enter; sleep 4; shot refused
kill $pid; wait $pid 2>/dev/null
grep -E "qml|rror" /tmp/lock.txt | cut -c1-240 | sort | uniq -c | head -20
