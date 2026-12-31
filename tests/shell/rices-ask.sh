# The rices window: what it asks before replacing a file or adding programs, and widgets of a rice that stay
# on the panel (1600x900).
own=~/.local/share/saphirre/rices
expect() { local got; for _ in $(seq 60); do got="$(eval "$2")"; [[ "$got" == "$3" ]] && { echo "ok    $1"; return; }; sleep 0.2; done; echo "FAIL  $1: $got"; }
share() { input click 1078 470; sleep 2; input key ctrl+a -- type "$1" -- key enter; }
add() { input click 1095 149 -- wait 2 -- type "$1" -- wait 0.3 -- key enter; }
yes_please() { input key tab -- wait 0.2 -- key space; }

# A rice with a widget of its own, one to share, and a file with programs from somebody else.
saphirre-rice new coded >/dev/null
sed -i 's/^kind = .*/kind = "full"/; s/^name = .*/name = "Coded"/; s/^author = .*/author = "Someone"/' $own/coded/rice.toml
mkdir -p $own/coded/widgets/org.test.hello/contents/ui
echo '{"KPlugin":{"Id":"org.test.hello","Name":"Hello"},"KPackageStructure":"Plasma/Applet","X-Plasma-API-Minimum-Version":"6.0"}' > $own/coded/widgets/org.test.hello/metadata.json
printf 'import QtQuick\nimport org.kde.plasma.plasmoid\nPlasmoidItem { Text { text: "hello" } }\n' > $own/coded/widgets/org.test.hello/contents/ui/main.qml
saphirre-rice new neon-night >/dev/null; sed -i 's/^name = .*/name = "Neon Night"/' $own/neon-night/rice.toml
mkdir /root/gift; cp -r $own/coded/. /root/gift/; sed -i 's/^name = .*/name = "Gift"/' /root/gift/rice.toml
tar czf /root/gift.rice -C /root gift

sleep 1; saphirre-rices 2>"$OUT/$TAG-window.log" &
sleep 2.5
echo old > /root/neon.rice
share /root/neon.rice; shot over 1.5
input key esc -- wait 0.5; expect "the file stays without a yes" 'cat /root/neon.rice' old
share /root/neon.rice; sleep 1.5; yes_please
expect "replaced after a yes" 'gzip -t /root/neon.rice 2>/dev/null && echo whole' whole

# A file that appears while a big rice is being packed stays, too.
head -c 80000000 /dev/urandom > $own/neon-night/README.md
sleep 1; share /root/late.rice
for _ in $(seq 500); do compgen -G '/root/.tmp*' >/dev/null && break; sleep 0.01; done
if compgen -G '/root/.tmp*' >/dev/null; then echo "ok    written while it was packed"; else echo "FAIL  the packing was over too soon"; fi
echo late > /root/late.rice
sleep 1; expect "packing is over" 'compgen -G "/root/.tmp*" | wc -l' 0
shot late 1.5
expect "the file that appeared stays" 'head -c 4 /root/late.rice' late
input key esc; rm $own/neon-night/README.md

expect "the command line wants a yes" 'saphirre-rice install /root/gift.rice 2>&1 | grep -c -- --allow-code' 1
expect "and added nothing" 'echo $(ls '$own')' "coded neon-night"
sleep 1; add /root/gift.rice; shot programs 1.5
input key esc -- wait 0.5; expect "nothing added without a yes" 'echo $(ls '$own')' "coded neon-night"
add /root/gift.rice; sleep 1.5; yes_please
expect "added after a yes" 'echo $(ls '$own')' "coded gift neon-night"
saphirre-rice remove gift
expect "the command line adds it with the flag" 'saphirre-rice install /root/gift.rice --allow-code >/dev/null && echo added' added

# Its widget on the panel outlives a switch that keeps the panels.
saphirre-rice apply coded --allow-code --keep-panels
shell "panels()[0].addWidget('org.test.hello')" >/dev/null; sleep 2
saphirre-rice apply onyx --keep-panels
expect "the widget is still linked" 'ls ~/.local/share/plasma/plasmoids' org.test.hello
expect "and can't be deleted from under the panel" 'saphirre-rice remove coded 2>&1 | grep -c "still on a panel"' 1
shell "panels()[0].widgets().forEach(w => { if (w.type === 'org.test.hello') w.remove(); })" >/dev/null; sleep 12
saphirre-rice apply saphirre --keep-panels; saphirre-rice apply ruby --keep-panels
expect "gone once nothing has it" 'ls ~/.local/share/plasma/plasmoids' ""
shot end 1
