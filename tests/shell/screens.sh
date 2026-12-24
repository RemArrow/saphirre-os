# Lock and log-out screens with real input. "lock" and "logout" are the tags.
sleep 1
case "$TAG" in
  lock*) /usr/lib/kscreenlocker_greet --testing 2>&1 & shot idle 4; input move 400 300 -- move 420 320 -- key shift; shot asked 1.5
    input type "Wrong pw" ; shot typed 0.5; input key enter; shot refused 3 ;;
  logout*) /usr/lib/ksmserver-logout-greeter --windowed 2>&1 & shot open 4; input key right; shot next 0.5 ;;
esac
