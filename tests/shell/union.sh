kwriteconfig6 --file kdeglobals --group KDE --key widgetStyle ${STYLE:-Union}
dolphin --new-window /usr/share >"$OUT/dolphin.log" 2>&1 &
kate /src/README.md >"$OUT/kate.log" 2>&1 &
systemsettings >"$OUT/systemsettings.log" 2>&1 &
shot "apps-${STYLE:-Union}" 9
