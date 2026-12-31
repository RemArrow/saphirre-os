# The rices window: the warning for rices with programs, share, delete, add from a file (1600x900).
own=~/.local/share/saphirre/rices
in_use() { saphirre-rice list | sed -n 's/^\* \([^ ]*\).*/\1/p'; }
expect() { local got; for _ in $(seq 60); do got="$(eval "$2")"; [[ "$got" == "$3" ]] && { echo "ok    $1"; return; }; sleep 0.2; done; echo "FAIL  $1: $got"; }

# A rice with a widget of its own.
saphirre-rice new coded >/dev/null
sed -i 's/^kind = .*/kind = "full"/; s/^name = .*/name = "Coded"/; s/^author = .*/author = "Someone"/' $own/coded/rice.toml
echo 'edge = "top"' >> $own/coded/rice.toml
mkdir -p $own/coded/widgets/org.test.hello/contents/ui
echo '{"KPlugin":{"Id":"org.test.hello","Name":"Hello"},"KPackageStructure":"Plasma/Applet","X-Plasma-API-Minimum-Version":"6.0"}' > $own/coded/widgets/org.test.hello/metadata.json
printf 'import QtQuick\nimport org.kde.plasma.plasmoid\nPlasmoidItem { Text { text: "hello" } }\n' > $own/coded/widgets/org.test.hello/contents/ui/main.qml
saphirre-rice check $own/coded
saphirre-rice new neon-night >/dev/null; sed -i 's/^name = .*/name = "Neon Night"/' $own/neon-night/rice.toml


sleep 1; saphirre-rices 2>"$OUT/$TAG-window.log" &
sleep 2.5; input click 765 147 -- wait 0.2 -- click 449 294; shot warning 0.8
input key esc -- wait 0.5; expect "Escape leaves everything as it was" in_use saphirre
input click 449 294 -- wait 0.5 -- key tab -- wait 0.2 -- key space
expect "used after the warning" in_use coded
expect "its widget is there" 'ls ~/.local/share/plasma/plasmoids' org.test.hello
sleep 3
expect "kept the panel after the warning" 'shell "print(panels().map(p => p.location).join())"' bottom
input click 1078 470; shot share 2
input key ctrl+a -- type /root/neon.rice -- key enter
expect "shared as a file" 'ls /root/neon.rice' /root/neon.rice
sleep 1; input click 1148 470; shot delete 0.8
input key tab -- wait 0.2 -- key space
expect "deleted" 'ls '$own coded
sleep 0.5; input click 1095 149 -- wait 2 -- type /root/neon.rice -- wait 0.3 -- key enter
expect "added from the file" 'echo $(ls '$own')' "coded neon-night"
echo "# mine" >> $own/neon-night/rice.toml
sleep 0.5; input click 1095 149 -- wait 2 -- type /root/neon.rice -- wait 0.3 -- key enter; shot again 1.5
input key tab -- wait 0.2 -- key space
expect "replaced after asking" 'grep -c "# mine" '$own/neon-night/rice.toml 0
shot end 1
