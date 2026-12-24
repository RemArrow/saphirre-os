# The task bar with real clicks (1600x900, default rice).
sleep 2; dolphin /etc 2>/dev/null & konsole 2>/dev/null & dolphin /usr 2>/dev/null &
sleep 3.5
input click 824 878 right; shot menu 1
input key esc -- wait 0.4 -- move 774 878; shot preview 2
input click 774 878; shot group 1.2
input key right -- wait 0.2 -- key enter -- wait 0.5; shot chosen 0
input click 774 878 -- wait 0.7 -- key esc -- wait 0.4 -- click 824 878 right; shot menu2 1
input key esc -- wait 0.3 -- drag 724 878 880 878; shot dragged 1
# Meta+3 is Konsole's place, and brings its window up; the second time it goes away.
input key meta+3; shot key 0.8
echo "shortcuts: $(qdbus6 org.kde.kglobalaccel /component/org_saphirre_tasks org.kde.kglobalaccel.Component.shortcutNames | wc -l)"
