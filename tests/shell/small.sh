# A small laptop screen with large text. Run with SIZE=1366x768: nothing may be cut off or leave the screen.
kwriteconfig6 --notify --file kdeglobals --group General --key font "Noto Sans,14,-1,5,400,0,0,0,0,0,0,0,0,0,0,1"
qdbus6 org.kde.KGlobalSettings /KGlobalSettings >/dev/null 2>&1; dbus-send --type=signal /KDEPlatformTheme org.kde.KDEPlatformTheme.refreshFonts
sleep 3; input key meta; shot launcher 1.5
input key esc -- wait 0.5
saphirre-rices 2>"$OUT/$TAG-window.log" & sleep 3; shot rices 0.5
for i in 1 2 3 4 5 6; do konsole -e sleep 60 2>/dev/null & done; sleep 4
input hold alt -- key tab -- wait 3 & held=$!; sleep 1.3; shot alttab 0; wait $held
shot tasks 0.5
