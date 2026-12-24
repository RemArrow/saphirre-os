# Moving over the task bar shows and hides previews (1600x900, default rice).
sleep 2; konsole 2>/dev/null & dolphin /usr 2>/dev/null &
sleep 3.5
input move 724 878; shot name 1.2
input move 824 878; shot first 1.5
input move 774 878; shot second 1
input move 774 780 -- wait 0.6; shot inside 0
input move 400 300; shot gone 0.8
