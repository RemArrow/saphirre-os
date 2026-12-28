# What tests/facet/scripts.cpp needs, for tests/facet/compare.sh.
new=core/rect.cpp
git -C "$ROOT" archive "$original:facet/src" scripting | tar -x -C "$out/original"
{ sed -n '/^class KWIN_EXPORT FPx2/,/^};/{s/KWIN_EXPORT//p;t;p}' "$ours/effect/animationeffect.h"
  echo 'struct Animations {'
  sed -n '/^    enum \(Anchor\|Attribute\|MetaType\) [:{]/,/^    };/p; /^    static qreal qecGaussian(/,/^    }/p' "$ours/effect/animationeffect.h"
  echo 'static void setMetaData(MetaType type, uint value, uint &meta); };'
  sed -n '/^void AnimationEffect::setMetaData(/,/^}/p' "$ours/effect/animationeffect.cpp" | sed 's/AnimationEffect::/Animations::/'; } > "$out/scripts-animations.inc"
sed -n '/^inline bool Window::is\(Desktop\|Dock\|Dialog\|NormalWindow\|Notification\|CriticalNotification\)() const$/,/^}/p' "$ours/window.h" > "$out/scripts-window.inc"
sed -n '/^    enum WindowType {/,/^    Q_DECLARE_FLAGS(WindowTypes/p' "$ours/scripting/windowmodel.h" > "$out/scripts-kinds.inc"
for side in old new; do
  from="$ours/scripting"; [[ $side == new ]] || from="$out/original/scripting"
  { sed -n '/^struct AnimationSettings/,/^};/p; /^AnimationSettings animationSettingsFromObject(/,/^}/p; /^static KWin::FPx2 fpx2FromScriptValue(/,/^}/p
      /^static \(QEasingCurve easingCurve\|std::chrono::milliseconds timeFor\)(/,/^}/p; /^\(QJSValue\|quint64\) ScriptedEffect::\(animate_helper\|animate\|set\)(/,/^}/p; /^bool ScriptedEffect::isThere(/,/^}/p' "$from/scriptedeffect.cpp"
    sed -n '/^bool WindowFilterModel::filterAcceptsRow(/,/^}/p; /^WindowFilterModel::WindowTypes WindowFilterModel::window/,/^}/p' "$from/windowmodel.cpp"
    sed -n '/^RectF WindowThumbnailItem::paintedRect(/,/^}/p' "$from/windowthumbnailitem.cpp"
    sed -n '/^LoadScriptList KWin::Scripting::queryScriptsToLoad(/,/^}/p' "$from/scripting.cpp"; } | sed 's/KWin:://g' > "$out/scripts-$side.inc"
done
# What we have repaired
sed -i 's|^ *// Complete local animations from global settings|&\nif (!(s.set \& AnimationSettings::Type)) { s.type = settings.at(0).type; }|
  s|} else if (!(settings.at(0).set & AnimationSettings::Type)) {|} else if (!(settings.at(0).set \& AnimationSettings::Type \&\& settings.at(0).set \& AnimationSettings::Duration)) {|
  s|std::chrono::milliseconds(ms)|std::chrono::milliseconds(std::max(ms, 1))|
  s|^ *const QSizeF scaled = QSizeF(frameGeometry.size|if (frameGeometry.width() == 0 \|\| frameGeometry.height() == 0) { return RectF(); }\n&|' "$out/scripts-old.inc"
