# After a live switch, what do apps read?
sleep 2
saphirre-rice apply emerald || echo "apply failed"
echo "--- user kdeglobals"; cat ~/.config/kdeglobals
echo "--- merged"; for k in "General ColorScheme" "KDE unionStyle" "KDE widgetStyle" "Colors:Window BackgroundNormal" "Colors:View BackgroundNormal"; do set -- $k; echo "$k = $(kreadconfig6 --file kdeglobals --group "$1" --key "$2")"; done
echo "--- scheme file"; grep -A3 'Colors:Window' /usr/share/color-schemes/rice-emerald.colors
echo "--- apply by hand"; plasma-apply-colorscheme rice-emerald; plasma-apply-colorscheme --list-schemes | head -20
kreadconfig6 --file kdeglobals --group Colors:Window --key BackgroundNormal
