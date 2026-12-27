# Whole looks, changed by KDE's plasma-apply-lookandfeel and by ours, in the running desktop. Run with LIMIT=190.
#   lookandfeel.sh lookandfeel kde ours    or only one of them: with both, the second finds the panels that the first has made
# The pictures of both have to look the same, and the settings afterwards have to be the same.
ok() { local what=$1; shift; if "$@"; then echo "ok    $what"; else echo "FAIL  $what"; fi; }
settings() { (cd ~/.config && grep -r . "${files[@]}" 2>/dev/null | grep -v "^kwinrc.*\(Id_\|Tiling\|padding\|tiles\|uuid\)" | sort); }
heard() { grep -c "member=\(ConfigChanged\|notifyChange\|iconChanged\|refreshFonts\|reloadConfig\)" "$1"; }
files=(kdeglobals kwinrc plasmarc kcminputrc ksplashrc kdedefaults)
begin() { # both start from the same settings
  (cd ~/.config && rm -rf "${files[@]}" && cp -a /tmp/start/. .)
}
panels() { shell 'print(panels().map(p => p.location + ":" + p.widgets().map(w => w.type).sort().join(",")).join(" "))'; }
is_running() { qdbus6 org.kde.plasmashell /PlasmaShell; }
shift
mkdir -p /tmp/start; (cd ~/.config && cp -a "${files[@]}" /tmp/start 2>/dev/null)
sleep 2; kwrite /src/README.md 2>/dev/null & dolphin /usr/share 2>/dev/null & sleep 4
with() { [[ $1 == ours ]] && program=/usr/local/bin/plasma-apply-lookandfeel || program=/usr/bin/plasma-apply-lookandfeel; }
for who in ${@:-kde ours}; do
  with $who; ok "$who is there" test -x $program; begin
  for look in org.kde.breezedark.desktop org.saphirre.rice-emerald org.kde.breeze.desktop org.saphirre.rice-onyx; do
    dbus-monitor --session "type='signal'" "type='method_call',interface='org.kde.KWin.BlendChanges'" >/tmp/heard-$who-$look & ear=$!; sleep 0.5
    start=$(date +%s%3N); $program --apply $look 2>/tmp/said; code=$?
    echo "RESULT $who $look: code $code after $(($(date +%s%3N) - start)) ms"; grep -v "^$" /tmp/said | head -5
    sleep 4; kill $ear; echo "RESULT $who $look: $(heard /tmp/heard-$who-$look) notices"
    settings > /tmp/settings-$who-$look; shot $who-$look
  done
  $program --list | sort > /tmp/list-$who
done
# With the panels of the look. Plasma does this on its own, and needs a while. It comes last, because nothing brings the old ones back.
for who in ${@:-kde ours}; do
  with $who; begin; $program --resetLayout --apply org.saphirre.rice-emerald; echo "RESULT $who, with panels: code $?"; sleep 7
  settings > /tmp/settings-$who-panels; echo "RESULT $who: $(panels)"; shot $who-panels
  ok "the desktop is still running" is_running
done
[[ -e /tmp/list-kde && -e /tmp/list-ours ]] || exit 0
for file in /tmp/settings-kde-*; do ok "the same settings: ${file#*kde-}" diff "$file" "${file/-kde-/-ours-}"; done
ok "the same list" diff /tmp/list-kde /tmp/list-ours
