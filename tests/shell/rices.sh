# The rices window: gallery, switching with a click, making one (1600x900, default rice).
sleep 2; saphirre-rices 2>"$OUT/$TAG-window.log" &
sleep 2.5; shot gallery 1
# Onyx moves the panel to the top. Emerald normally puts a dock at the bottom.
layout() {
    local now
    for _ in $(seq 60); do
        now="$(saphirre-rice list | awk '/^\*/ { print $2 }') $(shell 'print(panels().map(p => p.location).join())')"
        if [[ "$now" == "$1" ]]; then echo "ok    $1"; return; fi
        sleep 0.2
    done
    echo "FAIL  wanted $1, got $now"
    exit 1
}
input click 770 300; shot switched 5
layout "onyx top"
input click 765 147 -- wait 0.2 -- click 450 300
layout "emerald top"
shot kept 2
input click 765 147 -- wait 0.2 -- click 450 300
layout "emerald bottom"
sleep 2
input click 1255 135; shot make 1.5
input key tab -- wait 0.2; input type "Neon Night"; shot named 0.5
