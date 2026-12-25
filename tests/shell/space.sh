# The window for the warning about full disks: every control, and what ends up in the file (1600x900, default rice).
ok() { if "${@:2}"; then echo "ok    $1"; else echo "FAIL  $1"; fi; }
file=~/.config/freespacenotifierrc
window() { /usr/lib/saphirre/space-window 2>>"$OUT/$TAG-window.log" & sleep 3; }
sleep 4
window; shot open 0.3
input key space -- wait 0.3; shot off 0.3
# On again, 4500 MiB, 7 percent. Then come "OK", "Cancel" and "Defaults".
input key space -- key tab -- key ctrl+a -- type "4500" -- key tab -- key ctrl+a -- type "7" -- key tab -- wait 0.3; shot typed 0.3
input key space; sleep 1
ok "saved" [ "$(sort "$file" | tr '\n' ' ')" = "[General] minimumSpace=4500 minimumSpacePercentage=7 " ]
window; shot again 0.3
input key tab -- key tab -- key tab -- key tab -- key tab -- key space -- wait 0.3; shot defaults 0.3
input key shift+tab -- key shift+tab -- key space; sleep 1
ok "back to the system's" [ "$(sort "$file" | tr '\n' ' ')" = "[General] minimumSpace=3000 minimumSpacePercentage=5 " ]
window; before=$(md5sum "$file")
input key space -- key esc; sleep 1
ok "Escape changes nothing" [ "$(md5sum "$file")" = "$before" ]
ok "closed" sh -c '! pgrep -x space-window'
ok "no complaints" sh -c "! grep -v '^$' '$OUT/$TAG-window.log'"
