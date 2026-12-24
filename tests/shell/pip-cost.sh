# How much work Pip is: the desktop without him, and with him.
pid=$(pgrep -x plasmashell); hz=$(getconf CLK_TCK)
cost() { local a b; a=$(awk '{print $14+$15}' /proc/$pid/stat); sleep "$2"; b=$(awk '{print $14+$15}' /proc/$pid/stat); echo "cost $1: $(awk "BEGIN { printf \"%.1f\", ($b - $a) * 100 / $hz / $2 }") % of a core"; }
sleep 4; cost with 15; shot with 0; cost "with, later" 15
shell 'for (const w of panels()[0].widgets("org.saphirre.pip")) w.remove()'; sleep 2; cost without 8; shot without 0
