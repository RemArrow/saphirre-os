# Picking a rice in System Settings instead of our own window: same look, same panels, and saphirre-rice notices.
in_use() { saphirre-rice list | sed -n 's/^\* \([^ ]*\).*/\1/p'; }
look() { shell 'print(panels().map(p => p.location + ":" + p.widgets().sort((a, b) => a.index - b.index).map(w => w.type.split(".").pop()).join("+")).join(" "))'; }
sleep 3; echo "before $(in_use) $(look)"
plasma-apply-lookandfeel -a org.saphirre.rice-emerald --resetLayout; sleep 6
echo "after  $(in_use) $(look)"
[[ "$(in_use)" == emerald ]] && echo "ok    noticed" || echo "FAIL  not noticed"
shot emerald 1
saphirre-rice apply ruby && sleep 3; echo "then   $(in_use) $(look)"; shot ruby 1
