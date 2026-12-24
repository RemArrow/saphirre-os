# The pictures in the README: real windows, neatly placed, with one rice per run.
#   tools/preview.sh tests/shell/pictures.sh RICE     then copy the good ones from out/preview to docs/pictures
sed -i 's/^root:x:0:0:[^:]*/root:x:0:0:Sam/' /etc/passwd # the launcher shows the name
place() { # CLASS X Y WIDTH HEIGHT
  local n id; n=$(date +%s%N)
  echo "for (const w of workspace.windowList()) if (w.resourceClass == '$1') w.frameGeometry = {x: $2, y: $3, width: $4, height: $5};" > /tmp/place-$n.js
  id=$(qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.loadScript /tmp/place-$n.js place-$n)
  qdbus6 org.kde.KWin "/Scripting/Script$id" org.kde.kwin.Script.run
}
sleep 2
[[ "$TAG" == saphirre ]] || saphirre-rice apply "$TAG" || echo "apply failed"
sleep 3
mkdir -p ~/Projects/snapshots/src; cp /src/crates/system/src/{snapshot,boot,channel,lib}.rs ~/Projects/snapshots/src; cp /src/crates/system/Cargo.toml ~/Projects/snapshots
cd ~/Projects/snapshots
kate src/snapshot.rs src/channel.rs 2>/dev/null & sleep 3
konsole --workdir ~/Projects/snapshots -e bash --rcfile <(echo 'PS1="\[\e[1;34m\]\w\[\e[0m\] ❯ "; ls --color -l src; echo; saphirre-rice list') -i 2>/dev/null & sleep 2.5
place org.kde.kate 90 60 960 680; place org.kde.konsole 860 330 660 440
shot desktop 1.5
qdbus6 org.kde.plasmashell /PlasmaShell org.kde.PlasmaShell.activateLauncherMenu; shot launcher 2
