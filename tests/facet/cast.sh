# SPDX-FileCopyrightText: 2026 The Saphirre OS authors
# SPDX-License-Identifier: GPL-3.0-or-later
# Sourced by compare.sh. The whole file, with a made-up PipeWire and stand-ins for everything of KWin's around it.
mkdir -p "$out"/{cast,core,opengl,scene,utils,wayland,original/cast,original/utils}
git -C "$ROOT" show "$original:facet/src/utils/damagejournal.h" | sed 's|"core/|"original/core/|' > "$out/original/utils/damagejournal.h"
for file in compositor core/{drmdevice,gpumanager,graphicsbufferallocator,renderbackend,renderdevice} cursor kwinscreencast_logging main opengl/{eglcontext,eglnativefence,glframebuffer,glplatform,gltexture} \
  scene/workspacescene utils/vsyncsource wayland/screencast_v1 {,original/}cast/{pipewirecore,screencastbuffer}; do echo '#include "cast-world.h"' > "$out/$file.h"; done
printf '#include <QString>\ninline QString i18n(const char *text) { return QString::fromLatin1(text); }\n' > "$out/KLocalizedString"
for file in screencaststream screencastsource; do
  command cp -f "$ours/plugins/screencast/$file".{h,cpp} "$out/cast/"
  for kind in h cpp; do git -C "$ROOT" show "$original:facet/src/plugins/screencast/$file.$kind" | sed 's#"\(core/drm_formats\|utils/damagejournal\)#"original/\1#' > "$out/original/cast/$file.$kind"; done
done
# For all of these, see cast.cpp.
sed -i 's/^    spa_video_info_raw m_videoFormat;$/    spa_video_info_raw m_videoFormat = {};/' "$out/original/cast/screencaststream.h"
grep -q 'm_videoFormat = {}' "$out/original/cast/screencaststream.h" || die "the original is not what it was"
sed -i -e 's/^\( *const uint32_t valueCount = \)\(SPA_POD_CHOICE_N_VALUES(&modifierProperty->value)\);/        const bool isList = spa_pod_is_choice(\&modifierProperty->value);\n\1isList ? \2 : 1;/' \
  -e 's/^\( *const uint64_t \*values = (uint64_t \*)\)\(SPA_POD_CHOICE_VALUES(&modifierProperty->value)\);/\1(isList ? \2 : SPA_POD_BODY(\&modifierProperty->value));/' "$out/original/cast/screencaststream.cpp"
[[ $(grep -c 'isList' "$out/original/cast/screencaststream.cpp") == 3 ]] || die "the original is not what it was"
sed -i -e 's/^    spa_format_video_raw_parse(format, &m_videoFormat);$/    m_videoFormat = {}; \/\/ mended\n&/' \
  -e 's/^        return std::min((1000 \* \(.*num\)) \/ \(.*denom\), maxFramerate);$/        return std::clamp<uint64_t>(uint64_t(1000) * \1 \/ \2, 1, maxFramerate); \/\/ mended/' \
  -e 's/^\( *if (damagedRegion.rects().size() > \)videoDamageRegionCount - 1) {$/\1std::min<size_t>(videoDamageRegionCount - 1, vdMeta->size \/ sizeof(spa_meta_region))) { \/\/ mended/' \
  -e 's/^\( *\)m_source->setRenderCursor(\(m_source->includesCursor(.*)\));$/\1m_cursor.visible = \2; \/\/ mended\n\1m_source->setRenderCursor(m_cursor.visible);/' "$out/original/cast/screencaststream.cpp"
[[ $(grep -c '// mended$' "$out/original/cast/screencaststream.cpp") == 4 ]] || die "the original is not what it was"
sed -i 's/virtual Region render(QImage \*/virtual std::optional<Region> render(QImage */' "$out/original/cast/screencastsource.h"
sed -i 's/^\( *\)damage = \(m_source->render(memfd->view.image(), .*)\);$/\1if (const auto drawn = \2) { damage = *drawn; } else { effectiveContents = {}; }/' "$out/original/cast/screencaststream.cpp"
[[ $(cat "$out"/original/cast/screencast{source.h,stream.cpp} | grep -c 'std::optional<Region> render\|const auto drawn') == 2 ]] || die "the original is not what it was"
git -C "$ROOT" archive "$original:facet/src/plugins/screencast" regionscreencastsource.cpp screencastmanager.cpp | tar -x -C "$out/original/cast"
functions='/^Facet::CastBest bestScreens(/,/^}/p; /^static qreal devicePixelRatioForRegion(/,/^}/p; /^uint RegionScreenCastSource::refreshRate(/,/^}/p'
cat "$out"/original/cast/{regionscreencastsource,screencastmanager}.cpp | sed -n "$functions" > "$out/original/cast/area.inc"
sed -n "$functions" "$ours/plugins/screencast/regionscreencastsource.cpp" > "$out/cast/area.inc"
printf '#define AREA "area.inc"\n#define MAKE_SIDE makeBefore\n#include "cast-side.h"\n' > "$out/original/cast/side.cpp"
sed 's/makeBefore/makeAfter/' "$out/original/cast/side.cpp" > "$out/cast/side.cpp"
new="core/rect.cpp core/region.cpp core/drm_formats.cpp" old="$new"
for file in screencaststream screencastsource side moc_world; do old+=" cast/$file.cpp" here+=" cast/$file.cpp"; done
inside='
  flags+=" $(pkg-config --cflags libpipewire-0.3)"
  for side in "" original/; do
    moc() { /usr/lib/qt6/moc $([[ -z $side ]] || echo -DKWin=Original) "$@"; }
    moc /src/tests/facet/cast-world.h -o "${side}cast/moc_world.cpp"
    for file in screencaststream screencastsource; do moc "${side}cast/$file.h" -o "${side}cast/moc_$file.cpp"; done
  done
  eval "one_$(declare -f start)"
  start() { local own=; [[ ${*: -1} != original/* ]] || own=original/; one_start -I"${own}cast" "$@"; }'
