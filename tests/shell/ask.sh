# The window that asks for a password, with a program in place of the service (1600x900, default rice).
ok() { if "${@:2}"; then echo "ok    $1"; else echo "FAIL  $1"; fi; }
cat > /tmp/ask.py <<'PY'
import json, os, socket, subprocess, sys
ours, theirs = socket.socketpair()
ask = {"title": "Password", "text": "'SanDisk Ultra <b>Fit</b>' needs a password to be accessed. Please enter a password.", "icon": sys.argv[1],
       "fields": [{"label": "Password:", "text": sys.argv[2], "open": False, "pattern": "", "again": False}], "keep": sys.argv[3], "kept": len(sys.argv) > 4}
if sys.argv[1] == "smartphone":
    ask["text"] = "The mobile broadband device 'Modem' requires a SIM PUK code before it can be used."
    ask["fields"] = [{"label": label, "text": "", "open": False, "pattern": pattern, "again": again} for label, pattern, again in
                     [("SIM PUK code:", "[0-9]{8}", False), ("New PIN code:", "[0-9]{4,8}", False), ("Re-enter new PIN code:", "", True)]]
usual = {"open": False, "pattern": "", "again": False, "fixed": False, "choices": [], "hint": ""}
if sys.argv[1] == "dialog-password":
    ask["text"] = "Please enter your username and password.\n\nServer = NAS\nShare = music"
    ask["fields"] = [{"label": "Username:", "text": "anna", "open": True, "choices": [["anna", "one"], ["ben", "two"]], "hint": "Your name on the server"},
                     {"label": "Domain:", "text": "WORKGROUP", "open": True, "fixed": True}, {"label": "Password:", "text": "one"}]
    ask |= {"without": "No password, use anonymous (or guest) login", "is_without": False}
if sys.argv[1] == "document-save":
    ask |= {"text": "The file smb://nas/music/list.txt\nhas been modified. Do you want to upload the changes?", "fields": [], "yes": "Upload", "no": "Do Not Upload"}
ask = {"without": "", "is_without": False, "yes": "", "no": "", "other": "", "careful": False} | ask | {"fields": [usual | f for f in ask["fields"]]}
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
ok "the password" [ "$(reply)" = '{"texts":["ab c"],"kept":false,"without":false,"other":false}' ]
ask no-such-icon "old one" "Remember password" yes; shot saved 0.3
input key enter
ok "a saved one" [ "$(reply)" = '{"texts":["old one"],"kept":true,"without":false,"other":false}' ]
ask smartphone "" ""
input type "1234x5678" -- wait 0.2 -- key tab -- wait 0.2 -- type "4711" -- key enter -- wait 0.2 -- type "471" -- wait 0.2; shot fields 0.3
ok "not yet" [ ! -s /tmp/reply ]
input type "1" -- wait 0.2; shot complete 0.3; input key enter
ok "three fields" [ "$(reply)" = '{"texts":["12345678","4711","4711"],"kept":false,"without":false,"other":false}' ]
ask dialog-password "" "Remember password"; shot login 0.3
input type "x" -- wait 0.2; shot login-typed 0.3; input key enter
echo "      $(reply)"
ok "a login" [ "$(reply)" = '{"texts":["anna","WORKGROUP","x"],"kept":false,"without":false,"other":false}' ]
ask document-save "" ""; shot question 0.3; input key enter
ok "a question" [ "$(reply)" = '{"texts":[],"kept":false,"without":false,"other":false}' ]
ask drive-harddisk "" ""; shot plain 0.3
input key esc
ok "Escape" [ "$(reply)" = nothing ]
touch /tmp/again; ask drive-harddisk "" "Remember password"
konsole --hold -e true >/dev/null 2>&1 & sleep 3; shot forward 0.3
input key esc; pkill konsole
ok "closed" sh -c '! pgrep -x ask-window'
ok "no complaints" sh -c "! grep -v '^$' '$LOG'"
