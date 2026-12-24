# Pip in a panel at the bottom and one at the side, his menu, house and book (1600x900, default rice).
sleep 2
shell 'const p = panels()[0]; p.addWidget("org.saphirre.pip").index = 3; const q = new Panel(); q.location = "left"; q.height = 60; q.addWidget("org.saphirre.pip"); const r = new Panel(); r.location = "top"; r.height = 24; r.lengthMode = "fit"; r.addWidget("org.saphirre.pip");'
sleep 3; shot panel 0
echo "places: $(shell 'print(panels().map(p => p.widgets("org.saphirre.pip").map(w => p.location + " " + Math.round(w.geometry.x) + " " + Math.round(w.geometry.width) + "x" + Math.round(w.geometry.height))).join("; "))' | grep .)"
at=$(shell 'const g = panels()[0].widgets("org.saphirre.pip")[0].geometry; print(Math.round(g.x + g.width / 2))' | grep .)
input click $at 878 right; shot menu 1
input key down -- key enter; shot house 2.5
pid=$(pgrep -x plasmashell); a=$(awk '{print $14+$15}' /proc/$pid/stat); sleep 5; b=$(awk '{print $14+$15}' /proc/$pid/stat); echo "awake, with the house open: $(( (b - a) / 5 )) % of a core"
