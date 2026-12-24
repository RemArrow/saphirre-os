# Right to left. Run with REVERSE=1.
sleep 5
input click 1572 878; shot open 1.2
input type "kon"; shot search 1.2
input key ctrl+a -- key backspace -- wait 0.3 -- key down -- wait 0.2 -- key left -- key left; shot keys 0.5
input key right -- key right -- key right -- wait 0.2 -- key down; shot rail 0.5
