# Our wallet with the programs that others have written for it, and the windows that it opens.
ok() { if "${@:2}"; then echo "ok    $1"; else echo "FAIL  $1"; fi; }
until_ok() { for _ in {1..80}; do "$@" 2>/dev/null && return; sleep 0.1; done; return 1; }
window() { until_ok pgrep -f ^/usr/lib/saphirre/ask-window >/dev/null; sleep 2; }
no_window() { until_ok sh -c '! pgrep -f ^/usr/lib/saphirre/ask-window >/dev/null'; }
is_ours() { [ "$(busctl --user status "$1" | sed -n 's/^Exe=//p')" = /usr/lib/saphirre/wallet ]; }
sleep 3
# The first password that a program wants to keep. There is no wallet yet, so the user has to choose a password for it.
printf 'geheim ö' | secret-tool store --label=Mail mail me & store=$!
window; shot new 0.3
input type "one" -- key tab -- wait 0.2 -- type "two" -- wait 0.3; shot different 0.3; input key enter; sleep 1
ok "it stays when they aren't the same" pgrep -f ^/usr/lib/saphirre/ask-window
# The first field has the keyboard again.
input type "two" -- wait 0.3; shot same 0.3; input key enter
ok "the program is done" wait $store
ok "the login could open it, too" test -s ~/.local/share/kwalletd/kdewallet.kwl
ok "it has it" sh -c '[ "$(secret-tool lookup mail me)" = "geheim ö" ]'
for name in org.freedesktop.secrets org.kde.kwalletd6; do ok "ours is $name" is_ours $name; done
ok "none of KDE's" sh -c '! pgrep -x "ksecretd|kwalletd6"'
wallet="$(basename ~/.local/share/kwalletd/*.kwl .kwl)"; echo "      the wallet: $wallet"
ok "KDE's tool" sh -c "printf 'from outside' | kwallet-query -w one -f Passwords $wallet && [ \"\$(kwallet-query -r one -f Passwords $wallet)\" = 'from outside' ]"
# Everything closes, and somebody needs it again.
secret-tool lock 2>/dev/null; no_window
secret-tool lookup --unlock mail me > /tmp/found 2>/dev/null || secret-tool search --unlock mail me > /tmp/found 2>&1 & 
window; shot open 0.3
input type "wrong" -- key enter; sleep 2; shot wrong 0.3
input type "two" -- key enter; no_window
ok "it opens again" until_ok grep -q "geheim" /tmp/found
busctl --user call org.kde.kwalletd6 /modules/kwalletd6 org.kde.KWallet changePassword sxs "$wallet" 0 test
window; shot change 0.3; input key esc; no_window
ok "nothing else happens" sh -c '[ "$(secret-tool lookup mail me)" = "geheim ö" ]'
