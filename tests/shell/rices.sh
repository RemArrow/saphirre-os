# The rices window: gallery, switching with a click, making one (1600x900, default rice).
sleep 2; saphirre-rices 2>"$OUT/$TAG-window.log" &
sleep 2.5; shot gallery 1
input click 640 420; shot switched 5
input click 1255 135; shot make 1.5
input key tab -- wait 0.2; input type "Neon Night"; shot named 0.5
