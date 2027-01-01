# The rices window: make a rice of your own, with the panel on the left (1600x900).
own=~/.local/share/saphirre/rices
in_use() { saphirre-rice list | sed -n 's/^\* \([^ ]*\).*/\1/p'; }
expect() { local got; for _ in $(seq 60); do got="$(eval "$2")"; [[ "$got" == "$3" ]] && { echo "ok    $1"; return; }; sleep 0.2; done; echo "FAIL  $1: $got"; }

sleep 1; saphirre-rices 2>"$OUT/$TAG-window.log" &
sleep 2.5; input click 1244 144; sleep 1
input type "Neon Night"  # the Name field has the keyboard when the page opens
input click 637 302 -- wait 0.1 -- click 385 523 -- wait 0.1 -- click 468 674; shot design 0.5
input click 1252 780
expect "made and in use" in_use neon-night
expect "its panel is on the left" 'shell "print(panels().map(p => p.location).join())"' left
shot made 3
