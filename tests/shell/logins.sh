# Our kiod with KDE's own programs: a page that needs a password, and a file that goes back to where it came from.
ok() { if "${@:2}"; then echo "ok    $1"; else echo "FAIL  $1"; fi; }
until_ok() { for _ in {1..80}; do "$@" 2>/dev/null && return; sleep 0.1; done; return 1; }
cat > /tmp/server.py <<'PY'
import base64, http.server
class Page(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        is_right = self.headers.get("Authorization") == "Basic " + base64.b64encode(b"anna:s3 cret").decode()
        self.send_response(200 if is_right else 401)
        if not is_right:
            self.send_header("WWW-Authenticate", 'Basic realm="The <b>secret</b> garden"')
        body = b"flowers\n" if is_right else b"no\n"
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def log_message(self, *all):
        print(self.path, self.headers.get("Authorization", "-"), flush=True)
http.server.ThreadingHTTPServer(("127.0.0.1", 8765), Page).serve_forever()
PY
python3 /tmp/server.py > /tmp/server.log 2>&1 & server=$!
sleep 4
page() { kioclient copy "http://127.0.0.1:8765/$1" "/tmp/page-$1" 2> "/tmp/error-$1" & }
window() { until_ok pgrep -f ^/usr/lib/saphirre/ask-window >/dev/null; sleep 2; }
page a; window; shot login 0.3
ok "a window" pgrep -f ^/usr/lib/saphirre/ask-window
input type "anna" -- key tab -- wait 0.2 -- type "wrong" -- wait 0.2; shot typed 0.3; input key enter
sleep 2; window; shot wrong 0.3
input type "s3 cret" -- wait 0.2; shot second 0.3; input key enter
ok "the page" until_ok grep -qx flowers /tmp/page-a
who="$(busctl --user status org.kde.kpasswdserver6 | sed -n 's/^Exe=//p')"
ok "ours has asked" [ "$who" = /usr/lib/saphirre/kiod ]
page b
ok "a second page without a question" until_ok grep -qx flowers /tmp/page-b
ok "no kiod6" sh -c '! pgrep -x kiod6'
# A program is closed while it waits for a password.
busctl --user call org.kde.kpasswdserver6 /modules/kpasswdserver org.kde.KPasswdServer removeAuthInfo sss 127.0.0.1 http ""
page c; window; ok "a window again" pgrep -f ^/usr/lib/saphirre/ask-window
pkill -x kioclient; pkill -f kioworker
# KDE's helper stays for five seconds after its program.
sleep 6.5; ok "no window without a program" sh -c '! pgrep -f ^/usr/lib/saphirre/ask-window'
echo "      the server heard: $(cut -c1-40 /tmp/server.log | paste -sd'|')"

# The way that a file goes which was open in a program that only knows local files
copy=~/.cache/kioexec/krun/1_0; mkdir -p $copy ~/far; echo old > $copy/list.txt; echo old > ~/far/list.txt
busctl --user call org.kde.kioexecd6 /modules/kioexecd org.kde.KIOExecd watch ss $copy/list.txt "file://$HOME/far/list.txt"
sleep 0.5; echo new > $copy/list.txt; window; shot upload 0.3
input key enter
ok "the upload" until_ok grep -qx new ~/far/list.txt
kill $server
