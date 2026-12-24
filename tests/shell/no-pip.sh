# Without the optional packages: no gap, no broken widget, also after a switch. And Pip shows up once he is installed.
look() { shell 'print(panels().map(p => p.location + ":" + p.widgets().sort((a, b) => a.index - b.index).map(w => w.type.split(".").pop()).join("+")).join(" "))'; }
mv /usr/share/plasma/plasmoids/org.saphirre.pip /tmp/pip
kquitapp6 plasmashell; rm -f ~/.config/plasma-org.kde.plasma.desktop-appletsrc ~/.config/plasma*appletsrc; sleep 0.5
plasmashell --no-respawn >"$OUT/$TAG-shell2.log" 2>&1 & sleep 5
echo "before $(look)"; shot without 0.5
saphirre-rice apply ruby; sleep 2; echo "after  $(look)"
mv /tmp/pip /usr/share/plasma/plasmoids/org.saphirre.pip; sleep 1
saphirre-rice apply saphirre; sleep 2; echo "with   $(look)"; shot with 1
