# Night Light gets the times of day from our service, and follows when they change.
night() { busctl --user --json=short get-property org.kde.KWin /org/kde/KWin/NightLight org.kde.KWin.NightLight "$1" | grep -o '[0-9tf][0-9a-z]*}' | tr -d '}'; }
set_time() { kwriteconfig6 --notify --file knighttimerc --group "$1" --key "$2" "$3"; }
/usr/lib/saphirre/knighttimed & service=$!
wait_for busctl --user status org.kde.NightTime
[[ "$(busctl --user status org.kde.NightTime | sed -n 's/^PID=//p')" == "$service" ]] && echo "ok: ours has the name" || echo "FAIL: another service has the name"
clock() { date -d "$1" +%H:%M:00; }
set_time General Source Times
set_time Times SunriseStart "$(clock '3 hours')"; set_time Times SunsetStart "$(clock '-3 hours')"; set_time Times TransitionDuration 900000
kwriteconfig6 --notify --file kwinrc --group NightColor --key Active --type bool true
qdbus6 org.kde.KWin /KWin reconfigure; sleep 3
echo "night: running $(night running), daylight $(night daylight), $(night targetTemperature) K, next change in $(( ($(night scheduledTransitionDateTime) - $(date +%s)) / 60 )) minutes"
set_time Times SunriseStart "$(clock '-3 hours')"; set_time Times SunsetStart "$(clock '3 hours')"; sleep 3
echo "day: running $(night running), daylight $(night daylight), $(night targetTemperature) K, next change in $(( ($(night scheduledTransitionDateTime) - $(date +%s)) / 60 )) minutes"
kill $service
