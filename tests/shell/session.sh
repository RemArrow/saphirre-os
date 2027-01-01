#!/usr/bin/env bash
# Inside the preview: start a session bus, the compositor and the desktop, then run a script.
set -u
size=$1 script=$2; shift 2
export TAG="${1:-$(basename "$script" .sh)}"
export HOME=/root USER=root SHELL=/bin/bash LANG=C.UTF-8 XDG_RUNTIME_DIR=/run/user/0 OUT=/src/out/preview
export XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=KDE XDG_SESSION_DESKTOP=KDE KDE_FULL_SESSION=true KDE_SESSION_VERSION=6
# With LOGIN=1, the compositor is the one of the login screen, with the class of its session and the options from plasma-login-kwin_wayland.service.
export XDG_SESSION_CLASS=user; [[ -z "${LOGIN:-}" ]] || XDG_SESSION_CLASS=greeter
# The first folder is what a chosen global theme brings along; a real login sets this too.
export XDG_DATA_DIRS=/usr/local/share:/usr/share XDG_CONFIG_DIRS=$HOME/.config/kdedefaults:/etc/xdg XDG_MENU_PREFIX=plasma-
export QT_QPA_PLATFORM=wayland KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1 KWIN_WAYLAND_NO_PERMISSION_CHECKS=1
export QT_FORCE_STDERR_LOGGING=1 QT_LOGGING_RULES="${QT_LOGGING_RULES:-}"
[[ -z "${SOFTWARE:-}" ]] || export LIBGL_ALWAYS_SOFTWARE=1
mkdir -p -m700 $XDG_RUNTIME_DIR; mkdir -p "$OUT"
cat > /tmp/inner.sh <<'I'
  shot() { # NAME [SECONDS TO WAIT]
    sleep "${2:-0}"; spectacle -b -n -f -o "$OUT/$TAG-$1.png" 2>/dev/null; [[ -s "$OUT/$TAG-$1.png" ]] && echo "picture: out/preview/$TAG-$1.png"
  }
  input() { python3 /src/tests/shell/input.py "$@"; }
  shell() { qdbus6 org.kde.plasmashell /PlasmaShell org.kde.PlasmaShell.evaluateScript "$1"; }
  wait_for() { for _ in $(seq 100); do "$@" >/dev/null 2>&1 && return; sleep 0.1; done; echo "timed out: $*"; return 1; }
  dbus-update-activation-environment --all 2>/dev/null
  kbuildsycoca6 2>/dev/null
  [[ -n "${NO_SHELL:-}" ]] || { plasmashell --no-respawn ${REVERSE:+-reverse} >"$OUT/$TAG-shell.log" 2>&1 & wait_for qdbus6 org.kde.plasmashell /PlasmaShell; }
  # A mouse that stays plugged in. Without one, windows would never hear that the mouse left them.
  python3 /src/tests/shell/input.py wait 1000 &
  . "/src/$SCRIPT"
I
export SCRIPT=$script
export W="${size%x*}" H="${size#*x}" ARGS="$*"
timeout "${LIMIT:-100}" dbus-run-session -- bash -c '
  pipewire >/dev/null 2>&1 & wireplumber >/dev/null 2>&1 &
  exec kwin_wayland --virtual --output-count "${OUTPUTS:-1}" --width "$W" --height "$H" $([[ -n "${LOCKS:-}" ]] || echo --no-lockscreen) $([[ -z "${LOGIN:-}" ]] || echo --no-global-shortcuts --no-kactivities) --exit-with-session "bash /tmp/inner.sh $ARGS"' >"$OUT/$TAG.log" 2>&1
