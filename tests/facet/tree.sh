# Sourced from compare.sh. Keep the real Item classes (including Qt signals) and cut out the scene and surface methods
# that can run without graphics hardware. The two sides share the separately checked regions and display transforms.
new="core/rect.cpp core/region.cpp"
itemgeometry
git -C "$ROOT" archive "$original:facet/src" scene | tar -x -C "$out/original"
sed -n '/^BorderRadius::BorderRadius()/,/^BorderRadius BorderRadius::from(/{/^BorderRadius BorderRadius::from(/!p}' "$ours/scene/borderradius.cpp" > "$out/radius.inc"
sed -n '/^class KWIN_EXPORT OutputTransform/,/^};/p' "$ours/core/output.h" > "$out/output-type.inc"
sed -n '/^OutputTransform::Kind OutputTransform::kind/,/^LogicalOutput::LogicalOutput/{/^LogicalOutput/!p}' "$ours/core/output.cpp" > "$out/output.inc"
sed '/^#include/d' "$ROOT/facet/rust/ffi/include/facet/transform.h" > "$out/transform.inc"
for side in old new; do
  from="$ours" namespace=KWin
  if [[ $side == old ]]; then from="$out/original" namespace=KWin::Before; fi
  {
    printf '#pragma once\nnamespace %s {\n' "$namespace"
    # The original's own round corners
    [[ $side == new ]] || sed -n '/^class KWIN_EXPORT BorderRadius/,/^};/p' "$from/scene/borderradius.h" | grep -v KDecoration3
    sed -n '/^namespace KWin$/,/^} .. namespace/p' "$from/scene/item.h" | sed '1,2d; $d' 
    sed -n '/^class KWIN_EXPORT RenderViewport/,/^};/p' "$from/core/renderviewport.h"
    cat "$ROOT/tests/facet/tree.h"
    echo '}'
  } > "$out/tree-$side.h"
  {
    printf 'namespace %s {\n' "$namespace"
    [[ $side == new ]] || sed -n '/^BorderRadius::BorderRadius()/,/^BorderRadius BorderRadius::from(/{/^BorderRadius BorderRadius::from(/!p}' "$from/scene/borderradius.cpp"
    sed -n '/^namespace KWin$/,/^} .. namespace/p' "$from/scene/item.cpp" | sed '1,2d; $d'
    sed -n '/^Rect RenderView::deviceRect()/,/^void RenderView::setRenderOffset(/{/^void RenderView::setRenderOffset/!p}
      /^RectF ItemView::calculateViewport(/,/^}/p; /^SurfaceItem \*ItemTreeView::scanoutCandidate(/,/^}/p' "$from/scene/scene.cpp"
    sed -n '/^namespace KWin$/,$p' "$from/core/renderviewport.cpp" | sed '1,2d; $d'
    sed -n '/^static Facet::Surface mapping(/,/^}/p; /^RegionF SurfaceItem::mapFromBuffer(/,/^}/p; /^WindowQuadList SurfaceItem::buildQuads(/,/^}/p
      /^void SurfaceItem::addDamage(/,/^}/p; /^std::optional<std::chrono::nanoseconds> SurfaceItem::frameTimeEstimation(/,/^}/p' "$from/scene/surfaceitem.cpp" | sed 's/std::chrono::steady_clock::now()/moment/'
    sed -n '/^static void forceVisible(/,/^}/p; /^void WindowItem::\(un\)\?refVisible(/,/^}/p; /^bool WindowItem::computeVisibility(/,/^}/p' "$from/scene/windowitem.cpp" | sed 's/WindowItem::/Shown::/; s/Q_ASSERT/\/\/ /' 
    sed -n '/^struct ClipCorner/,/^static bool checkForBlackBackground/{/^static bool checkForBlackBackground/!p}
      /^static Rect mapToDevice(/,/^static const bool s_forceSoftwareCursor/{/^static const bool s_forceSoftwareCursor/!p}
      /^struct PaintSource/,/^};/p; /^QList<Item \*> WorkspaceScene::layerCandidates(/,/^}/p
      /^static void \(accumulateRepaints\|resetRepaintsHelper\|addOpaqueRegionRecursive\)(/,/^}/p
      /^void WorkspaceScene::preparePaintSimpleScreen(/,/^}/p; /^struct PaintPass/,/^};/p; /^Region WorkspaceScene::collectDamage(/,/^}/p' "$from/scene/workspacescene.cpp" | sed 's/qobject_cast</dynamic_cast</g'
    echo 'Region WorkspaceScene::cull(const RenderViewport &viewport, const Region &deviceRegion) {'
    sed -n '/^bool WorkspaceScene::paintSimpleScreen(/,/^    renderer->renderBackground(/{ /^    auto \&renderer/d; /^    renderer->renderBackground/!p; }' "$from/scene/workspacescene.cpp" | sed '1,2d'
    printf 'return visible;\n}\n}\n'
  } > "$out/tree-$side.inc"
done
