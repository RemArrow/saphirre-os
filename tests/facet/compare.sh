#!/usr/bin/env bash
# Compares pieces of Facet that are now Rust with KWin's original C++: same results, and how fast each is. The original
# comes from the commit that imported it.
#   tests/facet/compare.sh                    all pieces, two at a time
#   tests/facet/compare.sh region [ROUNDS]    one of them
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/../../tools/common.sh"
pieces=$(cd "$ROOT/tests/facet" && printf '%s\n' *.cpp | sed 's/\.cpp$//')
ours="${OURS:-$ROOT/facet/src}"
export TARGET=target-facet
one_at_a_time light
ulimit -c 0 # a crash here is a finding, but nobody reads the dump
if [[ $# == 0 ]]; then
  "$ROOT/tools/cargo.sh" build --release --offline --quiet --manifest-path facet/rust/Cargo.toml --package facet
  mkdir -p "$ROOT/out"
  failed=0
  # shellcheck disable=SC2086
  printf '%s\n' $pieces | xargs -P 2 -I{} bash -c '"$0" {} > "$1/compare-{}.log" 2>&1 || { echo "FAIL {}"; exit 1; }' "$0" "$ROOT/out" || failed=1
  for name in $pieces; do echo "== $name"; grep -E 'error:|differ|decode|convert|largest' "$ROOT/out/compare-$name.log" | head -50; done
  exit $failed
fi
name="$1"; shift
out="$WORK/compare/$name"
rm -rf "$WORK/compare/${name:?}"
mkdir -p "$out/original"
original=$(git -C "$ROOT" log --format=%h -1 --grep='^Import KWin ')
git -C "$ROOT" archive "$original:facet/src" core 3rdparty | tar -x -C "$out/original"
sed -i 's|"core/|"original/core/|' "$out"/original/core/*
echo '#define KWIN_EXPORT' > "$out/kwin_export.h"
touch "$out/config-kwin.h"
# The original and our source files that take part.
old="" new="" here=""
# What else to do in the build environment before the compiler, for example to add to its flags or to libs
inside=""
# The classes from scene/itemgeometry.h without everything that needs OpenGL.
itemgeometry() {
  mkdir -p "$out/scene"
  { sed -n '/^struct GLVertex2D/,/^};/p' "$ROOT/facet/src/opengl/glvertexbuffer.h"
  sed -n '/^class KWIN_EXPORT WindowVertex/,/^};/p; /^class KWIN_EXPORT WindowQuad/,/^};/p; /^class KWIN_EXPORT RenderGeometry/,/^};/p; /^inline WindowVertex::WindowVertex()/,/^} .. namespace/{/^} .. /!p}' \
    "$ROOT/facet/src/scene/itemgeometry.h"; } > "$out/quads-types.inc"
  printf '#pragma once\n#include "core/rect.h"\n#include <QtGui>\n#include <span>\nnamespace KWin {\n#include "quads-types.inc"\n}\n' > "$out/scene/itemgeometry.h"
}
case $name in
  locker) . "$ROOT/tests/facet/locker.sh" ;;
  method) . "$ROOT/tests/facet/method.sh" ;;
  scripts) . "$ROOT/tests/facet/scripts.sh" ;;
  asks) . "$ROOT/tests/facet/asks.sh" ;;
  rulepage|framepage|edgepage|touchpage|effectpage|switchpage) . "$ROOT/tests/facet/pages.sh" ;;
  desktopspage) . "$ROOT/tests/facet/desktopspage.sh" ;;
  crtcs)
    new=core/rect.cpp
    git -C "$ROOT" show "$original:facet/src/backends/drm/drm_gpu.cpp" > "$out/original/drm_gpu.cpp"
    # What is wrong with it is at the top of crtcs.cpp.
    sed -i 's/^    std::expected<void, OutputError> ret;$/    std::expected<void, OutputError> ret = std::unexpected(OutputError{.code = OutputErrorCode::NotEnoughCrtcs, .message = QStringLiteral("More outputs are enabled than there are CRTCs")});/
      s/std::sort(connectors/std::stable_sort(connectors/; /^void DrmGpu::assignOutputLayers/,/^}/{
        s/if (!pipeline->enabled())/if (!pipeline->enabled() || !pipeline->crtc())/
        s/^ *QList<DrmPipelineLayer \*> layers = .*$/&\n            if (pipeline->output()->lease()) {\n                pipeline->setLayers(layers);\n                continue;\n            }/
      }
      /^std::expected<void, OutputError> DrmGpu::testPendingConfiguration/,/^}/s/^{$/{\n    m_lastLowBandwidthMode = m_forceLowBandwidthMode;/
      /^std::unique_ptr<DrmLease> DrmGpu::leaseOutputs/,/^}/{
        s/^\(.*= testPendingConfiguration();\)$/    auto revert = qScopeGuard([this] { revertPendingConfiguration(); });\n\1/
        s/^    QList<uint32_t> objects;$/    if (leavesFor(outputs)) {\n        revert.dismiss();\n        return nullptr;\n    }\n&/
        s/^\( *return std::make_unique<DrmLease>\)/        revert.dismiss();\n        for (DrmPipeline *other : std::as_const(m_pipelines)) {\n            if (!other->output()->lease() \&\& !outputs.contains(other->output())) {\n                other->applyPendingChanges();\n            }\n        }\n\1/
      }
      /^void DrmGpu::removeOutput(/,/^}/{
        s/^\( *m_pipelineMap.erase(.*\)$/    m_pendingModesetFrames.erase(output->pipeline());\n\1/
        s/if (m_pipelines.isEmpty())/if (m_pipelines.isEmpty() || !m_pendingModesetFrames.empty())/
      }
      /^std::expected<void, OutputError> DrmGpu::testPipelines/,/^}/{
        s/layer->setEnabled(true);/layer->setEnabled(true); layer->plain = true;/
        s/m_pipelines/pipelines/; s/^{$/{\n    auto pipelines = m_pipelines;\n    pipelines.removeIf([](DrmPipeline *pipeline) { return pipeline->output()->lease(); });/
      }' "$out/original/drm_gpu.cpp"
    [[ $(grep -c 'revert.dismiss\|qScopeGuard(\[this\] {\|m_lastLow\|Frames.erase(output\|Empty() || !m_p\|plain = true\|outputs.contains(other\|leavesFor\|pipelines.removeIf\|output()->lease()) {$' "$out/original/drm_gpu.cpp") == 11 ]] || die "the original is not what it was"
    sed -n '/^void DrmGpu::revertPendingConfiguration(/,/^}/p; /DrmGpu::unleasedPipelines(/,/^}/p' "$ours/backends/drm/drm_gpu.cpp" >> "$out/original/drm_gpu.cpp"
    sed -n '/^enum class OutputLayerType/,/^};/p' "$ours/core/outputlayer.h" > "$out/crtcs-types.inc"
    functions='/^static std::vector<Facet::Plane> describePlanes(/,/^}/p; /^DrmLease::/,/^}/p; /^[^ ]* DrmLease::/,/^}/p; /^FileDescriptor &DrmLease::/,/^}/p
      /^[^ ].* \*\?DrmGpu::\(initDrmResources\|updateOutputs\|removeOutputs\?\|findOutput\|checkCrtcAssignment\|testPendingConfiguration\|revertPendingConfiguration\|keepPendingConfiguration\|unleasedPipelines\|startOver\|lookAgain\|testPipelines\|leaseOutputs\|releaseUnusedBuffers\|isIdle\|needsModeset\|maybeModeset\|doModeset\|unusedModesetObjects\|releaseBuffers\|createLayers\|assignOutputLayers\)(/,/^}/p'
    clock='s/std::chrono::steady_clock::now()/theClock.now()/'
    sed -n "$functions" "$out/original/drm_gpu.cpp" | sed "$clock" > "$out/crtcs-old.inc"
    sed -n "$functions" "$ours/backends/drm/drm_gpu.cpp" | sed "$clock" > "$out/crtcs-new.inc" ;;
  modeset)
    new="core/rect.cpp core/colorspace.cpp core/colorpipeline.cpp"
    git -C "$ROOT" archive "$original:facet/src/backends" drm | tar -x -C "$out/original"
    sed -n '/^enum class OutputLayerType/,/^};/p' "$ours/core/outputlayer.h" > "$out/modeset-types.inc"
    for side in old new; do
      from="$ours/backends/drm"; [[ $side == new ]] || from="$out/original/drm"
      { sed -n '/^class DrmProperty$/,$p' "$from/drm_property.h" | sed '$d'
        sed -n '/^DrmProperty::DrmProperty(/,$p' "$from/drm_property.cpp" | sed '$d'; } > "$out/modeset-property-$side.inc"
      [[ $side == new ]] || sed -i '/^std::expected<void, OutputError> DrmPipeline::commitPipelinesLegacy(/,/^}/{
        s/^            pipeline->revertPendingChanges();$/            const State wanted = pipeline->m_pending;\n&/
        s/^            (void)pipeline->applyPendingChangesLegacy();$/            if (!pipeline->applyPendingChangesLegacy()) readAgain(pipeline->m_connector, pipeline->m_pending.crtc);\n            if (mode != CommitMode::CommitModeset) pipeline->m_pending = wanted;/
        s/^            pipeline->applyPendingChanges();$/            if (mode == CommitMode::CommitModeset) pipeline->applyPendingChanges();/
        /^        for (DrmObject \*obj : unusedObjects) {$/,/^        }$/d
        s/^    if (!ret) {$/    switchOff(ret, unusedObjects);\n&/
      }
      /^std::expected<void, OutputError> DrmPipeline::legacyModeset/,/^}/s/^    return {};$/    shownCrtc = m_pending.crtc;\n&/
      s/m_pending.crtc != m_next.crtc/m_pending.crtc != shownCrtc/
      s/^ *\(m_connector->hdrMetadata.setPropertyLegacy(.*)\);$/            if (!\1 \&\& (m_pending.hdr || toldHdr)) return DrmCommit::errnoToError();\n            toldHdr = blob != nullptr;/
      s/^ *\(m_connector->colorspace.setEnumLegacy(.*)\);$/            if (!\1 \&\& (m_pending.wcg || toldWideColor)) return DrmCommit::errnoToError();\n            toldWideColor = m_pending.wcg;/
      s/if (m_connector->colorspace.isValid()) {/if (m_connector->colorspace.isValid() \&\& (!m_pending.wcg || m_connector->colorspace.hasEnum(DrmConnector::Colorspace::BT2020_RGB))) {/' "$from/drm_pipeline_legacy.cpp"
      [[ $side == new || $(grep -c 'shownCrtc\|= wanted\|Modeset) pipeline->applyP\|(!m_connector->.* && (m_pending\|readAgain(\|switchOff(\| told[HW].* = ' "$from/drm_pipeline_legacy.cpp") == 10 ]] || die "the original is not what it was"
      sed -n '/^    enum class UnderscanOptions/,/^private:/p' "$from/drm_connector.h" | sed '$d' > "$out/modeset-connector-$side.inc"
      sed -n '/^    enum class TypeIndex/,/^private:/p' "$from/drm_plane.h" | sed '$d' > "$out/modeset-plane-$side.inc"
      sed -n '/^    DrmProperty modeId;/,/^private:/p' "$from/drm_crtc.h" | sed '$d' > "$out/modeset-crtc-$side.inc"
      # The variable for scaling gets read again for every wish.
      { sed -n '/^class DrmPipeline$/,/^};/p' "$from/drm_pipeline.h" | sed 's/^private:/public:/'
        sed -n '/^DrmConnector::DrmConnector(/,/^}/p; /^void DrmConnector::disable(/,/^}/p; /^DrmConnector::BroadcastRgbOptions /,/^}/p' "$from/drm_connector.cpp"
        sed -n '/^DrmPlane::DrmPlane(/,/^}/p; /^[^ ]* DrmPlane::\(disable\|set\|supportsTransformation\|outputTransformToPlaneTransform\)(/,/^}/p' "$from/drm_plane.cpp"
        sed -n '/^void DrmCrtc::disable(/,/^}/p' "$from/drm_crtc.cpp"
        sed -n '/^DrmPipeline::DrmPipeline(/,$p' "$from/drm_pipeline.cpp" | sed '$d
          s/^static const int s_forceScalingMode = \(.*\);$/static auto readScaling = [] { return int(\1); };\nstatic auto s_forceScalingMode = readScaling();/
          s/^static const auto s_forceScalingMode = /static auto readScaling = /; s/^}();$/};\nstatic auto s_forceScalingMode = readScaling();/'
        sed -n '/^static DrmPipelineLayer .findLayer(/,$p' "$from/drm_pipeline_legacy.cpp" | sed '$d'; } > "$out/modeset-$side.inc"
    done ;;
  commits)
    git -C "$ROOT" archive "$original:facet/src/backends" drm | tar -x -C "$out/original"
    # What is wrong with it is at the top of commits.cpp.
    sed -i 's/^        gainRealTime();$/&\n        TimePoint lastCheck;/; s/^                    if (m_committed) {$/                    lastCheck = std::chrono::steady_clock::now();\n&/
      s/^\( *\)timeout = m_commitPending.wait_for(lock, DrmGpu::s_pageflipTimeout) == .*$/\1const auto nextCheck = std::max(m_lastCommitTime, lastCheck) + DrmGpu::s_pageflipTimeout;\n\1m_commitPending.wait_until(lock, nextCheck);\n\1timeout = std::chrono::steady_clock::now() >= nextCheck;/' "$out/original/drm/drm_commit_thread.cpp"
    [[ $(grep -c 'lastCheck\|nextCheck' "$out/original/drm/drm_commit_thread.cpp") == 5 ]] || die "the original is not what it was"
    commit="$ours/backends/drm/drm_commit"
    clock='s/std::chrono::steady_clock::now()/theClock.now()/'
    { sed -n '/^class DrmCommit$/,/^};/p; /^class DrmAtomicCommit : /,/^};/p' "$commit.h" | sed 's/^\(private\|protected\):/public:/'
      sed -n '/^[^ ].* &\?DrmAtomicCommit::\(areBuffersReadable\|setDeadline\|isVrr\|modifiedPlanes\|merge\|setAllowedVrrDelay\|allowedVrrDelay\|targetPageflipTime\|isReadyFor\|isTearing\)(/,/^}/p' "$commit.cpp"; } > "$out/commits-commit.inc"
    for side in old new; do
      from="$ours/backends/drm/drm_commit_thread"; [[ $side == new ]] || from="$out/original/drm/drm_commit_thread"
      { sed -n '/^class DrmCommitThread : /,/^};/p' "$from.h" | sed 's/^private:/public:/; /Q_OBJECT/d'
        sed '1,/^{$/d' "$from.cpp" | tac | sed '0,/^}$/{//d}' | tac; } |
        sed "$clock; s/std::condition_variable/Condition/; s/std::mutex/Mutex/; s/std::this_thread::sleep_until/sleepUntil/; s/QThread/Thread/g; s/QMetaObject::invokeMethod/later/" > "$out/commits-$side.inc"
    done ;;
  modes)
    new=core/rect.cpp
    git -C "$ROOT" archive "$original:facet/src/backends" drm | tar -x -C "$out/original"
    # What is wrong with it is at the top of modes.cpp.
    sed -i 's/^\( *\)const auto modes = std::span(m_conn->modes, m_conn->count_modes);$/\1auto modes = std::span(m_conn->modes, m_conn->count_modes) | std::views::filter(isReal);/
      s/^    \/\/ parse edid$/    const Edid before = m_edid;/; s/if (!equal && m_conn->count_modes > 0)/if (!equal \&\& m_conn->count_modes > 0 \&\& !isGone)/
      s/^    \/\/ update modes$/    const bool isGone = m_conn->connection != DRM_MODE_CONNECTED;\n    const bool isAnother = before.isValid() \&\& m_edid.isValid() \&\& before.raw() != m_edid.raw();\n    if (isGone || (isAnother \&\& m_conn->count_modes == 0)) {\n        m_driverModes.clear();\n        m_modes.clear();\n    }/' "$out/original/drm/drm_connector.cpp"
    [[ $(grep -c 'filter(isReal)\|^        m_driverModes.clear();\|Edid before\|isGone' "$out/original/drm/drm_connector.cpp") == 7 ]] || die "the original is not what it was"
    sed '1,/^{$/d; /^LogicalOutput::LogicalOutput(/,$d; /^QDebug operator/,/^}$/d' "$ours/core/output.cpp" > "$out/modes-output.inc"
    for side in old new; do
      from="$ours/backends/drm"; [[ $side == new ]] || from="$out/original/drm"
      { sed -n '/^class DrmProperty$/,$p' "$from/drm_property.h" | sed '$d'
        sed -n '/^DrmProperty::DrmProperty(/,$p' "$from/drm_property.cpp" | sed '$d'; } > "$out/modes-property-$side.inc"
      { sed -n '/^class DrmConnector;$/,$p' "$from/drm_connector.h" | sed '$d; s/KWIN_EXPORT //; s/^private:/public:/; /^    friend QDebug/d; /^QDebug /d'
        sed '1,/^{$/d; /^QDebug &operator/,/^}$/d' "$from/drm_connector.cpp" | tac | sed '0,/^}$/{//d}' | tac; } > "$out/modes-$side.inc"
    done ;;
  monitor)
    new="core/rect.cpp core/region.cpp core/colorspace.cpp core/colorpipeline.cpp utils/version.cpp"
    git -C "$ROOT" archive "$original:facet/src/backends" drm | tar -x -C "$out/original"
    sed -n '/^enum class OutputLayerType/,/^};/p' "$ours/core/outputlayer.h" > "$out/monitor-layers.inc"
    sed -n '/^    enum class DpmsMode {/,/^    explicit BackendOutput(/p; /^    struct \(BpcRange\|Information\|State\)$/,/^    };/p' "$ours/core/backendoutput.h" | sed '/^    explicit /d' > "$out/monitor-types.inc"
    sed -n '/^class KWIN_EXPORT OutputChangeSet$/,/^};/p' "$ours/core/outputconfiguration.h" | sed 's/KWIN_EXPORT //' > "$out/monitor-changes.inc"
    git -C "$ROOT" show "$original:facet/src/wayland/externalbrightness_v1.cpp" > "$out/original/backlight.cpp"
    backlight='/^std::optional<double> ExternalBrightnessDeviceV1::observedBrightness(/,/^}/p'
    sed -n "$backlight" "$out/original/backlight.cpp" > "$out/monitor-backlight-old.inc"
    sed -n "$backlight" "$ours/wayland/externalbrightness_v1.cpp" > "$out/monitor-backlight-new.inc"
    # See the top of monitor.cpp.
    sed -i 's/ || \(m_connector->\)\?colorspace\.hasEnum(DrmConnector::Colorspace::BT2020_YCC)//' "$out/original/drm/drm_output.cpp"
    for side in old new; do
      from="$ours/backends/drm"; [[ $side == new ]] || from="$out/original/drm"
      # Without a function that nobody calls, and with switches from the environment that can change
      { sed -n '/^class KWIN_EXPORT DrmOutput /,/^};/p' "$from/drm_output.h" | sed 's/KWIN_EXPORT //; s/^private:/public:/; /Q_OBJECT/d'
        sed -n '/^static const auto s_disableTripleBuffering/,$p' "$from/drm_output.cpp" | sed '/^#include/d; /^DrmPlane::Transformations outputToPlaneTransform(/,/^}/d
          s/^static const bool s_allow/static bool s_allow/' | tac | sed '0,/^}$/{//d}' | tac; } > "$out/monitor-$side.inc"
    done ;;
  cast) . "$ROOT/tests/facet/cast.sh" ;;
  remote) . "$ROOT/tests/facet/remote.sh" ;;
  render) . "$ROOT/tests/facet/render.sh" ;;
  profile) . "$ROOT/tests/facet/profile.sh" ;;
  region) old="core/rect.cpp core/region.cpp" new="core/rect.cpp core/region.cpp" ;;
  color) old="core/colorspace.cpp" new="core/colorspace.cpp" ;;
  pipeline) old="core/colorspace.cpp core/colorpipeline.cpp" new="core/colorspace.cpp core/colorpipeline.cpp" ;;
  hardware)
    new="core/colorspace.cpp core/colorpipeline.cpp" here="before/drm_colorop.cpp drm_colorop.cpp"
    mkdir -p "$out/before" "$out/utils" # in a folder without the original types
    git -C "$ROOT" archive "$original:facet/src/backends/drm" drm_colorop.cpp drm_colorop.h | tar -x -C "$out/before"
    command cp -f "$ours"/backends/drm/drm_colorop.{cpp,h} "$out"
    # Next to ours, with the same types for colours, because those have a comparison of their own.
    sed -i 's/^namespace KWin$/namespace KWin::Original/' "$out"/before/drm_colorop.{cpp,h}
    # Not the part that asks the driver what there is. And an eighth of each table is enough.
    sed -i '/^class Drm[a-zA-Z]*;$/d; /^class DrmColorOp : public/,/^};/d; /^DrmColorOp::DrmColorOp(/,$d; s/i < m_maxSize; i++/i < m_maxSize; i += m_maxSize \/ 8/' "$out"/{before/,}drm_colorop.{cpp,h}
    for side in "$out" "$out/before"; do echo '}' >> "$side/drm_colorop.cpp"; done
    command cp -f "$ROOT/tests/facet/hardware.h" "$out/drm_object.h"
    touch "$out"/{drm_blob,drm_commit,drm_gpu,utils/envvar}.h ;;
  cursor) old="3rdparty/xcursor.c" ;;
  buffers)
    new="core/drm_formats.cpp"
    # What is wrong with these is at the top of buffers.cpp.
    sed -i 's/^    const int stride = options.size.width() \* 4;$/    if (isImpossible(options.size, 1, 1, 32, 1, INT_MAX)) {\n        return nullptr;\n    }\n&/' "$out/original/core/shmgraphicsbufferallocator.cpp"
    sed -i 's/^    const int paddedWidth = .*$/    if (isImpossible(size, 64, 256, info->bitsPerPixel, getpagesize(), INT_MAX)) {\n        return nullptr;\n    }\n&/' "$out/original/core/udmabufallocator.cpp"
    sed -i 's/^    const uint32_t stride = options.size.width() .*$/    if (options.size.width() < 0 || options.size.height() < 0 || qint64(options.size.width()) * info->bitsPerPixel \/ 8 > UINT_MAX || (!options.size.isEmpty() \&\& isImpossible(options.size, 1, 1, info->bitsPerPixel, m_alignment, UINT_MAX))) {\n        return nullptr;\n    }\n&/' "$out/original/core/hostmemoryallocator.cpp"
    sed -i 's/^    , m_size(attributes.pitch\[0\] \* attributes.height)$/    , m_size(size_t(attributes.pitch[0]) * attributes.height)/; s/^    attributes.width = gbm_bo_get_width(bo);$/    if (attributes.planeCount > 4) {\n        return std::nullopt;\n    }\n&/' "$out/original/core/gbmgraphicsbufferallocator.cpp"
    [[ $(cat "$out"/original/core/*allocator.cpp | grep -c 'isImpossible(\|m_size(size_t\|planeCount > 4') == 5 ]] || die "the original is not what it was"
    for side in old new; do
      from="$ours/core"; [[ $side == new ]] || from="$out/original/core"
      for file in udmabufallocator hostmemoryallocator shmgraphicsbufferallocator gbmgraphicsbufferallocator; do
        sed -n '/^class KWIN_EXPORT/,/^};/p' "$from/$file.h" | sed 's/KWIN_EXPORT //'
        sed '1,/^{$/d; /^#include/d; /Q_OBJECT/d' "$from/$file.cpp" | tac | sed '0,/^}/d' | tac
      done > "$out/buffers-$side.inc"
    done
    sed -n '/^struct DmaBufAttributes$/,/^};/p; /^struct ShmAttributes$/,/^};/p; /^struct HostMemoryAttributes$/,/^};/p' "$ours/core/graphicsbuffer.h" > "$out/buffers-types.inc" ;;
  choices)
    for file in utils/udev utils/orientationsensor backends/drm/drm_layer; do git -C "$ROOT" show "$original:facet/src/$file.cpp" > "$out/original/$(basename "$file").cpp"; done
    { sed -n '/^enum class OutputLayerType/,/^};/p' "$ours/core/outputlayer.h"; sed -n '/^enum class AccelerometerOrientation/,/^};/p' "$ours/utils/orientationsensor.h"; } > "$out/choices-types.inc"
    for side in old new; do
      from() { if [[ $side == new ]]; then echo "$ours/$1"; else echo "$out/original/$(basename "$1")"; fi; }
      { sed -n '/^std::vector<std::unique_ptr<UdevDevice>> Udev::listGPUs()/,/^}/p' "$(from utils/udev.cpp)"
        sed -n '/^void OrientationSensorSubscription::setReading(/,/^}/p' "$(from utils/orientationsensor.cpp)"
        sed -n '/^static .*(\(DrmPlane \*plane\)\?.*)\( const)\)\?$/,/^}/p; /^static_assert/p; /^DrmPipelineLayer::DrmPipelineLayer(/,/^}/p' "$(from backends/drm/drm_layer.cpp)"; } > "$out/choices-$side.inc"
    done ;;
  theme)
    for file in cursortheme.{cpp,h} svgcursorreader.{cpp,h}; do git -C "$ROOT" show "$original:facet/src/utils/$file" > "$out/original/$file"; done
    # As in what we ship. Otherwise Qt ends the program for a size that isn't a number.
    inside='flags+=" -DQT_NO_DEBUG"'
    # See the top of theme.cpp.
    sed -i 's/^        QImage image(bounds.size() \* devicePixelRatio, .*$/        if (isTooMuch(bounds.size() * devicePixelRatio)) {\n            return {};\n        }\n&/' "$out/original/svgcursorreader.cpp"
    [[ $(grep -c 'isTooMuch(' "$out/original/svgcursorreader.cpp") == 1 ]] || die "the original is not what it was"
    for side in old new; do
      from="$ours/utils"; [[ $side == old ]] && from="$out/original"
      for file in cursortheme.h svgcursorreader.h svgcursorreader.cpp cursortheme.cpp; do sed '1,/^{$/d; /^} .. namespace KWin$/,$d; s/KWIN_EXPORT //' "$from/$file"; done > "$out/theme-$side.inc"
    done ;;
  timing)
    old="core/renderjournal.cpp" new="core/rect.cpp"
    for side in old new; do
      from="$ours/core"; [[ $side == new ]] || from="$out/original/core"
      { sed '1,/^{$/d; /^} .. namespace KWin$/,$d; /Q_OBJECT/d; s/KWIN_EXPORT //; s/^Q_SIGNALS:/public:/; /^class [A-Z][A-Za-z]*\(Item\|Output\|Layer\);$/d; /^class Item;$/d' "$from/renderloop.h"
        sed '1,/^{$/d; /^} .. namespace KWin$/,$d; s/KWIN_EXPORT //; /^class [A-Z][A-Za-z]*;$/d' "$from/renderloop_p.h"
        sed '1,/^{$/d; /^} .. namespace KWin$/,$d; s/std::chrono::steady_clock::now()/theClock.now()/g' "$from/renderloop.cpp"; } > "$out/timing-$side.inc"
    done ;;
  transform)
    old="core/rect.cpp core/region.cpp" new="core/rect.cpp core/region.cpp"
    sed -n '/^class KWIN_EXPORT OutputTransform/,/^};/p' "$out/original/core/output.h" > "$out/OutputTransform.h"
    functions='/^OutputTransform::Kind OutputTransform::kind/,/^LogicalOutput::LogicalOutput/{/^LogicalOutput/!p}'
    sed -n "$functions" "$out/original/core/output.cpp" > "$out/OutputTransform-old.inc"
    sed -n "$functions" "$ours/core/output.cpp" > "$out/OutputTransform-new.inc" ;;
  gestures)
    git -C "$ROOT" archive "$original:facet/src" gestures.cpp gestures.h effect/globals.h | tar -x -C "$out/original"
    sed -i '/^Q_DECLARE_METATYPE(std::/d' "$out/original/effect/globals.h" # once is enough
    command cp -f "$ours"/gestures.{cpp,h} "$out"
    old=gestures.cpp here=gestures.cpp ;;
  placement)
    git -C "$ROOT" show "$original:facet/src/placement.cpp" > "$out/original/placement.cpp"
    functions='/^std::optional<PlacementCommand> Placement::placeAtRandom/,/^}/p; /^static inline bool isIrrelevant/,/^QPointF Workspace::cascadeOffset/{/^QPointF/!p}
      /^RectF Placement::cascadeIfCovering/,/^}/p; /^static qreal packPosition(/,/^}/p; /^qreal Workspace::packPosition/,/^}/p'
    sed -n "$functions" "$out/original/placement.cpp" > "$out/placement-old.inc"
    sed -n "$functions" "$ours/placement.cpp" > "$out/placement-new.inc" ;;
  wheel)
    git -C "$ROOT" archive "$original:facet/src" wayland/pointer.cpp wayland/pointer_p.h | tar -x -C "$out/original"
    sed -n '/^    struct AxisAccumulator/,/^    };/p' "$out/original/wayland/pointer_p.h" > "$out/axis.inc"
    functions='/^bool PointerInterfacePrivate::AxisAccumulator/,/^}/p; /^static void updateAccumulators/,/^}/p'
    sed -n "$functions" "$out/original/wayland/pointer.cpp" > "$out/wheel-old.inc" ;;
  animate)
    new="core/rect.cpp core/region.cpp"
    mkdir -p "$out/effect"
    { printf '#pragma once\n#include <QtCore>\nnamespace KWin {\n'
      sed -n '/^class KWIN_EXPORT FPx2/,/^};/{s/KWIN_EXPORT//p;t;p}' "$ours/effect/animationeffect.h"
      echo 'struct Types {'
      sed -n '/^    enum \(Anchor\|Attribute\|MetaType\) [:{]/,/^    };/p' "$ours/effect/animationeffect.h"
      printf '};\n}\n'; } > "$out/effect/animationeffect.h"
    git -C "$ROOT" show "$original:facet/src/effect/animationeffect.cpp" > "$out/original/animationeffect.cpp"
    functions='/^#define RELATIVE_XY/,/^ .*meta))}/p; /^static [a-zA-Z0-9_: ]* \(known\|change\|running\|xCoord\|yCoord\|fixOvershoot\)(/,/^}/p; /^static inline float geometryCompensation(/,/^}/p
      /^[a-z]* AnimationEffect::\(validate\|metaData\|setMetaData\|clipRect\|interpolated\|progress\|paintWindow\|updateLayerRepaints\)(/,/^}/p; /^Rect AnimationEffect::clipRect(/,/^}/p'
    sed -n "$functions" "$out/original/animationeffect.cpp" > "$out/animate-old.inc"
    sed -n "$functions" "$ours/effect/animationeffect.cpp" > "$out/animate-new.inc" ;;
  fold)
    sed -n '/^    static double interpolate(/,/^    }/p' "$ours/effect/effect.h" > "$out/interpolate.inc"
    itemgeometry
    new="core/rect.cpp core/region.cpp" here=quads-new.cpp
    sed -n '/^WindowQuad WindowQuad::makeSubQuad/,/^void RenderGeometry::copy/{/^void RenderGeometry/!p}' "$ours/scene/itemgeometry.cpp" > "$out/quads-new.inc"
    printf '#include "facet/quads.h"\nnamespace KWin {\n#include "quads-new.inc"\n}\n' > "$out/quads-new.cpp"
    for file in glide sheet fallapart slidingpopups; do
      git -C "$ROOT" show "$original:facet/src/plugins/$file/$file.cpp" > "$out/original/$file.cpp"
      functions='/^void .*Effect::apply(/,/^}/p; /^[a-zA-Z]* SlidingPopupsEffect::\(setupAnimData\|damagedLogicalArea\|paintWindow\)(/,/^}/p'
      sed -n "$functions" "$out/original/$file.cpp" >> "$out/fold-old.inc"
      sed -n "$functions" "$ours/plugins/$file/$file.cpp" >> "$out/fold-new.inc"
    done ;;
  pointer)
    for effect in mouseclick magnifier trackmouse startupfeedback; do
      git -C "$ROOT" show "$original:facet/src/plugins/$effect/$effect.cpp" > "$out/$effect"
    done
    sed -n '/^float MouseClickEffect::compute/,/^}/p; /^bool MouseClickEffect::is\(Pressed\|Released\)/,/^}/p' "$out/mouseclick" > "$out/click.inc"
    sed -n '/static const int num_segments/,/vbo->setVertices/{/GLVertexBuffer\|vbo->/!p}' "$out/mouseclick" > "$out/circle.inc"
    sed -n '/float frameAlpha = /,+1p; /const int step =/p; /const int radius = /,+2p' "$out/mouseclick" | head -6 | sed '/for (auto/d;s/dirtyRegion +=/dirtyRegion =/' > "$out/rings.inc"
    sed -n '/^const int FRAME_WIDTH/p; /^Rect MagnifierEffect::/,/^}/p' "$out/magnifier" > "$out/lens.inc"
    sed -n '/double diff =/,/^    }$/{/^    }$/!p}; /RectF srcArea/,+2p; /RectF areaF/,/vbo->setVertices/{/vbo->/!p}' "$out/magnifier" > "$out/frame.inc"
    sed -n '/^static const int BOUNCE_DURATION/,/^    0, 1/p; /^QPointF StartupFeedbackEffect::feedbackOffset/,/^}/p' "$out/startupfeedback" > "$out/offset.inc"
    sed -n '/m_progress = .*BOUNCE_DURATION/,/transform.translate/p; /m_frame = qRound/p' "$out/startupfeedback" > "$out/bounce.inc"
    sed -n '/    m_angle = /p; /void TrackMouseEffect::toggle()/,/^}/{/switch (m_state)/,/^    }/p}' "$out/trackmouse" > "$out/toggle.inc"
    sed -n '/void TrackMouseEffect::slotMouseChanged/,/^}/{/switch (m_state)/,/^    }/p}' "$out/trackmouse" > "$out/track.inc" ;;
  night)
    git -C "$ROOT" archive "$original:facet/src/plugins" nightlight | tar -x -C "$out/original"
    for side in old new; do
      from="$ours/plugins/nightlight"; [[ $side == new ]] || from="$out/original/nightlight"
      { sed -n '/^typedef QPair/p; /^class KWIN_EXPORT NightLightManager /,/^};/p' "$from/nightlightmanager.h" | sed 's/KWIN_EXPORT //; /Q_OBJECT/d; s/^\(private\|public Q_SLOTS\|Q_SIGNALS\):/public:/'
        sed '1,/^{$/d; /^} .. namespace KWin$/,$d; s/QDateTime::currentDateTime()/world->now()/' "$from/nightlightmanager.cpp"; } > "$out/night-$side.inc"
    done
    # What is wrong with it is at the top of night.cpp.
    sed -i '/^void NightLightManager::resetQuickAdjustTimer(/,/^}/{
        s/^    if (tempDiff > TEMPERATURE_STEP) {$/    cancelAllTimers();\n&/
        s/^        resetSlowUpdateTimers();$/        if (targetTemperature != m_currentTemperature) { commitGammaRamps(targetTemperature); }\n&/
      }
      s/^    resetQuickAdjustTimer((int)previewTemp);$/    if (std::abs(int(previewTemp) - m_currentTemperature) > TEMPERATURE_STEP) {\n    &\n    } else {\n        cancelAllTimers();\n        if (int(previewTemp) != m_currentTemperature) { commitGammaRamps(previewTemp); }\n    }/
      s/msecsTo(m_prev.second) \* TEMPERATURE_STEP \/ std::abs(m_targetTemperature - m_currentTemperature);/msecsTo(m_prev.second) \/ ((std::abs(m_targetTemperature - m_currentTemperature) + TEMPERATURE_STEP - 1) \/ TEMPERATURE_STEP);/
      ' "$out/night-old.inc"
    [[ $(grep -c '^    cancelAllTimers();$\|commitGammaRamps(targetTemperature); }\|commitGammaRamps(previewTemp); }\|TEMPERATURE_STEP - 1) / TEMP' "$out/night-old.inc") == 7 ]] || die "the original is not what it was"
    inside='flags+=" -I/usr/include/KNightTime" libs=-lKNightTime' ;;
  zoom)
    new="core/rect.cpp core/region.cpp"
    git -C "$ROOT" archive "$original:facet/src/plugins" zoom | tar -x -C "$out/original"
    for side in old new; do
      from="$ours/plugins/zoom/zoom"; [[ $side == new ]] || from="$out/original/zoom/zoom"
      # Without what draws
      { sed -n '/^class ZoomEffect : /,/^};/p' "$from.h" | sed '/Q_OBJECT/d; s/^private\( Q_SLOTS\)\?:/public:/'
        sed '1,/^namespace KWin$/d; /^} .. namespace/,$d' "$from.cpp" | sed '0,/^{$/d; /^    ensureResources();/d; s/QTime::currentTime()/world->time/
          s/std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch()).count()/world->time.count/
          /^[^ ].* \*\?ZoomEffect::\(ensureOffscreenData\|shaderForZoom\|paintScreen\)(/,/^}/d'; } > "$out/zoom-$side.inc"
    done
    # What is wrong with it is at the top of zoom.cpp.
    sed -i 's/^    QTime m_last/    Moment m_last/
      s/^    switch (m_mouseTracking) {$/    switch (m_mouseTracking > 4u ? MouseTrackingProportional : m_mouseTracking) {/
      s/^\( *m_[xy]Move = \)(\(.*\)) \/ m_zoom;$/\1pushed(\2, m_zoom);/
      s/^            m_prevPoint = m_cursorPoint;$/&\n            m_focusPoint.reset();/
      s/^    m_targetZoom = value;$/&\n    if (newActive \&\& !oldActive \&\& m_zoomFactor > 1 \&\& ZoomConfig::enableTextCaretTracking() \&\& world->typing \&\& !world->withPointer) {\n        moveFocus(world->typing->center());\n    }/
      /^void ZoomEffect::moveFocus(/,/^}/s/m_zoom == 1.0/!isActive()/
      /^void ZoomEffect::prePaintScreen(/,/^}/s/^    if (m_zoom == 1.0) {$/    if (!isActive()) {/' "$out/zoom-old.inc"
    [[ $(grep -c 'Moment m_last\|> 4u ? \| = pushed(\|^            m_focusPoint.reset();\|world->typing->center()\|^    if (!isActive()) {' "$out/zoom-old.inc") == 11 ]] || die "the original is not what it was" ;;
  shot)
    new="core/rect.cpp core/region.cpp"
    git -C "$ROOT" archive "$original:facet/src/plugins" screenshot | tar -x -C "$out/original"
    sed -n '/^enum ScreenShotFlag {/,/^Q_DECLARE_FLAGS/p' "$ours/plugins/screenshot/screenshot.h" > "$out/shot-flags.inc"
    for side in old new; do
      from="$ours/plugins/screenshot"; [[ $side == new ]] || from="$out/original/screenshot"
      sed -n '/^static bool shouldFilterWindowFromCapture(/,/^}/p; /^static .* \(readBack\|takeScreenShot\)(/,/^}/p; /^std::optional<QImage> ScreenShotManager::/,/^}/p' "$from/screenshot.cpp" |
        sed 's/KWin::takeScreenShot(/New::takeScreenShot(/' > "$out/shot-$side.inc"
    done
    # What is wrong with it is at the top of shot.cpp.
    sed -i 's/^    const auto offscreenTexture = GLTexture::allocate(GL_RGBA8, \(.*\));$/    if (!fits(\1)) { return std::nullopt; }\n&/
      s/^    GLFramebuffer offscreenTarget(offscreenTexture.get());$/&\n    if (!offscreenTarget.valid()) { return std::nullopt; }/
      s/^    GLFramebuffer::popFramebuffer();$/&\n    if (checkGLError("")) { return std::nullopt; }/' "$out/shot-old.inc"
    [[ $(grep -c '^    if (.*) { return std::nullopt; }$' "$out/shot-old.inc") == 7 ]] || die "the original is not what it was" ;;
  gamepad)
    git -C "$ROOT" archive "$original:facet/src/plugins" gamecontroller | tar -x -C "$out/original"
    for side in old new; do
      from="$ours/plugins/gamecontroller"; [[ $side == new ]] || from="$out/original/gamecontroller"
      cat "$from"/{emulatedinputdevice,gamecontroller}.{h,cpp} | sed '/^#/d; /Q_OBJECT/d; /^namespace KWin$/,/^{/d; /^} \/\/ namespace KWin/d; s/^private:/public:/; s/public QObject/public World::Object/' > "$out/gamepad-$side.inc"
    done
    # What is wrong with it is at the top of gamepad.cpp.
    sed -i 's|^ *// Recovered / Synced. Back to main loop$|if (m_inputdevice) { m_inputdevice->emulateInputDevice(ev); }|' "$out/gamepad-old.inc"
    [[ $(grep -c '^if (m_inputdevice) {' "$out/gamepad-old.inc") == 1 ]] || die "the original is not what it was" ;;
  rebinds)
    git -C "$ROOT" archive "$original:facet/src/plugins" buttonrebinds | tar -x -C "$out/original"
    for side in old new; do
      from="$ours/plugins/buttonrebinds"; [[ $side == new ]] || from="$out/original/buttonrebinds"
      # Everything but the constructor, which waits for changes of the file
      cat "$from"/buttonrebindsfilter.{h,cpp} | sed '/^#/d; /Q_OBJECT/d; /Q_ENUM/d; s/^private:/public:/; /^ButtonRebindsFilter::ButtonRebindsFilter()/,/^}/d' > "$out/rebinds-$side.inc"
    done
    # What is wrong with it is at the top of rebinds.cpp.
    sed -i 's/^\( *\)const auto keyboardModsRaw = entry.last().toInt(&ok);$/\1const bool valid = ok;\n&\n\1ok \&= valid;/' "$out/rebinds-old.inc"
    [[ $(grep -c 'ok &= valid;' "$out/rebinds-old.inc") == 1 ]] || die "the original is not what it was"
    sed -i 's/^\( *\)QMetaObject::invokeMethod(this, .*/\1KWin::later = true;/' "$out/rebinds-new.inc"
    inside='flags+=" -I/usr/include/KF6/KConfig -I/usr/include/KF6/KConfigCore" libs=-lKF6ConfigCore' ;;
  screen)
    new="core/rect.cpp core/region.cpp"
    for effect in blur/blur screentransform/screentransform windowview/windowvieweffect showfps/showfpseffect; do
      git -C "$ROOT" show "$original:facet/src/plugins/$effect.cpp" > "$out/original/$(basename "$effect").cpp"
    done
    git -C "$ROOT" show "$original:facet/src/effect/quickeffect.cpp" > "$out/original/quickeffect.cpp"
    for side in old new; do
      dir="$out/original"; [[ $side == new ]] && dir="$out/new" && mkdir "$dir" && command cp "$ours"/{plugins/{blur/blur,screentransform/screentransform,windowview/windowvieweffect,showfps/showfpseffect},effect/quickeffect}.cpp "$dir"
      sed -n '/^KWin::QuickSceneView \*QuickSceneEffect::getView(/,/^}/p' "$dir/quickeffect.cpp" > "$out/views-$side.inc"
      { sed -n '/^static QMatrix4x4 colorTransformMatrix(/,/^}/p; /^void BlurEffect::initBlurStrengthValues()/,/^}/p; /^bool BlurEffect::shouldBlur(/,/^}/p' "$dir/blur.cpp"
        echo 'void BlurEffect::reconfigure() {'
        [[ $side == new ]] || echo '    initBlurStrengthValues();'
        sed -n '/^    int blurStrength = /,/^    m_colorMatrix = /p; /^    const auto blur = /,/^    m_colorMatrix = /p' "$dir/blur.cpp"
        # From blur(), everything that isn't OpenGL.
        echo '} void BlurEffect::blur(const Viewport &viewport, const EffectWindow *w, const Region &deviceRegion, const WindowPaintData &data) {'
        sed -n '/Compute the effective blur shape/,/Maybe reallocate/p; /    \/\/ Upload the geometry/,/^        vbo->unmap/p; /    \/\/ Nothing in between/,/^        vbo->unmap/p' "$dir/blur.cpp"
        echo '    }'; sed -n '/^        const RectF transformedRect = /,/translated(-scaled/p; /^        const RectF nativeBox = Facet/,/;$/p' "$dir/blur.cpp"
        echo '    box = nativeBox; }'; } > "$out/blur-$side.inc"
      { sed -n '/^qreal transformAngle(/,/^}/p; /^static GLVertexBuffer \*texturedRectVbo(/,/^}/p; /^static [a-zA-Z]* lerp(/,/^}/p' "$dir/screentransform.cpp"
        echo 'static void gesture(ElectricBorder border, const QPointF &deltaProgress) {'
        sed -n '/const int maxDelta/,/^    };/{/^    };/!p}; /partialActivate(Facet/p' "$dir/windowvieweffect.cpp"; echo '}'; } > "$out/rotate-$side.inc"
    done ;;
  slide)
    new="core/rect.cpp core/region.cpp"
    git -C "$ROOT" archive "$original:facet/src" effect/springmotion.{cpp,h} plugins/slide/slide.{cpp,h} | tar -x -C "$out/original"
    for side in old new; do
      { files="$ours/plugins/slide"
        if [[ $side == old ]]; then files="$out/original/plugins/slide"; cat "$out"/original/effect/springmotion.{h,cpp}; fi
        cat "$files"/slide.{h,cpp}; } | sed '/^#/d; /Q_OBJECT/d; /Q_PROPERTY/d; /^namespace KWin$/,/^{/d; /^} \/\/ namespace KWin/d; s/^private\( Q_SLOTS\)\?:/public:/; s/KWIN_EXPORT //' > "$out/slide-$side.inc"
    done ;;
  slideback)
    git -C "$ROOT" archive "$original:facet/src/plugins/slideback" motionmanager.{h,cpp} slideback.cpp | tar -x -C "$out/original"
    for side in old new; do
      dir="$out/original"; [[ $side == new ]] && dir="$ours/plugins/slideback"
      sed '/^#/d; /^namespace KWin$/,+1d; /^} .. namespace/d' "$dir"/motionmanager.{h,cpp} > "$out/motion-$side.inc"
      sed -n '/^[A-Za-z]* SlideBackEffect::\(windowRaised\|getSlideDestination\|isWindowUsable\|intersects\|getModalGroupGeometry\)(/,/^}/p' "$dir/slideback.cpp" >> "$out/slideback-$side.inc"
    done ;;
  effectviews)
    new="core/rect.cpp core/region.cpp"
    git -C "$ROOT" archive "$original:facet/src" effect | tar -x -C "$out/original"
    mkdir -p "$out/effect"
    state() { sed -n '/^class KWIN_EXPORT EffectToggl/,/^};/p' "$1/effect/effecttogglablestate.h" | sed 's/KWIN_EXPORT //; s/public QObject/public Thing/; /Q_OBJECT\|Q_ENUM/d; s/^Q_SIGNALS:/public:/; s/^\(private\|protected\):/public:/'; }
    { printf '#pragma once\n#include <QtGui>\n#include <functional>\nnamespace KWin {\nstruct LogicalOutput;\nstruct Effect;\n'
      sed -n '/^enum class \(Swipe\|Pinch\)Direction {/,/^};/p; /^enum ElectricBorder [:{]/,/^};/p' "$ours/effect/globals.h"
      cat << 'EOF'
struct QAction
{
    std::vector<std::function<void()>> calls;
    void triggered() { }
    void trigger() { for (const auto &call : calls) { call(); } }
};
struct Thing
{
    Thing *above;
    Thing(Thing *above = nullptr) : above(above) { }
    Thing *parent() const { return above; }
    static void connect(QAction *action, void (QAction::*)(), auto *self, auto what)
    {
        action->calls.push_back([self, what] { if constexpr (std::is_member_function_pointer_v<decltype(what)>) { (self->*what)(); } else { what(); } });
    }
};
namespace Facet { enum class Toggled; }
EOF
      state "$ours" | sed 's/(Effect \*parent)/(Thing *parent)/'; echo '}'; } > "$out/effect/effecttogglablestate.h"
    { printf '#pragma once\nnamespace KWin {\n'; sed -n '/^class KWIN_EXPORT FPx2/,/^};/{s/KWIN_EXPORT//p;t;p}' "$ours/effect/animationeffect.h"
      echo 'struct AnimationEffect {'; sed -n '/^    enum \(Anchor\|Attribute\|MetaType\) [:{]/,/^    };/p' "$ours/effect/animationeffect.h"; printf '};\n}\n'; } > "$out/effect/animationeffect.h"
    state "$out/original" | sed 's/(Effect \*parent)/(Thing *parent)/' > "$out/effectviews-state.inc"
    sed -n '/^struct Pointer\(Motion\|Button\|Axis\)Event/,/^};/p; /^struct TabletTool\(Proximity\|Tip\|Axis\)Event/,/^};/p' "$ours/input_event.h" > "$out/effectviews-events.inc"
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      { sed '1,/^{$/d; /^#include "moc_/d' "$from/effect/effecttogglablestate.cpp" | tac | sed '0,/^}/{//d}' | tac | sed 's/QObject(/Thing(/; s/const QObject /const Thing /; s/EffectTogglableState(Effect \*/EffectTogglableState(Thing */'
        sed -n '/^class Q_DECL_HIDDEN OffscreenQuickView::Private/,/^};/p; /^void OffscreenQuickView::\(handle[A-Za-z]*\|forwardPointer\(Motion\|Button\)Event\|forwardTouchCancel\)(/,/^}/p
          /^bool OffscreenQuickView::\(Private::sendTouch\|forwardTouch[A-Za-z]*\)(/,/^}/p; /^void OffscreenQuickView::Private::\(wake\|sendMouse\|updateTouchState\)(/,/^}/p' "$from/effect/offscreenquickview.cpp"
        sed -n '/^\(void\|bool\|QuickSceneView \*\) *QuickSceneEffect::\(pointer\|touch\|tabletTool\|viewAt\)[A-Za-z]*(/,/^}/p' "$from/effect/quickeffect.cpp"
        sed -n '/^static bool \(tell\|ask\)All(/,/^}/p; /^bool EffectsHandler::\(pointer\|touch\|tablet\)[A-Za-z]*(/,/^}/p' "$from/effect/effecthandler.cpp"
        sed -n '/^void EffectFrameQuickScene::reposition()/,/^}/p' "$from/effect/effectframe.cpp" | sed 's/EffectFrameQuickScene/Frame/'
        sed -n '/^void Effect::setPositionTransformations(/,/^}/p; /^std::chrono::milliseconds Effect::animationTime(/,/^}/p' "$from/effect/effect.cpp" | sed 's/^\(.*\) Effect::/static \1 /'
        sed -n '/^static QString attributeString(/,/^}/p' "$from/effect/anidata.cpp"
        echo 'static RectF oldPicture(const RectF &expandedGeometry, const RectF &frameGeometry, const OldPicture *offscreenData) {'
        sed -n '/^bool CrossFadeEffect::drawWindow(/,/^}/{/^    const qreal widthRatio/,/^    RectF visibleRect = /p; /^    const RectF visibleRect = /p}' "$from/effect/offscreeneffect.cpp"
        echo 'return visibleRect; }'; } > "$out/effectviews-$side.inc"
    done ;;
  endings)
    sed -n '/^bool AnimationEffect::cancel(/,/^}/p; /^void AnimationEffect::postPaintScreen(/,/^}/p; /^void AnimationEffect::_windowDeleted(/,/^}/p' "$ours/effect/animationeffect.cpp" > "$out/endings-new.inc" ;;
  retarget)
    functions='/^bool AnimationEffect::\(retarget\|freezeInTime\|redirect\|complete\)(/,/^}/p'
    git -C "$ROOT" show "$original:facet/src/effect/animationeffect.cpp" | sed -n "$functions" > "$out/retarget-old.inc"
    sed -n "$functions" "$ours/effect/animationeffect.cpp" > "$out/retarget-new.inc"
    sed -n '/^    bool change(quint64 id/,/^    }/p' "$ours/effect/animationeffect.cpp" > "$out/retarget-class.inc" ;;
  lamp)
    itemgeometry
    new="core/rect.cpp core/region.cpp" here=quads-new.cpp
    sed -n '/^WindowQuad WindowQuad::makeSubQuad/,/^void RenderGeometry::copy/{/^void RenderGeometry/!p}' "$ours/scene/itemgeometry.cpp" > "$out/quads-new.inc"
    printf '#include "facet/quads.h"\nnamespace KWin {\n#include "quads-new.inc"\n}\n' > "$out/quads-new.cpp"
    git -C "$ROOT" show "$original:facet/src/plugins/magiclamp/magiclamp.cpp" > "$out/original/magiclamp.cpp"
    functions='/^static .* surroundings(/,/^}/p; /^void MagicLampEffect::apply(/,/^}/p'
    # The correction that is explained at the top of lamp.cpp.
    sed -n "$functions" "$out/original/magiclamp.cpp" | sed 's/std::min(\(offset.*\), 1.0f);/std::min(std::abs(\1), 1.0f);/' > "$out/lamp-old.inc"
    sed -n "$functions" "$ours/plugins/magiclamp/magiclamp.cpp" > "$out/lamp-new.inc" ;;
  notice)
    new="core/rect.cpp core/region.cpp"
    git -C "$ROOT" show "$original:facet/src/plugins/slidingnotifications/slidingnotifications.cpp" > "$out/original/notice.cpp"
    sed -n '/^static qreal minOr(/,/^static qreal springConstantFactor()/{/springConstantFactor/!p}' "$out/original/notice.cpp" > "$out/notice-old.inc"
    sed -n '/^static QPointF slideOffset(/,/^}/p' "$ours/plugins/slidingnotifications/slidingnotifications.cpp" > "$out/notice-new.inc" ;;
  drag)
    new="core/rect.cpp core/region.cpp utils/gravity.cpp"
    git -C "$ROOT" show "$original:facet/src/window.cpp" > "$out/original/window.cpp"
    functions='/^static RegionF interactiveMoveResizeVisibleSubrectRegion(/,/^}/p; /^struct DragLimits/,/^};/p
      /^std::optional<QPointF> Window::confineInteractive/,/^}/p; /^RectF Window::nextInteractiveResizeGeometry(/,/^}/p
      /^void Window::checkQuickTilingMaximizationZones(/,/^    if (mode != electricBorderMode())/p'
    # Of the last one only what it finds out, not what it does about it.
    found='s/^    if (mode != electricBorderMode()) {/    zone = {mode, innerBorder};\n}/'
    sed -n "$functions" "$out/original/window.cpp" | sed "$found" > "$out/drag-old.inc"
    sed -n "$functions" "$ours/window.cpp" | sed "$found" > "$out/drag-new.inc" ;;
  snapping)
    new=utils/gravity.cpp
    git -C "$ROOT" show "$original:facet/src/workspace.cpp" > "$out/original/workspace.cpp"
    functions='/^static bool canSnap/,/^RectF Workspace::adjustWindowSize/{/^RectF/!p}; /^RectF Workspace::adjustWindowSize/,/^}/p'
    sed -n "$functions" "$out/original/workspace.cpp" > "$out/snapping-old.inc"
    sed -n "$functions" "$ours/workspace.cpp" > "$out/snapping-new.inc" ;;
  steps)
    new="core/rect.cpp utils/gravity.cpp"
    git -C "$ROOT" show "$original:facet/src/window.cpp" > "$out/original/window.cpp"
    { echo 'struct Options {'; sed -n '/^    enum MouseCommand/,/^    };/p' "$ours/options.h"; echo '    bool reasonable, raises;
    bool focusPolicyIsReasonable() const { return reasonable; }
    bool isClickRaise() const { return raises; } };
