# The question before console mode, in two rices. Run with BUNDLES=1.
sleep 2
ls /usr/share/applications/org.saphirre.console.qml.desktop
saphirre-session ask & sleep 3; shot ask
input key esc; wait $! && echo "cancelled"
saphirre-rice apply saphirre-light >/dev/null 2>&1; sleep 3
saphirre-session ask & sleep 3; shot ask-light
input key tab -- key tab; sleep 0.5; shot ask-focus
input key enter; wait $!; sleep 1; shot answer
