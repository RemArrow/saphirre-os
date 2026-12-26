# The window that asks for a password, with a program in place of the service (1600x900, default rice).
ok() { if "${@:2}"; then echo "ok    $1"; else echo "FAIL  $1"; fi; }
cat > /tmp/ask.py <<'PY'
import json, os, socket, subprocess, sys
ours, theirs = socket.socketpair()
ask = {"title": "Password", "text": "'SanDisk Ultra <b>Fit</b>' needs a password to be accessed. Please enter a password.", "icon": sys.argv[1],
       "label": "Password:", "password": sys.argv[2], "keep": sys.argv[3], "kept": len(sys.argv) > 4}
window = subprocess.Popen(["/usr/lib/saphirre/ask-window"], stdin=theirs, stderr=open(os.environ["LOG"], "a"))
theirs.close()
ours.sendall(json.dumps(ask).encode() + b"\n")
if os.path.exists("/tmp/again"):
    window.poll()
    import time; time.sleep(4)
    ours.sendall(b"\n")
print(ours.makefile().read() or "nothing", end="", file=open("/tmp/reply", "w"))
window.wait()
PY
export LOG="$OUT/$TAG-window.log"; : > "$LOG"
ask() { rm -f /tmp/reply; python3 /tmp/ask.py "$@" & sleep 3; }
reply() { for _ in {1..40}; do [[ -s /tmp/reply ]] && break; sleep 0.1; done; cat /tmp/reply; }
sleep 4
ask drive-removable-media-usb "" "Remember password"; shot open 0.3
input type "ab c" -- wait 0.3; shot typed 0.3
input key enter
ok "the password" [ "$(reply)" = '{"password":"ab c","kept":false}' ]
ask no-such-icon "old one" "Remember password" yes; shot saved 0.3
input key enter
ok "a saved one" [ "$(reply)" = '{"password":"old one","kept":true}' ]
ask drive-harddisk "" ""; shot plain 0.3
input key esc
ok "Escape" [ "$(reply)" = nothing ]
touch /tmp/again; ask drive-harddisk "" "Remember password"
konsole --hold -e true >/dev/null 2>&1 & sleep 3; shot forward 0.3
input key esc; pkill konsole
ok "closed" sh -c '! pgrep -x ask-window'
ok "no complaints" sh -c "! grep -v '^$' '$LOG'"