static Options theOptions, *options = &theOptions;'; } > "$out/steps-commands.inc"
    functions='/^void Window::updateInteractiveMoveResize(/,/^}/p; /^bool Window::performMousePressCommand(/,/^}/p'
    sed -n "$functions" "$out/original/window.cpp" > "$out/steps-old.inc"
    sed -n "$functions" "$ours/window.cpp" > "$out/steps-new.inc" ;;
  devices)
    # Whole files, with a libinput that is made up, and stand-ins for everything of KWin's around them.
    git -C "$ROOT" archive "$original:facet/src" backends/libinput | tar -x -C "$out/original"
    # What is wrong with the original, see devices.cpp.
    sed -i 's/toCubicSpline()\.first(2)/toCubicSpline().mid(0, 2)/
      s/workspace()->findOutput(output) != nullptr/workspace() \&\& &/
      /{ConfigKey::OutputName, /d; /{ConfigKey::OutputUuid, /s/&Device::setOutputUuid/\&Device::setConfigOutputName/
      /^void Device::setConfigOutputName/,/^}/{s/&name/\&uuid/; /^    if (name == /,/^    }/d; /^    if (m_outputUuid/,/^    }/c\
        const bool chosen = m_config.hasKey("OutputUuid") || m_config.hasKey("OutputName");\
        const QString before = m_config.hasKey("OutputUuid") ? QString() : m_config.readEntry("OutputName", QString());\
        const QString name = chosen ? before : QString::fromLocal8Bit(libinput_device_get_output_name(m_device));\
        if (!uuid.isEmpty() || name.isEmpty()) setOutputUuid(uuid);\
        if (uuid.isEmpty()) setOutputName(name);
      }
      s/^    if (!(m_supported\(PointerAccelerationProfile\|ClickMethod\|ScrollMethod\)s & \(profile\|method\)))/    if (!(m_supported\1s \& \2) || !std::has_single_bit(uint(\2)))/
      /^void Device::setScrollMethod/,/^}/s/^    if (\(!(.*\)) {/    if (set \&\& !method ? !m_supportedScrollMethods || !m_scrollMethod || !m_defaultScrollMethod : \1) {/
      s/^    if (rotation() != degrees_cw/    if (supportsRotation() \&\& rotation() != degrees_cw/
      /^void Device::setInputArea/,/^}/{s/m_inputArea = inputArea;/const QRectF before = std::exchange(m_inputArea, inputArea);/
        s/^        \(libinput_.*\);/        if (\1 != LIBINPUT_CONFIG_STATUS_SUCCESS) {\n            m_inputArea = before;\n            return;\n        }/}' "$out/original/backends/libinput/device.cpp"
    [[ $(grep -c 'workspace() && workspace\|setConfigOutputName, \|const bool chosen\|has_single_bit\|set && !method\|if (supportsRotation() && \|m_inputArea = before' "$out/original/backends/libinput/device.cpp") == 9 ]] || die "the original is not what it was"
    sed -i '/^    switch (output->transform().kind()) {/,/^    }/c\    pos = output->transform().inverted().map(devicePos, output->modeSize());
      s/^        if (backendOutput) {/        if (backendOutput \&\& workspace()->findOutput(backendOutput)) {/
      /case LIBINPUT_EVENT_TOUCH_\(DOWN\|MOTION\)/,/break;/s/if (!output)/if (!output || !workspace()->findOutput(output))/
      s/^    if (!deviceOutput && device->isTouch()) {/&\
        QList<BackendOutput *> used;\
        std::ranges::copy_if(outputs, std::back_inserter(used), [](BackendOutput *output) { return workspace() \&\& workspace()->findOutput(output); });\
        const auto outputs = used.isEmpty() ? kwinApp()->outputBackend()->outputs() : used;/
      s/^            if (testScreenMatches(output)) {/            if (!deviceOutput \&\& testScreenMatches(output)) {/
      /^    device->setOrientation(Qt::PrimaryOrientation);/d' "$out/original/backends/libinput/connection.cpp"
    [[ $(grep -c 'inverted().map\|findOutput(backendOutput)) {\|!workspace()->findOutput(output))\|QList<BackendOutput .> used;\|!deviceOutput && testScreenMatches' "$out/original/backends/libinput/connection.cpp") == 6 ]] || die "the original is not what it was"
    ! grep -q 'PrimaryOrientation' "$out/original/backends/libinput/connection.cpp" || die "the original is not what it was"
    # How a display is turned, from the original.
    git -C "$ROOT" show "$original:facet/src/core/output.cpp" |
      sed -n '/^QPointF OutputTransform::map(/,/^}/p; /^OutputTransform OutputTransform::inverted(/,/^}/p' | sed 's/^\(QPointF\|OutputTransform\) /inline &/' > "$out/turn.inc"
    old="core/inputdevice.cpp mousebuttons.cpp" new="core/inputdevice.cpp mousebuttons.cpp backends/libinput/libinput_logging.cpp"
    git -C "$ROOT" archive "$original:facet/src" mousebuttons.cpp mousebuttons.h | tar -x -C "$out/original"
    for file in device connection events; do old+=" backends/libinput/$file.cpp" new+=" backends/libinput/$file.cpp"; done
    mkdir -p "$out"/{core,utils}
    for file in workspace window main pointer_input core/output core/outputbackend core/backendoutput utils/realtime utils/udev utils/filedescriptor; do
      echo '#include "devices-world.h"' > "$out/$file.h"
    done
    echo '#include "devices-session.h"' > "$out/core/session.h"
    printf '#include "core/inputdevice.h"\n#include <chrono>\n' | tee "$out/input.h" > "$out/input_event.h"
    here="side.cpp moc_devices-session.cpp" old+=" side.cpp moc_devices-session.cpp"
    for side in Before After; do
      to="$out" from=backends/libinput; [[ $side == After ]] || to="$out/original" from=original/backends/libinput
      { for file in connection context device events; do echo "#define SIDE_${file^^} \"$from/$file.h\""; done
        printf '#define MAKE_SIDE make%s\n#include "devices-side.h"\n' $side; } > "$to/side.cpp"
    done
    inside='
      for side in original/ ""; do
        from=/src/facet/src; [[ -z $side ]] || from=original
        moc() { /usr/lib/qt6/moc $([[ -z $side ]] || echo -DKWin=Original) "$@"; }
        moc /src/tests/facet/devices-session.h -o "${side}moc_devices-session.cpp"
        moc $from/core/inputdevice.h -o "${side}${side:+core/}moc_inputdevice.cpp"
        mkdir -p "${side}backends/libinput"
        for file in device connection; do moc $from/backends/libinput/$file.h -o "${side}${side:+backends/libinput/}moc_$file.cpp"; done
        moc $from/backends/libinput/connection.cpp -o "${side}${side:+backends/libinput/}connection.moc"
      done
      flags+=" $(pkg-config --cflags Qt6DBus libinput) $(printf -- "-I/usr/include/KF6/%s " KConfig KConfigCore)" libs="-lKF6ConfigCore $(pkg-config --libs Qt6DBus)"' ;;
  bridge)
    # Whole files again, with an X server, windows and a seat that are made up. Time and pipes wait for bridge.cpp.
    git -C "$ROOT" archive "$original:facet/src" xwayland | tar -x -C "$out/original"
    # Mistakes that end in a crash or send memory that nobody wrote to, see bridge.cpp.
    sed -i 's/m_chunks.first().first.size(),/m_chunks.first().second,/' "$out/original/xwayland/transfer.cpp"
    sed -i 's/if (m_visit->isEntered() \&\& m_visit/if (m_visit \&\& m_visit->isEntered() \&\& m_visit/' "$out/original/xwayland/drag_x.cpp"
    # A full pipe is no error, and a Wayland program may read slowly.
    sed -i '/^void TransferXtoWl::dataSourceWrite/,/^}/s/^    if (len == -1) {$/    if (len == -1 \&\& errno == EAGAIN) {\n        len = 0;\n    }\n&/
      /^void Transfer::timeout/,/^}/s/^    if (m_timeout) {$/    if (m_notifier \&\& m_notifier->type == QSocketNotifier::Write) {\n        return;\n    }\n&/' "$out/original/xwayland/transfer.cpp"
    # Too many types, drags that stay for ever, and an order that is never the same.
    sed -i 's/const uint32_t length = 0x1fffffff;/const uint32_t length = 4096;/
      /^XToWlDrag::XToWlDrag(/,/^}/s/Q_EMIT finish(this);/m_isOver = true, &/; /^void XToWlDrag::tryFinish/,/^}/s/Q_EMIT finish(this);/m_isOver = true, &/' "$out/original/xwayland/drag_x.cpp"
    sed -i 's/^    void finish(Drag \*self);$/&\npublic:\n    bool m_isOver = false;/' "$out/original/xwayland/drag.h"
    sed -i 's/^    m_oldDrags << m_currentDrag;$/&\n    if (m_currentDrag->m_isOver) {\n        clearOldDrag(m_currentDrag);\n    }/' "$out/original/xwayland/dnd.cpp"
    sed -i 's/: std::as_const(m_pressedKeys))/: sorted(m_pressedKeys))/' "$out/original/xwayland/xwayland.cpp"
    # A new owner that waits for the event loop.
    sed -i '/^void Selection::ownSelection(/,/^}/s/^ *\(XCB_TIME_CURRENT_TIME\|m_timestamp\));$/&\nxcb_flush(xcbConn);/' "$out/original/xwayland/selection.cpp"
    [[ $(cat "$out"/original/xwayland/{transfer,drag_x,dnd,xwayland,selection}.cpp "$out/original/xwayland/drag.h" | grep -c 'first().second,\|(m_visit && m_visit->isE\|length = 4096;\|m_isOver\|: sorted(\|^xcb_flush(xcbConn);\|errno == EAGAIN\|>type == QSocketNotifier::Write') == 13 ]] || die "the original is not what it was"
    echo '#define KWIN_BUILD_X11 1' > "$out/config-kwin.h"
    mkdir -p "$out"/{wayland,utils,ours,original/utils}
    for file in atoms main window workspace x11window wayland_server wayland/display wayland/seat wayland/surface utils/xcbutils xwayland_logging; do
      echo '#include "bridge-world.h"' > "$out/$file.h"
    done
    printf '#include <QtCore>\nQ_DECLARE_LOGGING_CATEGORY(KWIN_CORE)\n' > "$out/original/utils/common.h"
    files="datasource dnd drag_x selection transfer xwldrophandler databridge clipboard"
    old="wayland/abstract_data_source.cpp wayland/abstract_drop_handler.cpp utils/filedescriptor.cpp" new="$old"
    git -C "$ROOT" archive "$original:facet/src" wayland/{abstract_{data_source,drop_handler}.{h,cpp},clientconnection.h} utils/{filedescriptor.{h,cpp},xcbutils.cpp} | tar -x -C "$out/original"
    for file in $files drag drag_wl primary; do old+=" xwayland/$file.cpp"; done
    for file in $files; do new+=" xwayland/$file.cpp"; done
    # The files for a display are in the directory of the comparison here, and there are two functions of the same name.
    command cp -f "$ours"/xwayland/lib/*.{h,cpp} "$out/ours/"
    sed -i 's|/tmp/|x/|' "$out"/{ours,original/xwayland/lib}/xwaylandsocket.cpp
    sed -i 's/generateXauthorityFile/originalXauthorityFile/' "$out"/original/xwayland/lib/xauthority.{h,cpp}
    old+=" xwayland/lib/xauthority.cpp xwayland/lib/xwaylandsocket.cpp side.cpp moc_bridge-world.cpp"
    here="ours/xauthority.cpp ours/xwaylandsocket.cpp side.cpp moc_bridge-world.cpp moc_bridge-fake.cpp"
    for side in Before After; do
      if [[ $side == After ]]; then to="$out" from=xwayland lib=ours source="$ours"; else to="$out/original" from=original/xwayland lib=original/xwayland/lib source="$out/original"; fi
      sed -n '/^class XwaylandInputFilter/,/^};/p' "$source/xwayland/xwayland.cpp" > "$to/filter.inc"
      sed -n '/^void XwaylandLauncher::handleXwaylandFinished/,/^}/p' "$source/xwayland/xwaylandlauncher.cpp" > "$to/crash.inc"
      sed -n '/^static Facet::TypeNames typeNames/,/^}/p; /^QStringList atomToMimeTypes/,/^}/p; /^xcb_atom_t mimeTypeToAtom/,/^}/p' "$source/utils/xcbutils.cpp" > "$to/names.inc"
      { [[ $side == After ]] || printf '#define SIDE_PRIMARY "%s/primary.h"\n' $from
        printf '#define SIDE_%s "%s"\n' CLIPBOARD $from/clipboard.h DATABRIDGE $from/databridge.h DATASOURCE $from/datasource.h DND $from/dnd.h DRAG $from/drag_x.h DROPHANDLER $from/xwldrophandler.h \
          AUTHORITY $lib/xauthority.h SOCKET $lib/xwaylandsocket.h FILTER "${to#"$out"}/filter.inc" CRASH "${to#"$out"}/crash.inc" NAMES "${to#"$out"}/names.inc" | sed 's|"/|"|'
        printf '#define AUTHORITY %sXauthorityFile\n#define MAKE_SIDE make%s\n#include "bridge-side.h"\n' $([[ $side == After ]] && echo generate || echo original) $side; } > "$to/side.cpp"
    done
    inside='
      moc() { /usr/lib/qt6/moc "$@"; }
      moc /src/tests/facet/bridge-fake.h -o moc_bridge-fake.cpp
      moc /src/tests/facet/bridge-world.h -o moc_bridge-world.cpp
      moc -DKWin=Original /src/tests/facet/bridge-world.h -o original/moc_bridge-world.cpp
      for file in abstract_data_source abstract_drop_handler; do
        moc /src/facet/src/wayland/$file.h -o moc_$file.cpp
        moc -DKWin=Original original/wayland/$file.h -o original/wayland/moc_$file.cpp
      done
      for file in original/xwayland/*.h; do grep -q Q_OBJECT "$file" && moc -DKWin=Original "$file" -o "original/xwayland/moc_$(basename "$file" .h).cpp"; done
      for file in /src/facet/src/xwayland/*.h; do grep -q Q_OBJECT "$file" && moc "$file" -o "moc_$(basename "$file" .h).cpp"; done
      flags+=" -include /src/tests/facet/bridge-fake.h"
      # These are too many to compile them all at once.
      eval "one_$(declare -f start)"
      start() { while (($(jobs -rp | wc -l) >= 4)); do sleep 0.1; done; one_start "$@"; }' ;;
  filters)
    new="core/rect.cpp"
    git -C "$ROOT" archive "$original:facet/src" input.cpp popup_input_filter.cpp {keyboard,pointer,tablet,touch}_input.cpp window.cpp | tar -x -C "$out/original"
    # See filters.cpp for the two differences on cancellation.
    sed -i '/return oldGestureTaken;/i\        if (oldGestureTaken) input()->shortcuts()->processSwipeCancel(DeviceType::Touchscreen);
      /^class DecorationEventFilter /,/^};/ {
        /^public:$/a\    bool touchCancel() override {\
        auto touch = input()->touch();\
        if (touch->decorationPressId() != -1 && touch->decoration()) touch->decoration()->window()->processDecorationButtonRelease(Qt::LeftButton);\
        touch->setDecorationPressId(-1);\
        return false;\
    }
      }' "$out/original/input.cpp"
    sed -i '/^void TouchInputRedirection::cleanupDecoration/,/^}/ {
      /nothing to do/c\    setDecorationPressId(-1);\
    if (old) did("disconnect");\
    if (now) did("connect", now);
    }' "$out/original/touch_input.cpp"
    sed -n '/^    enum MouseCommand/,/^    };/p; /^    enum WindowOperation/,/^    };/p' "$ours/options.h" > "$out/filters-options.inc"
    sed -n '/^enum Order {/,/^};/p' "$ours/input.h" > "$out/filters-order.inc"
    { sed -n '/^enum class [A-Za-z]* {/,/^};/p' "$ours"/{core/inputdevice,globalshortcuts}.h; sed -n '/^struct [A-Za-z]*Event$/,/^};/p' "$ours/input_event.h"; } > "$out/filters-events.inc"
    plain='/^ *Q_OBJECT$/d; s/^\(Q_SIGNALS\|private\|protected\):/public:/; s/void decorationChanged();/void decorationChanged() {}/; s/virtual void init();/virtual void init() {}/; s/void init() override;/void init() override {}/'
    sed -n '/^class KWIN_EXPORT InputEventFilter/,/^};/p; /^class KWIN_EXPORT InputDeviceHandler/,/^};/p; /^class .*MouseWheelAccumulator/,/^};/p' "$ours/input.h" | sed "$plain" > "$out/filters-handler.inc"
    sed -n '/^class KWIN_EXPORT TouchInputRedirection/,/^};/p' "$ours/touch_input.h" | sed "$plain" > "$out/filters-touch.inc"
    functions='/^\(InputEventFilter\|bool InputEventFilter\|int InputEventFilter\)::/,/^}/p; /^class \(LockScreen\|Effects\|MoveResize\|WindowSelector\|GlobalShortcut\|InternalWindowEvent\|DecorationEvent\|TabBoxInput\|WindowActionInput\|DragAndDropInput\)Filter/,/^};/p
      /^[a-z]* MouseWheelAccumulator::/,/^}/p; /^\(static \)\?std::optional<Options::MouseCommand> [a-z]/,/^}/p; /^static \(bool commandsForAll\|Qt::MouseButton buttonOfPen\)(/,/^}/p
      /^static AbstractDropHandler/,/^}/p
      /^Window \*InputRedirection::findToplevel(/,/^}/p; /^InputDeviceHandler::InputDeviceHandler(/,/^}/p; /^InputDeviceHandler::~/p
      /InputDeviceHandler::\(set[A-Z][a-z]*\|update[A-Za-z]*\|hover\|focus\|decoration\)(/,/^}/p
      /^PopupInputFilter::/,/^}/p; /^[a-z]* PopupInputFilter::/,/^}/p; /KeyboardInputRedirection::\(pickFocus\|update\)(/,/^}/p; /::focusUpdatesBlocked(/,/^}/p
      /^TouchInputRedirection::TouchInputRedirection(/,/^}/p; /^TouchInputRedirection::~/p; /TouchInputRedirection::\(positionValid\|focusUpdate\|cleanupDecoration\|process[A-Z][a-z]*\|cancel\|frame\)(/,/^}/p
      /Window::\(getMouse[A-Za-z]*\|getWheelCommand\|mousePressCommandConsumesEvent\|processDecorationButtonPress\|titlebarPositionUnderMouse\)(/,/^}/p'
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      { sed -n '/^class PopupInputFilter/,/^};/p' "$ours/popup_input_filter.h"
        [[ $side == old ]] || sed -n '/^inline Facet::Sight sight(/,/^}/p; /^template<typename Test>/,/^}/p' "$ours/inputtarget.h"
        sed -n "$functions" "$from"/{input,popup_input_filter,keyboard_input,pointer_input,tablet_input,touch_input,window}.cpp; } | sed "$plain; s/KSldApp/Locker/g" > "$out/filters-$side.inc"
    done ;;
  aim)
    new="core/rect.cpp core/region.cpp"
    git -C "$ROOT" archive "$original:facet/src" pointer_input.cpp tablet_input.cpp pointer_input.h workspace.cpp | tar -x -C "$out/original"
    sed -n '/^    enum class EdgeBarrierType/,/^    };/p' "$out/original/pointer_input.h" > "$out/aim-types.inc"
    functions='/^static bool screenContainsPos(/,/^}/p; /^PointerInputRedirection::EdgeBarrierType/,/^}/p; /TabletInputRedirection::\(setPosition\|trackNextOutput\)(/,/^}/p
      /^[A-Za-z]* PointerInputRedirection::\(edgeBarrier\|apply[A-Za-z]*\|updatePosition\|updatePointerConstraints\|updateAfterScreenChange\|breakPointerConstraints\|disconnectConfined[A-Za-z]*\|warp\|supportsWarping\)(/,/^}/p'
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      { sed -n '/^static .* geometries(/,/^}/p; /^LogicalOutput \*Workspace::outputAt(/,/^}/p' "$from/workspace.cpp"
        sed -n '/^static QPointF confineToBoundingBox/,/^}/p' "$from/tablet_input.cpp"
        sed -n "$functions" "$from"/{pointer,tablet}_input.cpp; } > "$out/aim-$side.inc"
    done
    sed -i '/^    m_lastMoveTime = time;$/d' "$out/aim-old.inc" ;;
  permission)
    for file in activation x11window; do git -C "$ROOT" show "$original:facet/src/$file.cpp" > "$out/original/$file.cpp"; done
    functions='/^bool Workspace::allowFullClientRaising(/,/^}/p; /^static bool coversScreenOf(/,/^}/p; /^static bool answersLastInteraction(/,/^}/p
      /^bool Workspace::mayActivate(/,/^}/p; /^bool Workspace::mayActivateOnMap(/,/^}/p; /^bool X11Window::allowWindowActivation(/,/^}/p'
    sed -n "$functions" "$out"/original/{activation,x11window}.cpp > "$out/permission-old.inc"
    sed -n "$functions" "$ours"/{activation,x11window}.cpp > "$out/permission-new.inc" ;;
  stacking)
    for file in workspace layers; do git -C "$ROOT" show "$original:facet/src/$file.cpp" > "$out/original/$file.cpp"; done
    functions='/^void Workspace::constrain(/,/^}/p; /^void Workspace::unconstrain(/,/^}/p; /^void Workspace::removeFromStack(/,/^}/p
      /^bool Workspace::areConstrained(/,/^}/p; /^QList<Window \*> Workspace::constrainedStackingOrder()/,/^}/p'
    sed -n "$functions" "$out"/original/{workspace,layers}.cpp > "$out/stacking-old.inc"
    sed -n "$functions" "$ours"/{workspace,layers}.cpp > "$out/stacking-new.inc" ;;
  restack)
    for file in workspace layers activation; do git -C "$ROOT" show "$original:facet/src/$file.cpp" > "$out/original/$file.cpp"; done
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      # In layers.cpp only what Qt and X11 themselves are needed for stays out.
      { sed -n '/^void Workspace::constrain(/,/^}/p' "$from/workspace.cpp"
        sed -n '/^void Workspace::updateStackingOrder(/,/^} .. namespace/{/^} .. /d; /::raiseWindowRequest(/,/^}/d; /::lowerWindowRequest(/,/^}/d; /::unconstrainedStackingOrder()/,/^}/d; /::updateXStackingOrder()/,/^}/d; s/Q_EMIT//; p}' "$from/layers.cpp"
        sed -n '/::\(windowUnderMouse\|activateNextWindow\)(/,/^}/p' "$from/activation.cpp"
        sed -n '/ Workspace::activateWindowOnDesktop(/,/^}/p; /::findWindowToActivateOnDesktop(/,/^}/p' "$from/workspace.cpp"; } > "$out/restack-$side.inc"
    done ;;
  toplevels)
    new="core/rect.cpp utils/gravity.cpp"
    git -C "$ROOT" archive "$original:facet/src" xdgshellwindow.cpp utils/gravity.cpp utils/gravity.h | tar -x -C "$out/original"
    { echo 'struct ToplevelTypes {'; sed -n '/^class .*XdgToplevelInterface /,/^};/{/^    enum State {/,/Q_DECLARE_FLAGS(Capabilities/p}' "$ours/wayland/xdgshell.h"; echo '};'
      echo 'struct PlasmaTypes {'; sed -n '/^    enum class Role {/,/^    };/p' "$ours/wayland/plasmashell.h"; echo '};'
      echo 'struct DecorationTypes {'; sed -n '/^    enum class Mode {/,/^    };/p' "$ours/wayland/xdgdecoration_v1.h"; echo '};'
      echo 'struct OldDecorationTypes {'; sed -n '/^    enum class Mode {/,/^    };/p' "$ours/wayland/server_decoration.h"; echo '};'
      echo 'namespace KWin {'; sed -n '/^enum class DecorationMode {/,/^};/p' "$ours/window.h"; echo '}'
      echo 'namespace Original {'; sed -n '/^class .*Gravity/,/^};/p' "$out/original/utils/gravity.h" | sed 's/KWIN_EXPORT //'; sed -n '/^Gravity::Gravity()/,/^} .. namespace/{/^} .. /!p}' "$out/original/utils/gravity.cpp"; echo '}'; } > "$out/toplevels-types.inc"
    functions='/XdgToplevelWindow::\(is\(Movable\|MovableAcrossScreens\|Resizable\|FullScreenable\|Maximizable\|Minimizable\|Placeable\|Transient\)\|acceptsFocus\|sendRoleConfigure\|handleRoleCommit\|doSet\(Active\|FullScreen\|Maximized\|QuickTileMode\|Suspended\)\)(/,/^}/p
      /^static MaximizeMode maximizeModeOf(/,/^}/p; /XdgToplevelWindow::\(handle\(StatesAcknowledged\|TransientForChanged\)\|initial[A-Za-z]*\|updateCapabilities\|preferred[A-Z][a-z]*\(Gravity\|Mode\)\|clearDecoration\|configure[A-Za-z]*Decoration\)(/,/^}/p'
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      { sed -n "$functions" "$from/xdgshellwindow.cpp"
        echo 'void XdgToplevelWindow::updateRole(PlasmaShellSurfaceInterface *shellSurface) {'
        sed -n '/^    auto updateRole = /,/^    };/{/^    auto /d; /^    };/d; p}' "$from/xdgshellwindow.cpp"; echo '}'; } > "$out/toplevels-$side.inc"
    done ;;
  plans)
    git -C "$ROOT" show "$original:facet/src/placement.cpp" > "$out/original/placement.cpp"
    sed -n '/^enum PlacementPolicy [:{]/,/^};/p' "$ours/options.h" > "$out/plans-policy.inc"
    functions='/^static inline bool isIrrelevant(/,/^}/p; /^using Others/p; /^static Others others(/,/^}/p; /^std::optional<PlacementCommand> Placement::/,/^}/p; /^RectF Placement::cascadeIfCovering/,/^}/p'
    sed -n "$functions" "$out/original/placement.cpp" > "$out/plans-old.inc"
    sed -n "$functions" "$ours/placement.cpp" > "$out/plans-new.inc" ;;
  pointernames)
    git -C "$ROOT" show "$original:facet/src/cursor.cpp" > "$out/original/cursor.cpp"
    { sed -n '/^namespace ExtendedCursor/,/^}$/p; /^class KWIN_EXPORT CursorShape/,/^};/p' "$ours/cursor.h"; } > "$out/pointernames-types.inc"
    functions='/^QList<QByteArray> CursorShape::alternatives(/,/^}/p; /^QByteArray CursorShape::name()/,/^}/p'
    sed -n "$functions" "$out/original/cursor.cpp" > "$out/pointernames-old.inc"
    sed -n "$functions" "$ours/cursor.cpp" > "$out/pointernames-new.inc" ;;
  start)
    new="utils/version.cpp"
    git -C "$ROOT" archive "$original:facet/src" main_wayland.cpp wayland_server.cpp workspace.cpp | tar -x -C "$out/original"
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      { sed -n '/^class KWinDisplay/,/^};/p' "$from/wayland_server.cpp"; sed -n '/^void Workspace::assignBrightnessDevices(/,/^}/p' "$from/workspace.cpp"; } > "$out/start-$side.inc"
      sed -n '/const auto linuxVersion = /,/if (m_linuxDrmSyncObj) {/{/linuxVersion = /d;/m_linuxDrmSyncObj/d;p}' "$from/wayland_server.cpp" > "$out/start-timelines-$side.inc"
      { sed -n '/^    enum class BackendType {/,/^    BackendType backendType;/p' "$from/main_wayland.cpp"; sed -n '/Decide what backend to use/,/isSet(locale1Option)/{/locale1Option/d;p}' "$from/main_wayland.cpp"; } > "$out/start-backend-$side.inc"
    done ;;
  sessions)
    git -C "$ROOT" show "$original:facet/src/sm.cpp" > "$out/original/sm.cpp"
    functions='/^static bool sessionInfoWindowTypeMatch(/,/^}/p; /SessionManager::takeSessionInfo(/,/^}/p'
    sed -n "$functions" "$out/original/sm.cpp" > "$out/sessions-old.inc"
    sed -n "$functions" "$ours/sm.cpp" > "$out/sessions-new.inc" ;;
  policy)
    files="focuschain.cpp focuschain.h virtualdesktops.cpp virtualdesktops.h"
    # shellcheck disable=SC2086
    git -C "$ROOT" archive "$original:facet/src" $files | tar -x -C "$out/original"
    sed -n '/^class KWIN_EXPORT VirtualDesktopGrid/,/^};/p' "$out/original/virtualdesktops.h" > "$out/grid-class.inc"
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      # The class without Qt's signals, and everything it does.
      { sed -n '/^class FocusChain/,/^inline void FocusChain::setActiveWindow/p' "$from/focuschain.h" | sed 's/ : public QObject//; /Q_OBJECT/d; s/public Q_SLOTS:/public:/; s/ override;/;/'
        sed -n '/^inline void FocusChain::setActiveWindow/,/^}/{/^inline/!p}' "$from/focuschain.h"
        sed -n '/^namespace KWin/,/^} .. namespace/{/^namespace/d;/^{$/{x;s/^/x/;/^x$/{x;d};x};/^} .. /d;p}' "$from/focuschain.cpp"; } > "$out/focuschain-$side.inc"
      sed -n '/^VirtualDesktopGrid::VirtualDesktopGrid()/,/^KWIN_SINGLETON/{/^KWIN_/!p}
        /^VirtualDesktop \*VirtualDesktopManager::inDirection(/,/^}/p
        /^VirtualDesktop \*VirtualDesktopManager::\(above\|neighbor\)(/,/^VirtualDesktop \*VirtualDesktopManager::desktopForX11Id/{/desktopForX11Id/!p}
        /^void VirtualDesktopManager::updateLayout()/,/^}/p
        /^void VirtualDesktopManager::gestureReleasedY/,/^void VirtualDesktopManager::initSwitch/{/initSwitch/!p}
        /^inline int VirtualDesktopGrid::/,/^}/p' "$from"/virtualdesktops.{h,cpp} > "$out/desktops-$side.inc"
    done ;;
  desktops)
    git -C "$ROOT" show "$original:facet/src/virtualdesktops.cpp" > "$out/original/virtualdesktops.cpp"
    functions='/^static bool s_loadingDesktopSettings/p; /^void VirtualDesktop::set/,/^}/p; /^VirtualDesktopGrid::VirtualDesktopGrid()/,/^}/p
      /^[A-Za-z]* \**VirtualDesktopGrid::/,/^}/p
      /^[A-Za-z]* \**VirtualDesktopManager::\(defaultName\|desktopFor[A-Za-z0-9]*\|insertDesktop\|renumber\|replaceCurrent\|[a-z]*VirtualDesktop\|currentDesktop\)(/,/^}/p
      /^[A-Za-z]* \**VirtualDesktopManager::\(set\(Current\|Count\|Rows\|PerOutputVirtualDesktops\)\|updateLayout\|load\|save\|init[A-Za-z]*Output\)(/,/^}/p'
    sed -n "$functions" "$out/original/virtualdesktops.cpp" > "$out/desktops-old.inc"
    sed -n "$functions" "$ours/virtualdesktops.cpp" > "$out/desktops-new.inc" ;;
  options)
    for file in options.cpp options.h; do git -C "$ROOT" show "$original:facet/src/$file" > "$out/original/$file"; done
    # The class is the same on both sides. Signals write down that they were sent.
    sed -n '/^enum XwaylandEavesdropsMode/,/^class Settings;/{/^class/!p}; /^class KWIN_EXPORT Options : public QObject/,/^};/p' "$out/original/options.h" |
      sed '/^Q_SIGNALS:/,/^private:/s/^    void \([a-zA-Z0-9]*\)(\(.*\));$/    void \1(\2) { say(this, "\1"); }/
        s/KWIN_EXPORT //; s/^\(private\|Q_SIGNALS\):/public:/; /Q_OBJECT\|QML_[A-Z]*\|Q_ENUM/d
        s/^    void setPictureInPictureHomeCorner(.*/&\n    using HomeCorner = Qt::Corner;\n    static constexpr HomeCorner BottomRightCorner = Qt::BottomRightCorner;/' > "$out/options-class.inc"
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      { sed -n '/^Options::Options(/,/^{/p' "$from/options.cpp"; echo '}'; sed -n '/^Options::~Options()/,/^}/p' "$from/options.cpp"
        sed -n '/^Options \*Options::create/,/^#endif/p' "$from/options.cpp" | sed '/^Options \*Options::create/,/^}/d; /^#endif/d'; } > "$out/options-$side.inc"
    done ;;
  rules)
    new="core/rect.cpp core/region.cpp"
    for file in rules.cpp rules.h; do git -C "$ROOT" show "$original:facet/src/$file" > "$out/original/$file"; done
    sed -n '/^enum PlacementPolicy/,/^};/p; /^enum class FocusStealingPreventionLevel/,/^};/p' "$ours/options.h" > "$out/rules-types.inc"
    # KWin forgets to write these two; ours has had them for longer.
    sed -i 's/^    WRITE_FORCE_RULE(adaptivesync, Adaptivesync, );/&\n    WRITE_FORCE_RULE(tearing, Tearing, );\n    WRITE_SET_RULE(excludefromcapture, Excludefromcapture, );/' "$out/original/rules.cpp"
    # Everything but the list of all rules, which is about files and timers.
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      { sed -n '/^#ifndef KCMRULES .. only for kwin core/,/^QDebug &operator<</p' "$from/rules.h" | sed '/^class KWIN_EXPORT RuleBook/,/^};/d; /^inline bool RuleBook::/,/^}/d'
        sed -n '/^\(Rules::Rules()\|static_assert(int(Rules::\)/,/^RuleBook::RuleBook()/{/^RuleBook/!p}' "$from/rules.cpp"; echo '#endif'; } > "$out/rules-$side.inc"
    done ;;
  fronts)
    git -C "$ROOT" show "$original:facet/src/window.cpp" > "$out/original/window.cpp"
    functions='/^Layer Window::belongsToLayer(/,/^}/p; /^Gravity Window::mouseGravity(/,/^}/p; /^void Window::\(keyPressEvent\|updateInteractiveMoveResizeCursor\)(/,/^}/p'
    sed -n "$functions" "$out/original/window.cpp" > "$out/fronts-old.inc"
    sed -n "$functions" "$ours/window.cpp" > "$out/fronts-new.inc" ;;
  displays)
    new=core/rect.cpp
    for file in outputconfigurationstore.{cpp,h}; do git -C "$ROOT" show "$original:facet/src/$file" > "$out/original/$file"; done
    # Everything in the namespace, without the lines that open and close it
    inside() { sed '1,/^{$/d' "$1" | tac | sed '0,/^}$/d' | tac; }
    for side in old new; do
      from="$ours"; [[ $side == old ]] && from="$out/original"
      { inside "$from/outputconfigurationstore.h"; inside "$from/outputconfigurationstore.cpp"; } |
        sed '/^enum class AccelerometerOrientation;$/d; /^class OutputConfiguration;$/d' > "$out/displays-$side.inc"
    done
    # See displays.cpp for what is wrong with these.
    sed -i 's/= AutoBrightnessCurve::fromArray(/= curveFromFile(/; s/output.autoBrightnessCurve->toArray()/curveToFile(*output.autoBrightnessCurve)/' "$out/displays-old.inc"
    sed -i 's/ = \(read\(LegacyCustom\)\?Mode(obj\(ect\)\?)\))/ = possible(\1))/' "$out/displays-old.inc"
    sed -i 's/^        const int hdisplay = cvt\["hdisplay"\].toInt();$/        if (!fits(cvt)) {\n            return std::nullopt;\n        }\n&/' "$out/displays-old.inc"
    [[ $(grep -c 'curveFromFile\|curveToFile\| = possible(\|!fits(cvt)' "$out/displays-old.inc") == 6 ]] || die "the original is not what it was"
    sed -i 's/return closestSetup->globalOutputIndices.contains(output);/return closestSetup->globalOutputIndices.contains(output) \&\& std::ranges::contains(closestSetup->setup->outputs, closestSetup->globalOutputIndices.at(output), \&SetupState::outputIndex);/' "$out/displays-old.inc"
    curve() { sed -n '/^class KWIN_EXPORT AutoBrightnessCurve/,/^};/p' "$1.h"; sed -n '/^AutoBrightnessCurve::AutoBrightnessCurve()/,/^BackendOutput::BackendOutput(/{/^BackendOutput::/!p}' "$1.cpp"; }
    curve "$out/original/core/backendoutput" > "$out/displays-old-curve.inc"
    { sed -n '/^enum class AccelerometerOrientation/,/^};/p' "$ours/utils/orientationsensor.h"
    curve "$ours/core/backendoutput"
    sed '1,/^{$/d; /^LogicalOutput::LogicalOutput(/,$d; /^QDebug operator/,/^}$/d' "$ours/core/output.cpp"; } > "$out/displays-curve.inc"
    sed -n '/^uint32_t CvtModeline::refreshRate()/,/^}/p' "$out/original/core/output.cpp" > "$out/displays-old-refresh.inc"
    sed -n '/^class KWIN_EXPORT BackendOutput/,/^    explicit BackendOutput/{/^    enum class/,/^    };/p; /Q_DECLARE_FLAGS/p}' "$ours/core/backendoutput.h" > "$out/displays-enums.inc"
    sed -n '/^class KWIN_EXPORT OutputChangeSet/,/^};/p; /^class KWIN_EXPORT OutputConfiguration$/,/^};/p' "$ours/core/outputconfiguration.h" > "$out/displays-changes.inc"
    sed -nE '/^class KWIN_EXPORT OutputChangeSet/,/^};/s/^    std::optional<.*> ([a-zA-Z]+);$/FIELD(\1)/p' "$ours/core/outputconfiguration.h" > "$out/displays-fields.inc" ;;
  keyboard)
    for file in xkb.{cpp,h}; do git -C "$ROOT" show "$original:facet/src/$file" > "$out/original/$file"; done
    for side in old new; do
      from="$ours"; [[ $side == old ]] && from="$out/original"
      # The class with everything public and two counters, then all functions that only need xkb and Qt
      { sed -n '/^struct KeyMapDeleter/,/^};/p; /^using XkbKeymapPtr/p; /^struct StateDeleter/,/^};/p; /^using XkbStatePtr/p; /^struct Compose/,/^};/p; /^using XkbCompose/p' "$from/xkb.h"
      sed -n '/^class KWIN_EXPORT Xkb/,/^};/p' "$from/xkb.h" | sed 's/^class KWIN_EXPORT Xkb.*/class Xkb/; /Q_OBJECT/d; /Q_ENUM/d; s/^private:\|^Q_SIGNALS:\|^public Q_SLOTS:/public:/; s/ override;/;/; s/KWin::Xkb::Modifier/Modifier/
        s/^};/    int lights = 0, changes = 0;\n    void use(xkb_context *context, xkb_keymap *keymap, xkb_compose_table *table);\n    Qt::KeyboardModifiers consumed() const { return m_consumedModifiers; }\n};/'
      sed -n '/^struct TransKey/,/^};/p; /^static const TransKey/,/^};/p; /^static constexpr std::array s_/p; /^static Qt::KeyboardModifiers toQt/,/^}/p; /^template<typename F>$/p
        /^[A-Za-z0-9_:]* Xkb::\(setNumLockConfig\|updateKeymap\|updateModifiers\|updateKey\|updateConsumedModifiers\|indexOf\|modifiersThat\|activeModifiers\|effectiveModifiers\|modifiersRelevantForGlobalShortcuts\|toKeysym\|toQtKey\|switchTo[A-Za-z]*\|setModifier[A-Za-z]*\|[a-z]*Modifiers\|modifiers\|numberOfLayouts\)(/,/^}/p
        /^QList<xkb_keysym_t> Xkb::keysymsFromQtKey(/,/^}/p; /^inline Qt::KeyboardModifiers Xkb::modifiers()/,/^}/p' "$from"/xkb.{cpp,h} | sed 's/KWin::Xkb::Modifier/Modifier/; /^void Xkb::forwardModifiers/,/^}/d'; } > "$out/keyboard-$side.inc"
    done ;;
  desk)
    new=core/rect.cpp
    for file in workspace window utils/common; do git -C "$ROOT" show "$original:facet/src/$file.cpp" > "$out/original/$(basename "$file").cpp"; done
    sed -n '/^StrutRect::StrutRect(/,/^}/p; /^StrutRect &StrutRect::operator=/,/^}/p' "$out/original/common.cpp" > "$out/desk-strut.inc"
    sed -n '/^StrutRects Window::strutRects()/,/^}/p' "$out/original/window.cpp" > "$out/desk-window.inc"
    # Of updateOutputs only the part that finds out which screens there are now.
    functions='/^static bool wantsToManage(/,/^}/p; /^static std::vector<Facet::Plugged> plugged(/,/^}/p; /^static QString generateDescription(/,/^}/p
      /^void Workspace::updateOutputs()/,/^    if (!m_activeOutput)/{s/^    if (!m_activeOutput).*/}/;p}
      /^static QVarLengthArray<Rect, 8> geometries(/,/^}/p; /^LogicalOutput \*Workspace::outputAt(/,/^}/p; /^static Facet::Panel panel(/,/^}/p
      /^RectF Workspace::\(adjustClientArea\|clientArea\)(/,/^}/p; /^void Workspace::rearrange(/,/^}/p'
    sed -n "$functions" "$out/original/workspace.cpp" > "$out/desk-old.inc"
    sed -n "$functions" "$ours/workspace.cpp" > "$out/desk-new.inc" ;;
  actions)
    new=core/rect.cpp
    git -C "$ROOT" show "$original:facet/src/useractions.cpp" > "$out/original/useractions.cpp"
    functions='/^\(void\|bool\) Workspace::switchWindow(/,/^}/p; /^void Window::setShortcut(/,/^}/p'
    sed -n "$functions" "$out/original/useractions.cpp" > "$out/actions-old.inc"
    sed -n "$functions" "$ours/useractions.cpp" > "$out/actions-new.inc" ;;
  switcher)
    git -C "$ROOT" archive "$original:facet/src" tabbox/{clientmodel,tabboxhandler,tabbox,tabboxconfig}.cpp tabbox/tabboxconfig.h | tar -x -C "$out/original"
    sed -n '/^class TabBoxConfigPrivate;/p; /^class TabBoxConfig$/,/^};/p' "$out/original/tabbox/tabboxconfig.h" > "$out/switcher-config-old.inc"
    sed -n '/^class TabBoxConfigPrivate$/,/^} \/\/ namespace TabBox/{/^} \/\/ namespace/!{s/KWin::TabBox:://;p}}' "$out/original/tabbox/tabboxconfig.cpp" >> "$out/switcher-config-old.inc"
    functions='/^int ClientModel::\(columnCount\|rowCount\)(/,/^}/p; /^QModelIndex ClientModel::index(/,/^}/p; /^void ClientModel::create/,/^}/p
      /^QModelIndex TabBoxHandler::nextPrev(/,/^}/p; /^bool TabBoxHandler::eventFilter(/,/^}/p; /^static Window \*desktopWindow(/,/^}/p; /^static bool areModKeysDepressed(/,/^}/p
      /TabBoxHandlerImpl::\([A-Za-z]*\(FocusChain\|Client\)\|check[A-Z][A-Za-z]*\|clientToAddToList\|stackingOrder\|windows\)(/,/^}/p
      /^static constexpr const auto s_/p; /^static constexpr KLazyLocalizedString s_actions/,/^};/p; /^template<typename Slot>/p; /^QAction \*TabBox::key(/,/^}/p
      /^void TabBox::\(initShortcuts\|globalShortcutChanged\|navigatingThroughWindows\|slotWalk[A-Za-z]*\|[CK]DEWalkThroughWindows\|keyPress\|loadConfig\|modifiersReleased\)(/,/^}/p
      /^TabBox::Shortcut::Shortcut(/,/^}/p; /^bool TabBox::Shortcut::isHeld(/,/^}/p; /^TabBox::Direction TabBox::matchShortcuts(/,/^}/p
      /^QList<QKeySequence> TabBox::activationShortcut(/,/^}/p; /^Window \*TabBox::[a-z]*ClientStatic(/,/^}/p'
    sed -n "$functions" "$out"/original/tabbox/{clientmodel,tabboxhandler,tabbox}.cpp > "$out/switcher-old.inc"
    sed -n "$functions" "$ours"/tabbox/{clientmodel,tabboxhandler,tabbox}.cpp > "$out/switcher-new.inc" ;;
  decorations)
    git -C "$ROOT" archive "$original:facet/src" decorations | tar -x -C "$out/original"
    inside='flags="$flags -I/usr/include/KDecoration3"'
    for side in old new; do
      from="$ours/decorations"; [[ $side == new ]] || from="$out/original/decorations"
      { sed -n '/^static QHash<KDecoration3::DecorationButtonType, QChar> s_buttonNames;$/p; /^static \(void initButtons\|QString buttonsToString\|KDecoration3::BorderSize stringToSize\|QList<KDecoration3::DecorationButtonType> readButtons\)(/,/^}/p
          /^\(QList<KDecoration3::DecorationButtonType>\|void\) SettingsImpl::read/,/^}/p' "$from/settings.cpp"
        sed -n '/^static const QString s_/p; /^static \(bool readNoPlugin\|void recreateDecorations\|QString settingsProperty\)(/,/^}/p
          /^[a-zA-Z]* DecorationBridge::\(read[A-Za-z]*\|init\|initPlugin\|reconfigure\|loadMetaData\|findTheme\)(/,/^}/p' "$from/decorationbridge.cpp"
        sed -n '/^QColor DecorationPalette::color(/,/^}/p; /^void DecorationPalette::update(/,/^}/p' "$from/decorationpalette.cpp"; } > "$out/decorations-$side.inc"
      sed -n '/^    \(struct LegacyColors\|KSharedConfig::Ptr m_colorSchemeConfig;\)$/,/^};/{/^};/!p}' "$from/decorationpalette.h" > "$out/palette-$side.inc"
    done ;;
  edgeuse)
    git -C "$ROOT" show "$original:facet/src/screenedge.cpp" > "$out/original/screenedge.cpp"
    functions='/^bool Edge::activatesFor/,/^}/p; /^static ElectricBorderAction electricBorderAction(/,/^}/p; /^static void changeAction(/,/^}/p
      /^static bool leadsToDesktops(/,/^}/p; /^void ScreenEdges::\(setActionFor[A-Za-z]*\|reserveDesktopSwitching\)(/,/^}/p'
    sed -n "$functions" "$out/original/screenedge.cpp" > "$out/edgeuse-old.inc"
    sed -n "$functions" "$ours/screenedge.cpp" > "$out/edgeuse-new.inc" ;;
  screens)
    new=core/rect.cpp
    for file in workspace placementtracker; do git -C "$ROOT" show "$original:facet/src/$file.cpp" > "$out/original/$file.cpp"; done
    functions='/^static QVarLengthArray<Rect, 8> geometries(/,/^}/p; /^LogicalOutput \*Workspace::findOutput(LogicalOutput \*reference, Direction/,/^}/p; /^PlacementTracker::WindowData PlacementTracker::dataForWindow(/,/^}/p; /^void PlacementTracker::restore(/,/^}/p'
    sed -n '/^    struct WindowData/,/^    };/p' "$ours/placementtracker.h" > "$out/screens-data.inc"
    sed -n "$functions" "$out"/original/{workspace,placementtracker}.cpp > "$out/screens-old.inc"
    sed -n "$functions" "$ours"/{workspace,placementtracker}.cpp > "$out/screens-new.inc" ;;
  quads)
    itemgeometry
    git -C "$ROOT" show "$original:facet/src/scene/itemgeometry.cpp" > "$out/original/itemgeometry.cpp"
    functions='/^WindowQuad WindowQuad::makeSubQuad/,/^void RenderGeometry::copy/{/^void RenderGeometry/!p}'
    sed -n "$functions" "$out/original/itemgeometry.cpp" > "$out/quads-old.inc"
    sed -n "$functions" "$ours/scene/itemgeometry.cpp" > "$out/quads-new.inc" ;;
  wobble)
    itemgeometry
    git -C "$ROOT" archive "$original:facet/src/plugins/wobblywindows" wobblywindows.cpp wobblywindows.h | tar -x -C "$out/original"
    sed -n '/^    struct Pair$/,/^    };/p; /^    enum WindowStatus/,/^    };/p; /^    void startMovedResized/,/^    bool m_moveWobble/{/m_moveWobble/!p}
      /^    void initWobblyInfo/,/^    static void heightRing/p' "$out/original/wobblywindows.h" > "$out/wobble-types.inc"
    echo '    void step(EffectWindow *w) { slotWindowStepUserMovedResized(w, w->frame); }
      void slotWindowStepUserMovedResized(EffectWindow *w, const RectF &geometry);' >> "$out/wobble-types.inc"
    sed -i 's/Region m_updateRegion;//' "$out/wobble-types.inc"
    sed -n '/^void WobblyWindowsEffect::slotWindowStepUserMovedResized/,/^}/p
      /^void WobblyWindowsEffect::startMovedResized/,/^bool WobblyWindowsEffect::isActive/{/isActive/!p}' "$out/original/wobblywindows.cpp" > "$out/wobble-old.inc"
    sed -n '/^WindowQuad WindowQuad::makeSubQuad/,/^void RenderGeometry::copy/{/^void RenderGeometry/!p}' "$ROOT/facet/src/scene/itemgeometry.cpp" > "$out/quads-new.inc"
    printf '#include "facet/quads.h"\nnamespace KWin {\n#include "quads-new.inc"\n}\n' > "$out/quads-new.cpp"
    here=quads-new.cpp ;;
  expo)
    git -C "$ROOT" archive "$original:facet/src/plugins/private" expolayout.cpp expolayout.h | tar -x -C "$out/original"
    sed -n '/^struct ExpoLayer$/,$p' "$out/original/expolayout.h" > "$out/layers.inc"
    sed -n '/^    QList<RectF> layout(/,/^Q_SIGNALS:/{/^Q_SIGNALS:/!p}; /^    qreal m_searchTolerance/,/^};/{/^};/!p}' "$out/original/expolayout.h" > "$out/layout.inc"
    sed -n '/^static void moveToFit/,/^#include "moc_/{/^#include/!p}' "$out/original/expolayout.cpp" > "$out/expo-old.inc" ;;
  tiles|layouts)
    new=utils/gravity.cpp
    git -C "$ROOT" archive "$original:facet/src/tiles" | tar -x -C "$out/original"
    for side in old new; do
      from="$ours/tiles"; [[ $side == new ]] || from="$out/original"
      { sed -n '/^Tile::~Tile/,/^} .. namespace/{/^} .. /!p}' "$from/tile.cpp" | sed 's/^Tile::~Tile/void Tile::goAway/; /^VirtualDesktop \*Tile::desktop(/,/^}/d; /^bool Tile::isActive(/,/^}/d'
        for function in 'static Facet::TileLayout' 'static TileModel \*modelOf' 'void CustomTile::setRelativeGeometry' 'bool CustomTile::supports' 'QList<CustomTile \*> CustomTile::split' 'void CustomTile::moveByPixels' \
          'CustomTile \*CustomTile::nextTileAt' 'Tile \*RootTile::\(pick(const\|tileForWindow\)' 'void CustomTile::remove'; do
          sed -n "/^$function/,/^}/p" "$from/customtile.cpp"
        done
        [[ $name == layouts ]] || sed -n '/^QuickRootTile::QuickRootTile/,/^} .. namespace/{/^} .. /!p}' "$from/quicktile.cpp"; } |
        sed 's/KWin::\(Tile\|Window\)/\1/g; s/LogicalOutput/Output/g; s/(TileManager \*tiling, VirtualDesktop \*desktop)/(TileManager *tiling)/; /^    \(m_desktop = desktop\|setParent(tiling)\);/d; /^QuickRootTile::~/,/^}/d' > "$out/tiles-$side.inc"
      sed -n '/^[A-Za-z]* \*\?TileManager::\(tileForWindow\|forgetWindow\)(/,/^}/p' "$from/tilemanager.cpp" | sed 's/TileManager::/Desktops::/' > "$out/desktops-$side.inc"
      # What is in the settings, for a desktop that is always the same
      sed -n '/^Tile::LayoutDirection strToLayoutDirection(/,/^}/p; /^static [A-Za-z]* \(restoreTiles\|describeTiles\|generateOutputId\)(/,/^}/p
        /^[A-Za-z]* \*\?TileManager::\(parseTilingJSon\|tileToJSon\|readSettings\|saveSettings\)(/,/^}/p' "$from/tilemanager.cpp" |
        sed 's/LogicalOutput/Output/g; s/TileManager::/Settings::/; s/rootTile->desktop()/(\&theDesktop)/' > "$out/layouts-$side.inc"
    done
    # What we have repaired
    sed -i '/^ *cg.deleteEntry("padding");/d; s/auto createDefaultSetup = \[\]/auto createDefaultSetup = [\&padding]/
      s/^ *rootTile->childTile(1)->setRelativeGeometry(.*/&\n        rootTile->setPadding(padding);/
      s/^ *QJsonDocument doc = QJsonDocument::fromJson(tiles, &error);/    padding = cg.readEntry("padding", padding);\n&/
      s/^ *geom.setRight(parentTile->relativeGeometry().right());/if (parentTile->layoutDirection() == Tile::LayoutDirection::Vertical) { geom.setBottom(parentTile->relativeGeometry().bottom()); } else\n&/' "$out/layouts-old.inc"
    sed -n '/^    void relayoutToFit/,/^};/{/^};/!p}' "$ours/tiles/quicktile.h" > "$out/quick-members.inc" ;;
  platform)
    new=utils/filedescriptor.cpp
    git -C "$ROOT" archive "$original:facet/src/plugins/qpa" clipboard.cpp eglplatformcontext.cpp | tar -x -C "$out/original"
    for side in old new; do
      from="$ours/plugins/qpa"; [[ $side == new ]] || from="$out/original"
      { sed -n '/^static \(void writeData\|QVariant readData\)(/,/^}/p' "$from/clipboard.cpp"
        sed -n '/^void EGLPlatformContext::updateFormatFromContext(/,/^}/p' "$from/eglplatformcontext.cpp"; } > "$out/platform-$side.inc"
    done ;;
  accesskeys)
    git -C "$ROOT" archive "$original:facet/src/plugins" bouncekeys slowkeys stickykeys mousekeys | tar -x -C "$out/original"
    for side in old new; do
      from="$ours/plugins"; [[ $side == new ]] || from="$out/original"
      for keys in Bounce Slow Sticky Mouse; do
        file="$from/${keys,,}keys/${keys,,}keys"
        sed -n '/^struct Modifier/,/^};/p; /^static const std::array<Modifier/,/^};/p; /^static Xkb::Modifier keyToModifier/,/^}/p' "$file.cpp"
        # Everything is open to the test, and only the constructor that connects the settings is left out.
        sed -n "/^class ${keys}KeysFilter/,/^};/p" "$file.h" | sed 's/^private:$/public:/; / m_configWatcher;/d; s/ override;/;/; /Q_OBJECT/d; s/ : public .*//; s/explicit \(.*\)();/\1();/'
        sed -n "/^${keys}KeysFilter::${keys}KeysFilter()/,/^}/p" "$file.cpp" | sed '/InputEventFilter(/d; /m_configWatcher(/d; /KWin::Plugin()/d; /QLatin1StringView groupName/,/loadConfig(m_config/d
          s/^    , m_keys/    : m_keys/; /setSingleShot/d; /connect(.*[^{]$/d; /connect(.*{$/,/^    });/d'
        sed -n "/^${keys}KeysFilter::${keys}KeysFilter()/,/^}/d; /^static std::chrono::microseconds currentTime/,/^}/p; /^\([^ ].*\)\?${keys}KeysFilter::/,/^}/p" "$file.cpp"
      done | sed 's/KWin:://g; s/std::chrono::steady_clock::now()/::now/g' > "$out/accesskeys-$side.inc"
    done
    # Ours has what the timers do in its constructor.
    sed -i 's/^    void movePointer(bool repeat);/&\n    void delayTriggered() { m_repeatTimer.start(); movePointer(false); }\n    void repeatTriggered() { movePointer(true); }/' "$out/accesskeys-new.inc" ;;
  look)
    git -C "$ROOT" show "$original:facet/src/pointer_input.cpp" > "$out/original/pointer_input.cpp"
    sed -n '/^struct Pointer[A-Za-z]*Gesture[A-Za-z]*Event$/,/^};/p; /^enum class DnDAction {/,/^};/p' "$ours/input_event.h" "$ours/wayland/abstract_data_source.h" > "$out/look-events.inc"
    functions='/^static void passOn(/,/^}/p; /^void PointerInputRedirection::process[A-Za-z]*Gesture[A-Za-z]*(/,/^}/p; /^bool PointerInputRedirection::areButtonsPressed(/,/^}/p
      /^void CursorImage::\(updateDragCursor\|updateScrollCursor\|reevaluteSource\|setSource\)(/,/^}/p'
    sed -n "$functions" "$out/original/pointer_input.cpp" | sed 's/KWin:://g' > "$out/look-old.inc"
    sed -n "$functions" "$ours/pointer_input.cpp" | sed 's/KWin:://g' > "$out/look-new.inc" ;;
  edgelife)
    new="core/rect.cpp core/region.cpp"
    for file in cpp h; do git -C "$ROOT" show "$original:facet/src/screenedge.$file" > "$out/original/screenedge.$file"; done
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      sed -n '/^class \(TouchCallback\|KWIN_EXPORT [A-Za-z]*\)\( : public QObject\)*$/,/^};/p; /^inline /,/^}/p' "$from/screenedge.h" | sed 's/^class KWIN_EXPORT \(.*\) : public QObject/class \1 : public Teller/
        /^    Q_\(OBJECT\|PROPERTY\)/d; s/^\(private\|protected\):/public:/; s/KWin:://g; 1i class Edge; class ScreenEdges;' > "$out/edgelife-class-$side.inc"
      sed -n '/^static const int DISTANCE_RESET/p; /^TouchCallback::TouchCallback(/,/^} .. namespace/{/^} .. namespace/!p}' "$from/screenedge.cpp" |
        sed 's/^ *QObject::connect(QCoreApplication::eventDispatcher.*unblockPush.*/unblock = unblockPush;/; s/KWin:://g' > "$out/edgelife-$side.inc"
    done ;;
  edges)
    old="core/rect.cpp core/region.cpp" new="core/rect.cpp core/region.cpp"
    git -C "$ROOT" show "$original:facet/src/screenedge.cpp" > "$out/original/screenedge.cpp"
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      functions=$(printf '/^%s/,/^}/p;' 'static bool is[LRTB][a-z]*Screen' 'void Edge::setGeometry' 'bool Edge::\(triggersFor\|check(\|canActivate\)' 'void Edge::markAsTriggered' \
        'void Edge::\(start\|stop\|update\)Approaching' 'void Edge::\(switchDesktop\|pushCursorBack\)' 'void ScreenEdges::\(recreateEdges\|create\|handlePointerMotion\)' \
        'static bool leadsToDesktops' 'std::unique_ptr<Edge> ScreenEdges::createEdge' 'bool ScreenEdges::createEdgeForClient')
      sed -n "/^static const int DISTANCE_RESET/p; $functions" "$from/screenedge.cpp" | sed 's/^ *QObject::connect(QCoreApplication::eventDispatcher.*unblockPush.*/unblock = unblockPush;/
        /connect(edge.get(), &Edge::approaching/d; /connect(client, &Window::closed/,/^    });/d; s/KWin:://g' > "$out/edges-$side.inc"
    done
    for direction in Horizontal Vertical; do echo "void create${direction}Edge(ElectricBorder border, const Rect &screen, const Rect &fullArea, LogicalOutput *output);"; done > "$out/edges-members-old.inc"
    echo 'std::unique_ptr<Edge> createEdge(ElectricBorder border, int x, int y, int width, int height, LogicalOutput *output, bool createAction = true);' >> "$out/edges-members-old.inc"
    echo 'std::unique_ptr<Edge> createEdge(ElectricBorder border, const Rect &geometry, LogicalOutput *output, bool createAction = true);' > "$out/edges-members-new.inc" ;;
  shell)
    git -C "$ROOT" archive "$original:facet/src" wayland/xdgshell.cpp layershellv1integration.cpp inputpanelv1window.cpp | tar -x -C "$out/original"
    sed -n '/^class XdgPositionerData/,/^};/p' "$ours/wayland/xdgshell_p.h" > "$out/positioner-data.inc"
    functions='/^static QPointF popupOffset/,/^}/p; /^RectF XdgPositioner::placement/,/^}/p; /^static const Qt::Edges Anchor/p; /^static void rearrangeLayer/,/^}/p
      /^void InputPanelV1Window::resetPosition/,/^}/p'
    sed -n "$functions" "$out"/original/{wayland/xdgshell,layershellv1integration,inputpanelv1window}.cpp > "$out/shell-old.inc"
    sed -n "$functions" "$ours"/{wayland/xdgshell,layershellv1integration,inputpanelv1window}.cpp > "$out/shell-new.inc" ;;
  inputs)
    git -C "$ROOT" show "$original:facet/src/input.cpp" > "$out/original/input.cpp"
    { sed -n '/^enum class [A-Za-z]* {/,/^};/p' "$ours"/{core/inputdevice,globalshortcuts}.h; sed -n '/^struct [A-Za-z]*Event$/,/^};/p' "$ours/input_event.h"; } > "$out/inputs-events.inc"
    # Tablets and the first touch need real windows, and nothing has changed there.
    functions='/^class UserActivitySpy /,/^};/p; /^void InputRedirection::\(setupInputFilters\|addInputDevice\|updateAvailableInputDevices\)(/,/^}/p'
    last='/^class ForwardInputFilter /,/^};/{ /^    bool \(touchDown\|tablet[A-Za-z]*\|emulateTabletEvent\)(/,/^    }$/d; /^    TabletPadV2Interface/,/^    }$/d; p }'
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      { sed -n "$last" "$from/input.cpp"; sed -n "$functions" "$from/input.cpp"; } > "$out/inputs-$side.inc"
    done ;;
  taskbar)
    git -C "$ROOT" show "$original:facet/src/window.cpp" > "$out/original/window.cpp"
    functions='/^void Window::setupWindowManagementInterface()/,/^}/p'
    sed -n "$functions" "$out/original/window.cpp" > "$out/taskbar-old.inc"
    sed -n "$functions" "$ours/window.cpp" > "$out/taskbar-new.inc" ;;
  events)
    echo '#define KWINDOWSYSTEM_EXPORT' > "$out/kwindowsystem_export.h"
    for file in events x11window; do git -C "$ROOT" show "$original:facet/src/$file.cpp" > "$out/original/$file.cpp"; done
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      sed -n '/^static xcb_window_t findEventWindow(/,/^}/p; /^bool X11Window::windowEvent(/,/^}/p; /^void X11Window::destroyNotifyEvent(/,/^}/p; /^void X11Window::readActivities(/,/^}/p' \
        "$from"/{events,x11window}.cpp > "$out/events-$side.inc"
    done ;;
  x11)
    new="core/rect.cpp utils/gravity.cpp"
    for file in x11window events netinfo group window workspace; do git -C "$ROOT" show "$original:facet/src/$file.cpp" > "$out/original/$file.cpp"; done
    echo '#define KWINDOWSYSTEM_EXPORT' > "$out/kwindowsystem_export.h"
    sed -n '/^struct SessionInfo$/,/^};/p' "$ours/sm.h" > "$out/x11-session.inc"
    sed -n '/^    struct SyncRequest$/,/^    };/p' "$ours/x11window.h" > "$out/x11-sync.inc"
    sed -n '/^uint32_t toXNative(qreal/,/^QString atomName/{/^QString/!p}' "$ours/utils/xcbutils.cpp" > "$out/x11-units.inc"
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      { sed -n '/^const NET::WindowTypes SUPPORTED_/,/;$/p; /^struct TransientGraph$/,/^};/p; /^static \(Sync syncState\|Frame frameAround\)(/,/^}/p
          /^[A-Z_a-z].* X11Window::\(is\(Movable\|MovableAcrossScreens\|Resizable\|Maximizable\|FullScreenable\|Minimizable\|WaitingForInteractiveResizeSync\)\|windowType\|detectNoBorder\|preferredDecorationMode\)(/,/^}/p
          /^[A-Z_a-z].* X11Window::\(update\(AllowedActions\|Visibility\|UserTime\)\|internal\(Show\|Hide\|Keep\)\|setMappingState\|\(frame\|client\)\(Pos\|Size\)To[A-Za-z]*\|configure\|NETMoveResizeWindow\|restackWindow\|sendSyncRequest\|ackSync\|ackSyncTimeout\|finishSync\)(/,/^}/p
          /^[A-Z_a-z].* X11Window::\(readTransientProperty\|setTransient\|removeFromMainClients\|cleanGrouping\|checkGroupTransients\|verifyTransientFor\|addTransient\|checkTransient\|hasTransient\|hasTransientInternal\)(/,/^}/p
          /^[A-Z_a-z].* X11Window::\(mainWindows\|checkGroup\|changeClientLeaderGroup\|belongToSameApplication\|sameAppWindowRoleMatch\|userTime\|readUserTimeMapTimestamp\)(/,/^}/p' "$from/x11window.cpp"
        # What a new window gets, without the first part of the function, which only asks the X server
        echo 'void X11Window::arrive(bool isMapped) {'
        sed -n '/^bool X11Window::manage(/,/^}/{ /^    \(bool init_minimize\|const bool iconic\) = /p; /^    KStartupInfoId asn_id;/,/^    updateWindowRules(Rules::All)/p; }' "$from/x11window.cpp"; echo '}'
        sed -n '/^static Qt::MouseButton x11ToQtMouseButton(/,/^}/p; /^void X11Window::\(configureRequestEvent\|focusInEvent\|NETMoveResize\)(/,/^}/p' "$from/events.cpp"
        echo 'static void unmanagedRequest(xcb_generic_event_t *e) {'
        sed -n '/^    case XCB_CONFIGURE_REQUEST: {/,/^        break;/{ /^    case/d; /^        break/d; p; }' "$from/events.cpp"; echo '}'
        sed -n '/^void \(WinInfo::changeState\|RootInfo::\(changeActiveWindow\|restackWindow\)\)(/,/^}/p; /^void Group::\(updateUserTime\|startupIdChanged\)(/,/^}/p' "$from"/{netinfo,group}.cpp
        sed -n '/^bool Window::isSpecialWindow(/,/^}/p; /^QList<Window \*> Window::allMainWindows(/,/^}/p; /^Group \*Workspace::findClientLeaderGroup(/,/^}/p' "$from"/{window,workspace}.cpp; } > "$out/x11-$side.inc"
    done ;;
  sizes)
    new=core/rect.cpp
    for file in window waylandwindow x11window xdgshellwindow; do git -C "$ROOT" show "$original:facet/src/$file.cpp" > "$out/original/$file.cpp"; done
    sed -n '/^uint32_t toXNative(qreal/,/^QString atomName/{/^QString/!p}' "$ours/utils/xcbutils.cpp" > "$out/sizes-units.inc"
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      { sed -n '/^static QuickTileMode combineQuickTileMode(/,/^}/p
          /^[A-Za-z]* Window::\(constrain[A-Za-z]*Size\|keepInArea\|moveToArea\|ensureSpecialStateGeometry\|check[A-Za-z]*Position\|setVirtualKeyboardGeometry\|updateElectricGeometryRestore\|quickTileGeometryRestore\)(/,/^}/p
          /^[A-Za-z]* Window::\(nextInteractiveMoveGeometry\|handle[A-Za-z]*TileShortcut\|setQuickTileMode\|requestTile\|sendToOutput\)(/,/^}/p' "$from/window.cpp"
        sed -n '/^static QPointF gravityReferencePoint(/,/^}/p; /^static bool changeMaximizeRecursion/p; /^static Frame frameAround(/,/^}/p
          /^\(const \)\?[A-Za-z]* X11Window::\(\(next[FC]\|f\|c\)[a-z]*\(Pos\|Size\)To[A-Za-z]*\|constrainClientSize\|minSize\|maxSize\|getWmNormalHints\|calculateGravitation\)(/,/^}/p
          /^[A-Za-z]* X11Window::\(configureRequest\|resizeWithChecks\|maximize\|setFullScreen\|updateFullscreenMonitors\|fullscreenMonitorsArea\)(/,/^}/p' "$from/x11window.cpp"
        # What happens to the size of a new window, out of a long function
        echo 'void X11Window::firstSize(const RectF &geom, RectF area, bool session, bool partial_keep_in_area, bool dontKeepInArea) {'
        sed -n '/^    if (!session) { .* has a better handling/,/^    .. Initial desktop placement/p' "$from/x11window.cpp"; echo '}'
        sed -n '/^RectF WaylandWindow::resizeWithChecks(/,/^}/p; /^static bool changeMaximizeRecursion/p; /^[A-Za-z]* XdgToplevelWindow::\(minSize\|maxSize\|maximize\|setFullScreen\)(/,/^}/p' "$from"/{wayland,xdgshell}window.cpp |
          sed 's/WaylandWindow::/XdgToplevelWindow::/; s/changeMaximizeRecursion/changeRecursion/'; } > "$out/sizes-$side.inc"
    done ;;
  areas)
    git -C "$ROOT" show "$original:facet/src/window.cpp" > "$out/original/window.cpp"
    functions='/^RectF Window::keepInArea(/,/^}/p; /^void Window::checkOffscreenPosition(/,/^}/p; /^RectF Window::moveToArea(/,/^}/p'
    sed -n "$functions" "$out/original/window.cpp" > "$out/areas-old.inc"
    sed -n "$functions" "$ours/window.cpp" > "$out/areas-new.inc" ;;
  tree) . "$ROOT/tests/facet/tree.sh" ;;
  wayland) . "$ROOT/tests/facet/wayland.sh" ;;
  requests) . "$ROOT/tests/facet/requests.sh" ;;
  scene)
    new="core/rect.cpp core/region.cpp"
    itemgeometry
    git -C "$ROOT" archive "$original:facet/src" scene | tar -x -C "$out/original"
    sed -n '/^class AtlasOpenGL/,/^};/p' "$ours/scene/opengl/atlas.h" > "$out/atlas-class.inc"
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      { sed -n '/^void RenderGeometry::append/,/^}/p' "$from/scene/itemgeometry.cpp"
        sed -n '/^static inline void distribute/,/^}/p; /::buildQuads(/,/^}/p' "$from"/scene/{shadowitem,outlinedborderitem,decorationitem}.cpp
        sed -n '/^static RenderGeometry clipQuads/,/^}/p' "$from/scene/itemrenderer_opengl.cpp"
        sed -n '/^namespace KWin/,/^} .. namespace/p' "$from/scene/opengl/atlas.cpp" | sed '1,2d; $d'; } > "$out/scene-$side.inc"
    done ;;
  planes)
    new="core/rect.cpp core/region.cpp"
    git -C "$ROOT" archive "$original:facet/src" compositor.cpp compositor.h core/outputlayer.cpp | tar -x -C "$out/original"
    # Only the types of these two, and nothing that asks for a graphics card.
    mkdir -p "$out/core"
    { echo '#pragma once'; echo '#include "core/region.h"'; echo 'namespace KWin {'; sed -n '/^class KWIN_EXPORT OutputTransform/,/^};/p' "$ours/core/output.h"; echo '}'; } > "$out/core/output.h"
    { echo '#pragma once'; echo 'namespace KWin {'; sed -n '/^enum class OutputLayerType/,/^};/p' "$ours/core/outputlayer.h"; echo '}'; } > "$out/core/outputlayer.h"
    { printf '#include <QMatrix4x4>\n#include "core/output.h"\n#include "core/regionbridge.h"\n#include "facet/transform.h"\nnamespace KWin {\n'
      sed -n '/^OutputTransform::Kind OutputTransform::kind/,/^LogicalOutput::LogicalOutput/{/^LogicalOutput/!p}' "$ours/core/output.cpp"; echo '}'; } > "$out/turn.cpp"
    here=turn.cpp
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      sed -n '/^    struct LayerData/,/^    };/p; /^    std::pair<QList<Compositor::LayerData>/,/;$/p; /^    std::unordered_.*m_\(primaryViews\|overlay[A-Za-z]*\|brokenCursors\);/p; /m_allowOverlaysEnv;/p' "$from/compositor.h" | sed 's/Compositor::LayerData/LayerData/' > "$out/planes-class-$side.inc"
      { sed -n '/^static bool isTearingRequested(/,/^}/p; /^static QList<QByteArray> splitPathList(/,/^}/p; /^static RenderDevice \*selectRenderDevice(/,/^}/p
          /^static \(Rect map[A-Za-z]*\|Facet::Raster raster\|Facet::Light light\)(/,/^}/p; /^static bool \(prepareDirectScanout\|prepareRendering\|renderLayer\)(/,/^}/p
          /^static OutputLayer \*findLayer(/,/^}/p; /^static std::optional<std::unordered_map<OutputLayer \*, Item \*>> assignLayers(/,/^}/p; /^struct LayerPlan/,/^};/p
          /^std::pair<QList<Compositor::LayerData>/,/^}/p; /^void Compositor::composite(/,/^}/p' "$from/compositor.cpp"
        sed -n '/^QList<FormatInfo> OutputLayer::filterAndSortFormats(/,/^}/p' "$from/core/outputlayer.cpp" | sed 's/^QList<FormatInfo> OutputLayer::/static QList<FormatInfo> /'; } |
        sed 's/qobject_cast</dynamic_cast</g; s/BackendOutput::ColorPowerTradeoff/Tradeoff/g; s/const FormatModifierMap &/const QMap<uint32_t, int> \&/' > "$out/planes-$side.inc"
    done
    # See planes.cpp for what is wrong with these.
    sed -i '/^        if (!fallback1) {/,/^        }/s/assignLayers(primaryView, scenePlusCursor, allowedOutputLayers);/assignLayers(primaryView, scenePlusCursor, allowedOutputLayers); if (!idealLayerAssignments) idealLayerAssignments = assignLayers(primaryView, sceneOnly, allowedOutputLayers);/
      s/^    .. every item below the scene needs to be treated as an underlay/    noteTies(sortedLayers);/
      s/frame->setBrightness(\(std::pow(std::clamp(.*, 2\.2)\));/frame->setBrightness(settled(\1, output->brightnessSetting()));/
      s/frame->setDimmingFactor(\(std::clamp(.*)\));/frame->setDimmingFactor(settled(\1, output->dimming()));/
      /forceRepaintForDimming = /s/currentDimming()/dimming()/' "$out/planes-old.inc"
    [[ $(grep -c '(settled(\|- output->dimming())' "$out/planes-old.inc") == 3 ]] || die "the original is not what it was" ;;
  edid)
    old="utils/edid.cpp core/colorspace.cpp" new=core/colorspace.cpp here=edid.cpp
    git -C "$ROOT" archive "$original:facet/src" utils/{edid.cpp,edid.h,c_ptr.h,envvar.h} | tar -x -C "$out/original"
    sed -i 's/"core\/colorspace.h"/"original\/core\/colorspace.h"/' "$out/original/utils/edid.h"
    # Both sides with our colors, which are more exact than the original's. See color.cpp for those.
    command cp -f "$ours/core/colorspace.h" "$out/original/core"
    sed 's#"facet/color.h"#"original/color.h"#' "$ours/core/colorspace.cpp" > "$out/original/core/colorspace.cpp"
    sed 's#"core/colorspace.h"#"original/core/colorspace.h"#' "$ROOT/facet/rust/ffi/include/facet/color.h" > "$out/original/color.h"
    command cp -f "$ours"/utils/{edid.cpp,edid.h,envvar.h} "$out"
    printf '#pragma once\n#include <QLoggingCategory>\nQ_DECLARE_LOGGING_CATEGORY(KWIN_CORE)\n' > "$out/common.h"
    printf '#include <QString>\ninline QString i18n(const char *text) { return QString::fromLatin1(text); }\n' > "$out/KLocalizedString"
    inside='libs="$(pkg-config --libs libdisplay-info)"' ;;
  copies)
    new="core/rect.cpp core/region.cpp core/drm_formats.cpp"
    sed -n '/^struct GraphicsBufferOptions/,/^};/p' "$ours/core/graphicsbufferallocator.h" > "$out/copies-types.inc"
    for file in cpp h; do git -C "$ROOT" show "$original:facet/src/multigpuswapchain.$file" > "$out/original/multigpuswapchain.$file"; done
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      # Without the class that draws with OpenGL, which decides nothing, and with settings that can change.
      { echo 'class MultiGpuCopy;'
        sed -n '/^class KWIN_EXPORT MultiGpuSwapchain/,/^};/p' "$from/multigpuswapchain.h"
        sed -n '/^class MultiGpuCopy : /,$p' "$from/multigpuswapchain.cpp" | sed '/^#include "moc_/,$d; /^std::optional<MultiGpuSwapchain::Ret> EglMultiGpuCopy::copy(/,/^}/d' | tac | sed '0,/^}$/d' | tac
        echo 'void MultiGpuCopy::gpuReset() { note("reset"); }'; } |
        sed 's/public QObject/public Thing/; /Q_OBJECT/d; s/Q_SIGNALS:/public:/; s/^private:/public:/; s/qobject_cast</dynamic_cast</; s/^static const auto s_/static std::optional<bool> s_/; s/~MultiGpuSwapchain() override/~MultiGpuSwapchain()/; s/KWin::CopyRet/CopyRet/' > "$out/copies-$side.inc"
    done ;;
  gpu)
    old="opengl/glplatform.cpp utils/version.cpp" new="opengl/glplatform.cpp utils/version.cpp"
    git -C "$ROOT" archive "$original:facet/src" opengl/glplatform.cpp opengl/glplatform.h utils/version.cpp utils/version.h effect/globals.h | tar -x -C "$out/original"
    sed -i 's/"\(effect\|utils\)\//"original\/\1\//' "$out/original/opengl/glplatform.h"
    sed -i '/^Q_DECLARE_METATYPE(std::/d' "$out/original/effect/globals.h" # once is enough
    # Here the original looks at a text that it has already given back.
    sed -i 's/m_chipset = tokens.at(3).mid(1, -1);/const QByteArray kept = tokens.at(3).mid(1, -1); m_chipset = kept;/' "$out/original/opengl/glplatform.cpp" ;;
  shaders)
    new="core/colorspace.cpp core/colorpipeline.cpp utils/version.cpp"
    mkdir -p "$out/files" # instead of the files inside KWin
    command cp -f "$ours"/opengl/*.{frag,vert,glsl} "$out/files"
    git -C "$ROOT" archive "$original:facet/src" opengl | tar -x -C "$out/original"
    # What is wrong with it is above mistakes() in shaders.cpp.
    sed -i '/^bool GLShader::compile(/,/^}/{/glCreateShader/d; s/^    const char \*src = .*$/    GLuint shader = glCreateShader(shaderType); \/\/ mended\n&/}' "$out/original/opengl/glshader.cpp"
    sed -i '/^    if (!profile) {$/,/^    }$/s/^        return false;$/        m_profile.reset(); \/\/ mended\n&/' "$out/original/opengl/icc_shader.cpp"
    [[ $(cat "$out"/original/opengl/{glshader,icc_shader}.cpp | grep -c '// mended$') == 2 ]] || die "the original is not what it was"
    for side in old new; do
      from="$ours/opengl"; [[ $side == new ]] || from="$out/original/opengl"
      { sed -n '/^class KWIN_EXPORT GLShader$/,/^};/p' "$from/glshader.h"
        sed -n '/^enum class ShaderTrait {/,/^};/p; /^Q_DECLARE_FLAGS/p; /^class KWIN_EXPORT ShaderManager$/,/^};/p' "$from/glshadermanager.h"
        sed -n '/^class KWIN_EXPORT IccShader$/,/^};/p' "$from/icc_shader.h"; } | sed 's/^\(private\|protected\):/public:/' > "$out/shaders-$side-types.inc"
      for file in glshader glshadermanager icc_shader; do sed '1,/^{$/d' "$from/$file.cpp" | tac | sed '0,/^}$/{//d}' | tac; done |
        sed 's|":/opengl/|"files/|' > "$out/shaders-$side.inc"
    done ;;
  glcontext)
    new="core/colorspace.cpp core/drm_formats.cpp core/rect.cpp utils/version.cpp"
    git -C "$ROOT" archive "$original:facet/src" opengl | tar -x -C "$out/original"
    { sed -n '/^#ifndef EGL_D/,/^#endif/p' "$ours/opengl/egldisplay.cpp"
      sed -n '/^static inline QString getEglErrorString(/,/^}/p' "$ours/opengl/eglutils_p.h"; } > "$out/glcontext-errors.inc"
    for side in old new; do
      from="$ours/opengl"; [[ $side == new ]] || from="$out/original/opengl"
      { sed -n '/^class KWIN_EXPORT AbstractOpenGLContextAttributeBuilder$/,/^inline QDebug/p' "$from/abstract_opengl_context_attribute_builder.h" | sed '$d'
        sed -n '/^inline QDebug/,/^}/p' "$from/abstract_opengl_context_attribute_builder.h"
        sed -n '/^class KWIN_EXPORT EglOpenGLES/,/^};/p' "$from/egl_context_attribute_builder.h"
        sed -n '/^class KWIN_EXPORT EglDisplay /,/^};/p' "$from/egldisplay.h"
        sed -n '/^class KWIN_EXPORT EglContext /,/^};/p' "$from/eglcontext.h"; } |
        sed 's/public QObject/public Thing/; /Q_OBJECT/d; s/^Q_SIGNALS:/public:/; s/^\(private\|protected\):/public:/; s/ ~EglDisplay() override/ ~EglDisplay()/' > "$out/glcontext-$side-types.inc"
      for file in abstract_opengl_context_attribute_builder egl_context_attribute_builder egldisplay eglcontext; do
        sed '1,/^{$/d; /^#include "moc_/d' "$from/$file.cpp" | tac | sed '0,/^}$/{//d}' | tac
      done | sed 's/connect(buffer, &QObject::destroyed, this, /whenDestroyed(buffer, /; s/^static const auto s_disableUdmabuf = .*/static auto \&s_disableUdmabuf = udmabufSetting;/' > "$out/glcontext-$side.inc"
      { echo 'static auto &s_dmabufV6Env = dmabufSetting;'; sed -n '/^void EglBackend::updateDmabufTranches()/,/^}/p' "$from/eglbackend.cpp"; } >> "$out/glcontext-$side.inc"
    done ;;
  textures)
    new="core/rect.cpp core/region.cpp"
    git -C "$ROOT" archive "$original:facet/src" opengl | tar -x -C "$out/original"
    mkdir -p "$out/core"
    { printf '#pragma once\n#include "core/region.h"\n#include <QMatrix4x4>\nnamespace KWin {\n'
      sed -n '/^class KWIN_EXPORT OutputTransform/,/^};/p' "$ours/core/output.h"; echo '}'; } > "$out/core/output.h"
    sed -n '/^OutputTransform::Kind OutputTransform::kind/,/^LogicalOutput::LogicalOutput/{/^LogicalOutput/!p}' "$ours/core/output.cpp" > "$out/textures-turns.inc"
    sed -i '/^QImage GLTexture::toImage/,/^}/{s/^    glReadPixels(.*$/    checkGLError("before reading pixels");\n&\n    const bool failed = checkGLError("reading pixels");/
      s/^    return ret;$/    return failed ? QImage() : ret;/}' "$out/original/opengl/gltexture.cpp"
    [[ $(grep -c 'checkGLError\|return failed' "$out/original/opengl/gltexture.cpp") == 3 ]] || die "the original is not what it was"
    for side in old new; do
      from="$ours/opengl"; [[ $side == new ]] || from="$out/original/opengl"
      { echo 'class GLTexturePrivate;'
        sed -n '/^class KWIN_EXPORT GLTexture$/,/^};/p' "$from/gltexture.h"
        sed -n '/^class KWIN_EXPORT GLTexturePrivate$/,/^};/p' "$from/gltexture_p.h"
        sed -n '/^class KWIN_EXPORT GLFramebuffer$/,/^};/p' "$from/glframebuffer.h"; } | sed 's/^\(private\|protected\):/public:/' > "$out/textures-$side-types.inc"
      printf 'bool checkGLError(const char *);\nbool readPixels(const QSize &, GLenum, void *, GLsizei);\n' >> "$out/textures-$side-types.inc"
      for file in gltexture glframebuffer glutils; do sed '1,/^{$/d' "$from/$file.cpp" | tac | sed '0,/^}/{//d}' | tac; done | sed 's/KWin::GLVertexBuffer::/GLVertexBuffer::/' > "$out/textures-$side.inc"
    done ;;
  vertices)
    old="core/rect.cpp core/region.cpp" new="$old"
    git -C "$ROOT" archive "$original:facet/src" opengl | tar -x -C "$out/original"
    sed -i 's|"core/|"original/core/|' "$out"/original/opengl/glvertexbuffer.h
    # What is wrong with it is at the top of vertices.cpp.
    sed -i '/^void IndexBuffer::accommodate/,/^}/{
      s/^    m_count \*= 2;$/    m_count = std::max<size_t>(m_count, 512); while (m_count < count) m_count *= 2;/
      s/m_data.reserve(/m_data.resize(/; s/m_count \* sizeof(uint16_t)/m_data.size() * sizeof(uint16_t)/
    }' "$out/original/opengl/glvertexbuffer.cpp"
    [[ $(grep -c 'm_count, 512\|m_data.resize\|m_data.size() \*' "$out/original/opengl/glvertexbuffer.cpp") == 3 ]] || die "the original is not what it was"
    for side in old new; do
      from="$ours/opengl"; [[ $side == new ]] || from="$out/original/opengl"
      sed -n '/^class KWIN_EXPORT IndexBuffer$/,/^};/p' "$from/glvertexbuffer_p.h" > "$out/vertices-$side-corners.inc"
      sed '1,/^{$/d' "$from/glvertexbuffer.cpp" | tac | sed '0,/^}$/{//d}' | tac > "$out/vertices-$side.inc"
    done ;;
  motion)
    old="effect/springmotion.cpp effect/timeline.cpp shakedetector.cpp" new="core/rect.cpp core/region.cpp effect/springmotion.cpp" here="timeline.cpp shakedetector.cpp"
    git -C "$ROOT" archive "$original:facet/src" effect/{springmotion,timeline}.{cpp,h} | tar -x -C "$out/original"
    git -C "$ROOT" archive "$original:facet/src/plugins/shakecursor" shakedetector.cpp shakedetector.h | tar -x -C "$out/original"
    command cp -f "$ours"/effect/timeline.cpp "$ours"/plugins/shakecursor/shakedetector.{cpp,h} "$out"
    # Without the functions that ask a display for the time.
    sed -i '/(const RenderView \*view)$/,/^}/d; /#include "\(core\/renderdevice\|scene\/scene\)\.h"/d' "$out/original/effect/timeline.cpp" "$out/timeline.cpp"
    sed -i 's/"effect\/springmotion.h"/"original\/effect\/springmotion.h"/' "$out/original/effect/springmotion.cpp"
    # All that a shaken pointer needs to know about events, once for each side.
    printf '#include <QPointF>\n#include <chrono>\nnamespace KWin {\nstruct PointerMotionEvent { QPointF position; std::chrono::microseconds timestamp; };\n}\n' > "$out/input_event.h" ;;
  search)
    git -C "$ROOT" archive "$original:facet/src/plugins" krunner-integration | tar -x -C "$out/original"
    for side in old new; do
      from="$ours/plugins/krunner-integration"; [[ $side == new ]] || from="$out/original/krunner-integration"
      { sed -n '/^class WindowsRunner : /,/^};/p' "$from/windowsrunnerinterface.h" | sed 's/ : public Plugin.*//; /Q_OBJECT\|Q_CLASSINFO/d; s/explicit WindowsRunner();/WindowsRunner() = default;/'
        sed -n '/^static Facet::Utf16 view(/,/^}/p; /^\(RemoteMatch\|RemoteMatches\|void\|bool\) WindowsRunner::/,/^}/p' "$from/windowsrunnerinterface.cpp"; } > "$out/search-$side.inc"
    done ;;
  views)
    new=core/rect.cpp
    git -C "$ROOT" archive "$original:facet/src/plugins" overview windowview | tar -x -C "$out/original"
    mkdir -p "$out/effect"
    command cp -f "$ROOT/tests/facet/views-state.h" "$out/effect/effecttogglablestate.h"
    sed -i 's/ PresentWindowsMode m_mode;$/ PresentWindowsMode m_mode = ModeCurrentDesktop;/' "$out/original/windowview/windowvieweffect.h"
    grep -q 'm_mode = Mode' "$out/original/windowview/windowvieweffect.h" || die "the original is not what it was"
    # It kept some edges when the settings were read again, and every edge for fingers.
    sed -i '/^void WindowViewEffect::reconfigure(/,/WindowViewConfig::borderActivate();/{
      /^    for (ElectricBorder border : std::as_const(m_borderActivate)) {/,/^    m_borderActivateClass.clear();/{
        /m_borderActivateClass.clear/!d
        s/.*/    for (auto *borders : {\&m_borderActivate, \&m_borderActivateAll, \&m_borderActivateClass, \&m_borderActivateClassCurrentDesktop}) {\
        for (ElectricBorder border : std::as_const(*borders)) effects->unreserveElectricBorder(border, this);\
        borders->clear();\
    }\
    for (auto *borders : {\&m_touchBorderActivate, \&m_touchBorderActivateAll, \&m_touchBorderActivateClass, \&m_touchBorderActivateClassCurrentDesktop}) {\
        for (ElectricBorder border : std::as_const(*borders)) effects->unregisterTouchBorder(border, m_realtimeToggleAction);\
        borders->clear();\
    }/
      }
    }' "$out/original/windowview/windowvieweffect.cpp"
    [[ $(grep -c 'effects->unregisterTouchBorder(border, m_realtime' "$out/original/windowview/windowvieweffect.cpp") == 1 ]] || die "the original is not what it was"
    for side in old new; do
      from="$ours/plugins"; [[ $side == new ]] || from="$out/original"
      # Signals write down that they were sent.
      { sed -n '/^class \(Overview\|WindowView\)Effect : /,/^};/p' "$from"/{overview/overview,windowview/windowview}effect.h |
          sed '/Q_OBJECT\|Q_ENUM\|Q_PROPERTY\|Q_CLASSINFO/d; s/^private:/public:/; /^Q_SIGNALS:/,/^p[a-z]*.*:$/s/^    void \([a-zA-Z]*\)(\(.*\));$/    void \1(\2) { told("\1"); }/; s/KWin::LogicalOutput/LogicalOutput/; s/ override;/;/; s/^Q_SIGNALS:/public:/'
        sed '1,/^{$/d; /^} .. namespace/,$d' "$from/overview/overvieweffect.cpp"
        sed '1,/^{$/d; /^} .. namespace/,$d' "$from/windowview/windowvieweffect.cpp"; } > "$out/views-$side.inc"
    done ;;
  dwell)
    git -C "$ROOT" archive "$original:facet/src" plugins/dwellclicker dpmsinputeventfilter.h dpmsinputeventfilter.cpp | tar -x -C "$out/original"
    # On a locked screen the key that wakes it also belongs to the password, which the original swallowed, if it types a
    # letter or helps to (belongsToPassword in dwell.cpp says the same once more). And the release of a button that went down
    # before the screens turned off goes on to whoever heard of the press, for the pen and the tablet's buttons too.
    sed -i '/::keyboardKey(KeyboardKeyEvent/,/^}/s/^        notify();$/        const bool counts = waylandServer()->isScreenLocked() \&\& belongsToPassword(event);\n        notify();\n        return !counts || workspace()->dpmsState() != Workspace::DpmsState::On;/' "$out/original/dpmsinputeventfilter.cpp"
    sed -i '/::pointerButton(PointerButtonEvent/,/^}/s/^    return true;$/    return event->state == PointerButtonState::Pressed;/' "$out/original/dpmsinputeventfilter.cpp"
    sed -i '/::tabletToolTipEvent(TabletToolTipEvent/,/^}/s/^    return true;$/    return event->type == TabletToolTipEvent::Press;/
      /::tablet\(Tool\|Pad\)ButtonEvent(/,/^}/s/^    return true;$/    return event->pressed;/' "$out/original/dpmsinputeventfilter.cpp"
    [[ $(grep -c 'return event->pressed;\|return event->type == TabletToolTipEvent::Press;' "$out/original/dpmsinputeventfilter.cpp") == 3 ]] &&
    grep -q 'bool counts = waylandServer' "$out/original/dpmsinputeventfilter.cpp" &&
      grep -q 'return event->state == PointerButtonState::Pressed;' "$out/original/dpmsinputeventfilter.cpp" || die "the original is not what it was"
    for side in old new; do
      from="$ours"; [[ $side == new ]] || from="$out/original"
      { sed -n '/^class DwellClickerEffect /,/^};/p' "$from/plugins/dwellclicker/dwellclicker.h"
        sed -n '/^class KWIN_EXPORT DpmsInputEventFilter /,/^};/p' "$from/dpmsinputeventfilter.h" | sed 's/KWIN_EXPORT //; s/public QObject/public Thing/'; } |
        sed '/Q_OBJECT\|Q_CLASSINFO\|Q_PROPERTY/d; s/^private\( Q_SLOTS\)\?:/public:/; s/ override;/;/' > "$out/dwell-$side.inc"
      sed -n '/^[a-z0-9]* \?DwellClickerEffect::/,/^}/p' "$from/plugins/dwellclicker/dwellclicker.cpp" |
        sed 's/std::chrono::steady_clock::now()/madeUpNow()/' >> "$out/dwell-$side.inc"
      sed '1,/^{$/d; /^}$/{N;/moc_/,$d}' "$from/dpmsinputeventfilter.cpp" >> "$out/dwell-$side.inc"
    done ;;
  aside)
    new=core/rect.cpp
    effects="diminactive/diminactive highlightwindow/highlightwindow thumbnailaside/thumbnailaside kscreen/kscreen touchpoints/touchpoints"
    git -C "$ROOT" archive "$original:facet/src/plugins" diminactive highlightwindow thumbnailaside kscreen touchpoints screenedge | tar -x -C "$out/original"
    # The space between the small pictures pushed the upper ones off the screen.
    sed -i 's/^    double scale = area.height() \/ double(height);$/    double scale = std::max(area.height() - spacing * double(windows.size()), 0.0) \/ double(height);/' "$out/original/thumbnailaside/thumbnailaside.cpp"
    grep -q 'spacing \* double(windows.size())' "$out/original/thumbnailaside/thumbnailaside.cpp" || die "the original is not what it was"
    for side in old new; do
      from="$ours/plugins"; [[ $side == new ]] || from="$out/original"
      { for effect in $effects; do sed '1,/^{$/d; /^} .. namespace/,$d' "$from/$effect.h"; done |
          sed '/Q_OBJECT\|Q_CLASSINFO\|Q_PROPERTY\|^class [A-Za-z]*;$/d; s/^\(public\|private\)\( Q_SLOTS\)\?:/public:/; s/ override;/;/; s/ override$//'
        for effect in $effects; do sed '1,/^{$/d; /^} .. namespace/,$d' "$from/$effect.cpp"; done | sed '/^void TouchPointsEffect::paintScreen\(Setup\|Finish\)Gl/,/^}/d; s/KWin::EffectWindow/EffectWindow/'
        # Only where it goes
        sed -n '/^QImage ScreenEdgeEffect::edgeGlowImage(/,/^}/p' "$from/screenedge/screenedgeeffect.cpp" |
          sed 's/^QImage ScreenEdgeEffect::edgeGlowImage(/static void edgeGlow(/; /ensureGlowSvg\|QPixmap image\|image\.fill\|p\.begin\|p\.end\|image\.toImage/d; s/QPainter p/Painter p/; s/return QImage{}/return/; s/QPixmap l, r, c/Glow::Picture l, r, c/; s/m_glow->/glowNow./'
      } > "$out/aside-$side.inc"
      sed -i 's/^    void paintScreenSetupGl(.*;$/    void paintScreenSetupGl(const RenderTarget \&, int) { }/; s/^    void paintScreenFinishGl();$/    void paintScreenFinishGl() { }/' "$out/aside-$side.inc"
    done ;;
  marks)
    new=core/rect.cpp
    git -C "$ROOT" archive "$original:facet/src/plugins" mousemark | tar -x -C "$out/original"
    sed -i 's/^    State state;$/    State state = State::NONE;/' "$out/original/mousemark/mousemark.h"
    sed -i '/Rect repaint = Rect(std::min/,+1{s/Rect(std::min(pos.x(), pos2.x()), std::min(pos.y(), pos2.y()),/Rect(QPoint(std::floor(std::min(pos.x(), pos2.x())), std::floor(std::min(pos.y(), pos2.y()))),/;s/std::max(pos.x(), pos2.x()), std::max(pos.y(), pos2.y()));/QPoint(std::ceil(std::max(pos.x(), pos2.x())), std::ceil(std::max(pos.y(), pos2.y()))));/}' "$out/original/mousemark/mousemark.cpp"
    # A width that the settings don't offer was taken as it was.
    sed -i 's/^    width = MouseMarkConfig::lineWidth();$/    width = std::clamp<qint64>(MouseMarkConfig::lineWidth(), 1, 10);/' "$out/original/mousemark/mousemark.cpp"
    grep -q 'clamp<qint64>' "$out/original/mousemark/mousemark.cpp" || die "the original is not what it was"
    [[ $(cat "$out/original/mousemark/"mousemark.{h,cpp} | grep -c 'state = State::NONE;$\|QPoint(std::floor\|QPoint(std::ceil') == 3 ]] || die "the original is not what it was"
    for side in old new; do
      from="$ours/plugins"; [[ $side == new ]] || from="$out/original"
      { [[ $side == new ]] || echo 'static int width_2 = 1;'
        sed '1,/^{$/d; /^} .. namespace/,$d; /Q_OBJECT\|Q_PROPERTY/d; s/^private\( Q_SLOTS\)\?:/public:/; s/ override;/;/' "$from/mousemark/mousemark.h"
        # The file and the line are in one of its messages.
        sed '1,/^{$/d; /^} .. namespace/,$d; /^static int width_2/d; s/__FILE__ << __LINE__/"here"/' "$from/mousemark/mousemark.cpp"; } > "$out/marks-$side.inc"
    done ;;
  sight)
    git -C "$ROOT" archive "$original:facet/src/plugins" colorblindnesscorrection | tar -x -C "$out/original"
    # An intensity that is no number went to the screen as it was.
    sed -i 's/std::clamp<float>(ColorBlindnessCorrectionSettings::intensity(), 0.0f, 1.0f)/(std::isnan(ColorBlindnessCorrectionSettings::intensity()) ? 1.0f : &)/' "$out/original/colorblindnesscorrection/colorblindnesscorrection.cpp"
    [[ $(grep -c 'isnan(ColorBlindness' "$out/original/colorblindnesscorrection/colorblindnesscorrection.cpp") == 2 ]] || die "the original is not what it was"
    for side in old new; do
      from="$ours/plugins"; [[ $side == new ]] || from="$out/original"
      { sed '1,/^{$/d; /^} .. namespace/,$d; /Q_OBJECT/d; s/^private\( Q_SLOTS\)\?:/public:/; s/^public Q_SLOTS:/public:/; s/ override;/;/' "$from/colorblindnesscorrection/colorblindnesscorrection.h"
        sed '1,/^namespace KWin/d; /^} .. namespace/,$d' "$from/colorblindnesscorrection/colorblindnesscorrection.cpp" | sed 1d; } > "$out/sight-$side.inc"
    done ;;
  notices)
    new="core/rect.cpp core/region.cpp"
    git -C "$ROOT" archive "$original:facet/src" plugins/slidingnotifications effect/springmotion.h effect/springmotion.cpp | tar -x -C "$out/original"
    # While a notification both slid and made way, only where each of the two takes it was painted again.
    sed -i '/^RectF NotificationAnimation::dirtyArea() const/,/^}/s/^    RectF dirtyArea;$/    if (slide \&\& displace) {\
        RectF area;\
        for (const QPointF \&way : {displace->position(), QPointF(displace->springX.anchor(), displace->springY.anchor())}) {\
            const RectF at = window->expandedGeometry().translated(-window->pos()).translated(way);\
            area |= at.translated(slide->offset()).united(at.translated(QPointF(slide->springX.anchor(), slide->springY.anchor())));\
        }\
        return area.intersected(slide->clipArea());\
    }\
&/' "$out/original/plugins/slidingnotifications/slidingnotifications.cpp"
    [[ $(grep -c 'if (slide && displace) {' "$out/original/plugins/slidingnotifications/slidingnotifications.cpp") == 1 ]] || die "the original is not what it was"
    { sed '1,/^{$/d; /^} .. namespace/,$d; s/class KWIN_EXPORT/class/' "$out/original/effect/springmotion.h"
      sed '1,/^{$/d; /^} .. namespace/,$d' "$out/original/effect/springmotion.cpp"; } > "$out/notices-spring.inc"
    for side in old new; do
      from="$ours/plugins"; [[ $side == new ]] || from="$out/original/plugins"
      { sed '1,/^{$/d; /Q_OBJECT/d; s/^private:/public:/; s/ override;/;/' "$from/slidingnotifications/slidingnotifications.h" | sed '$d'
        sed '1,/^{$/d' "$from/slidingnotifications/slidingnotifications.cpp" | sed '$d'; } > "$out/notices-$side.inc"
    done ;;
  *) die "nothing to compare for $name, only for: $pieces" ;;
