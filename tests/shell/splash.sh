# The splash screen, ours and KDE's. Run with NO_SHELL=1.
bus() { busctl --user call org.kde.KSplash /KSplash org.kde.KSplash setStage s "$1"; }
there() { busctl --user status org.kde.KSplash >/dev/null 2>&1; }
until_ok() { for _ in $(seq 60); do "$@" && return; sleep 0.1; done; return 1; }
ok() { local what=$1; shift; if "$@"; then echo "ok    $what"; else echo "FAIL  $what"; fi; }
now() { date +%s%3N; }
# As in a real login
export PATH=/usr/local/sbin:/usr/local/bin:/usr/bin
mkdir -p ~/.local/share/plasma/look-and-feel/broken/contents/splash
echo 'import QtQuick; Item { something: nobody.knows }' > ~/.local/share/plasma/look-and-feel/broken/contents/splash/Splash.qml
for theme in ${THEMES:-org.saphirre.rice-saphirre org.kde.breeze.desktop broken}; do
  for program in /usr/lib/saphirre/ksplashqml /usr/bin/ksplashqml; do
    [[ $program == *saphirre* ]] && who=ours || who=kde
    start=$(now); $program $theme 2>/tmp/log & pid=$!
    ok "$who with $theme" until_ok there; echo "      after $(($(now) - start)) ms"
    shot "$theme-$who-3" 2.5
    bus ksmserver; bus ksmserver; bus desktop; shot "$theme-$who-5" 1.5
    grep "^\(Rss\|Private_\(Clean\|Dirty\)\)" /proc/$pid/smaps_rollup | tr -s ' ' | tr '\n' ' '; cut -d' ' -f14,15 /proc/$pid/stat
    ok "still there" there
    bus startPlasma; wait $pid; ok "$who ends well" test $? = 0
    grep -v "portal\|QThreadStorage" /tmp/log | head -5
  done
done
ksplashqml org.saphirre.rice-ruby --test & pid=$!
ok "for the settings, by name" until_ok there; [[ "$(readlink /proc/$pid/exe)" == /usr/lib/saphirre/ksplashqml ]] || echo "FAIL  another program"
shot test 1; input click 300 300; start=$(now); wait $pid; ok "a click ends a test" test $? = 0 -a $(($(now) - start)) -lt 2000
ksplashqml broken --test 2>/tmp/log; ok "a broken theme in a test" test $? = 1; head -3 /tmp/log
kwriteconfig6 --file ksplashrc --group KSplash --key Theme org.saphirre.rice-onyx
(saphirre-session wait org.kde.KSplash; echo "waited: $?") & sleep 0.5; ksplashqml & pid=$!; until_ok there; sleep 0.3
shot configured 1.5; input click 300 300; ok "a click changes nothing" there
bus a; bus b; bus c; wait $pid; ok "the end" test $? = 0
