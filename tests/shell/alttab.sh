# The Alt+Tab switcher (1600x900, default rice).
sleep 2; dolphin /etc 2>/dev/null & konsole 2>/dev/null & kate 2>/dev/null &
sleep 4.5
python3 /src/tests/shell/input.py hold alt -- key tab -- wait 3 & sleep 1.3; shot open 0; wait $!
input wait 0.3; shot after 0.3