esac
"$ROOT/tools/cargo.sh" build --release --offline --quiet --manifest-path facet/rust/Cargo.toml --package facet
"$ROOT/tools/ns.sh" bash -euc 'name="$1" old="$2" new="$3" here="$4" inside="$5" libs=""; shift 5; cd "/work/compare/$name"
  flags="-O2 -fPIC -I. -I/src/tests/facet -I/src/facet/src -I/src/facet/src/core -I/src/facet/rust/ffi/include $(pkg-config --cflags Qt6Gui Qt6Qml libdrm xkbcommon) $(printf -- "-I%s " /usr/include/qt6/Qt{Core,Gui}/6* /usr/include/qt6/QtGui/6*/QtGui)"
  jobs=() count=0
  start() {
    local compiler="g++ -std=c++23"; [[ ${*: -1} == *.c ]] && compiler=gcc
    count=$((count + 1)); $compiler $flags -o "part$count.o" -c "$@" & jobs+=($!)
  }
  eval "$inside"
  if [[ $name == tree ]]; then for side in old new; do /usr/lib/qt6/moc "tree-$side.h" -o "moc_tree-$side.cpp"; done; fi
  if [[ $name == gestures ]]; then
    /usr/lib/qt6/moc -DKWin=Original original/gestures.h -o original/moc_gestures.cpp
    /usr/lib/qt6/moc gestures.h -o moc_gestures.cpp
  fi
  [[ ! -f prepare.sh ]] || . ./prepare.sh
  for file in $old; do start -DKWin=Original "original/$file"; done
  for file in $new; do start "/src/facet/src/$file"; done
  for file in $here; do start "$file"; done
  start "/src/tests/facet/$name.cpp"
  for job in "${jobs[@]}"; do wait "$job"; done
  [[ ! -f prepare.sh ]] || finish
  g++ part*.o /work/target-facet/release/libfacet.a $(pkg-config --libs Qt6Gui Qt6Qml libxcvt xkbcommon) $libs -o compare
  QT_FORCE_STDERR_LOGGING=1 exec ./compare "$@"' compare "$name" "$old" "$new" "$here" "$inside" "$@"
