# A rice with its panel on the side: everything there, in the right order, right away and after a new login.
look() { shell 'for (const p of panels()) print(p.location + " " + p.height + ": " + p.widgets().sort((a, b) => a.index - b.index).map(w => w.type.split(".").pop()).join(" ") + "\n")'; }
own=~/.local/share/saphirre/rices
sleep 3; echo "before  $(look)"
saphirre-rice new side >/dev/null; sed -i '/^edge = /d; s/^\[\[panel\]\]/&\nedge = "left"/' $own/side/rice.toml
saphirre-rice apply side; sleep 3; echo "after   $(look)"; shot live 1
kquitapp6 plasmashell; sleep 1; plasmashell --no-respawn >"$OUT/$TAG-shell2.log" 2>&1 &
sleep 6; echo "restart $(look)"; shot restarted 1
