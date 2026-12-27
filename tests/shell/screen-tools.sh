# kscreen-doctor and kscreen-console, ours and KDE's, with the real compositor. Run with OUTPUTS=2 LIMIT=260.
# The outputs are made up, so nothing here says how it is with a real cable: no other modes, no colors, no brightness.
ok() { local what=$1; shift; if "$@"; then echo "ok    $what"; else echo "FAIL  $what"; fi; }
ours=/usr/local/bin/kscreen-doctor kde=/usr/bin/kscreen-doctor
# As in a session. The preview itself only knows /usr/bin.
export PATH=/usr/local/sbin:/usr/local/bin:/usr/bin
first=$($kde -j | python3 -c 'import json, sys; print(json.load(sys.stdin)["outputs"][0]["name"])')
# What both say about the screens: the same bytes
same() {
  local option; for option in -o -j; do
    # KDE's crashes now and then. That is said, and it may try again. Ours may not.
    local try; for try in 1 2 3; do
      $kde $option > /tmp/kde$option 2> /tmp/kde-errors; local code=$?; ((code >= 128)) || break
      echo "RESULT $1: KDE's crashed with $option ($code)"
    done
    $ours $option > /tmp/ours$option 2> /tmp/our-errors; code=$?; ((code == 0)) || echo "FAIL  $1: ours ended with $code"
    ok "$1: both say the same with $option ($(wc -c < /tmp/ours$option) bytes)" cmp /tmp/kde$option /tmp/ours$option
  done
}
# Everything about the screens that isn't the same any more
news() { diff /tmp/before <($kde -j) | grep '^[<>]' | tr -s ' ' | tr '\n' ' '; }
change() { # NAME PROGRAM SETTINGS...: what it says, and what is different then
  local name=$1 program=$2; shift 2
  $kde -j > /tmp/before; $program "$@" > /tmp/said 2>&1; local code=$?; sleep 1.2
  echo "$code $(grep -v 'kscreen.doctor: \(Taddaaa\|Output .* set mode\|Set output\)\|^qt\.' /tmp/said | tr '\n' ' ')| $(news)" > /tmp/$name
}
both() { # NAME SETTINGS... BACK...: ours and KDE's do the same, and ours says how it was before
  local name=$1 there=$2 back=$3 who
  for who in kde ours; do
    # The first change also numbers the screens, and one that comes back is the last. So both begin with the same numbers.
    $kde output.1.priority.1 output.2.priority.2 > /dev/null 2>&1; sleep 0.5; $kde -j > /tmp/start-$who
    change $who ${!who} $there; shot "$name-$who"; same "$name, $who"
    $kde $back > /dev/null 2>&1; sleep 1.2
  done
  ok "$name: both began with the same" cmp /tmp/start-kde /tmp/start-ours
  echo "RESULT $name: $(cat /tmp/ours)"; ok "$name: both do the same" cmp /tmp/kde /tmp/ours
  [[ $(cat /tmp/kde) == "$(cat /tmp/ours)" ]] || echo "RESULT $name with KDE's: $(cat /tmp/kde)"
}
ok "ours is found first" test "$(command -v kscreen-doctor)" = $ours
echo "RESULT outputs: $($ours -o | sed 's/\x1b\[[0-9;]*m//g' | grep '^Output' | tr '\n' ' ')"
wait_for test -n "$(pgrep plasmashell)"; sleep 6
same start; shot before 0.5
both scale "output.$first.scale.1.5" "output.$first.scale.1"
both rotation "output.$first.rotation.left" "output.$first.rotation.none"
both off "output.2.disable" "output.2.enable"
both order "output.2.primary" "output.$first.primary"
both several "output.$first.scale.1.25 output.2.rotation.right output.2.scale.2" "output.$first.scale.1 output.2.rotation.none output.2.scale.1"
# Refused by the compositor, and by the program itself. Then nothing may happen, also not what was right.
both dark "output.1.disable output.2.disable" ""
both mirror "output.$first.scale.2 output.$first.mirror.$first" ""
both nomode "output.$first.scale.2 output.$first.mode.7x7@7" ""
both unknown "output.$first.scale.2 output.nobody.enable" ""
shot after 0.5; same end
for word in outputs config bug json; do
  for folder in /usr/bin /usr/local/bin; do timeout 10 $folder/kscreen-console $word 2>&1 | grep -v 'Received config\|^qt\.' > /tmp/console${folder//\//-}; done
  ok "both consoles say the same about $word ($(wc -l < /tmp/console-usr-local-bin) lines)" cmp /tmp/console-usr-bin /tmp/console-usr-local-bin
done
for who in kde ours; do timeout 5 ${!who} --dpms show > /tmp/dark-$who 2>&1; echo "RESULT dark screens, $who: $? $(tr '\n' ' ' < /tmp/dark-$who)"; done
