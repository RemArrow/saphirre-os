# Switch to a rice while the desktop runs, then look at it with and without windows.
sleep 2
dolphin /usr/share 2>/dev/null & # open during the switch: it has to follow
sleep 2.5
[[ "$TAG" == saphirre ]] || saphirre-rice apply "$TAG" || echo "apply failed"
sleep 2; saphirre-rice list
qdbus6 org.kde.plasmashell /PlasmaShell org.kde.PlasmaShell.activateLauncherMenu
shot launcher 2
qdbus6 org.kde.plasmashell /PlasmaShell org.kde.PlasmaShell.activateLauncherMenu
konsole -e bash -c 'printf "\e[1m"; for i in 1 2 3 4 5 6; do printf "\e[3${i}m color $i "; done; echo; ls --color /usr; sleep 60' 2>/dev/null &
sleep 1.5; kate /etc/os-release 2>/dev/null &
shot windows 5
