# SPDX-FileCopyrightText: 2026 The Saphirre OS authors
# SPDX-License-Identifier: GPL-3.0-or-later
# Sourced by compare.sh. Whole pages of System Settings run here, once as they were in KWin and once as they are now, with
# KDE's real libraries, in a home folder that is made up. Each piece says which files take part, what gets the texts, and
# what is wrong with the original. Then $name-side.h goes through a page, in both namespaces.
domain= defines= sources= headers= settings= data= classes= folder= forms= sources_old= sources_new=
command mkdir -p "$out/stubs"
case $name in
  rulepage)
    domain=kcm_kwinrules defines="-DKCMRULES -DKWIN_BUILD_ACTIVITIES=1 -DKWIN_BUILD_X11=1"
    sources="rules.cpp rulebooksettings.cpp virtualdesktopsdbustypes.cpp kcms/rules/optionsmodel.cpp kcms/rules/ruleitem.cpp kcms/rules/rulesmodel.cpp kcms/rules/rulebookmodel.cpp kcms/rules/kcmrules.cpp"
    headers="rules.h rulebooksettings.h virtualdesktopsdbustypes.h activities.h rulesettings.kcfg rulesettings.kcfgc rulebooksettingsbase.kcfg rulebooksettingsbase.kcfgc kcms/rules"
    settings="rulesettings rulebooksettingsbase"
    # Of these the page needs only a few types.
    for file in input wayland_server workspace xdgactivationv1; do : > "$out/stubs/$file.h"; done
    { printf '#pragma once\n#include "utils/common.h"\nnamespace KWin {\n'; sed -n '/^enum PlacementPolicy/,/^};/p; /^enum class FocusStealingPreventionLevel/,/^};/p' "$ours/options.h"; echo '}'; } > "$out/stubs/options.h" ;;
  framepage)
    domain=kcm_kwindecoration
    folder=kcms/decoration
    sources="$folder/decorationmodel.cpp $folder/kcm.cpp $folder/declarative-plugin/buttonsmodel.cpp" sources_old=$folder/utils.cpp
    settings=kwindecorationsettings data=KWinDecorationData:KWinDecorationSettings
    # These are in no namespace of KWin's.
    classes="KCMKWinDecoration KWinDecorationSettings KWinDecorationData DecorationsModel ButtonsModel Utils" ;;
  switchpage)
    domain=kcm_kwintabbox folder=kcms/tabbox forms=main:KWinTabBoxConfigForm settings="kwintabboxsettings kwinswitcheffectsettings"
    sources="$folder/kwintabboxconfigform.cpp $folder/kwintabboxdata.cpp $folder/shortcutsettings.cpp" sources_old=tabbox/tabboxconfig.cpp headers=tabbox/tabboxconfig.h
    classes="KWinTabBoxConfigForm ShortcutItem" ;;
  effectpage)
    domain=kcmkwincommon folder=kcms/common
    sources="$folder/effectsmodel.cpp kcms/desktop/animationsmodel.cpp" headers=kcms/desktop/animationsmodel.h
    echo '#include "effectpage-bus.h"' > "$out/stubs/kwin_effects_interface.h" ;;
  edgepage|touchpage)
    domain=kcmkwinscreenedges folder=kcms/screenedges
    sources="$folder/kwinscreenedge.cpp $folder/monitor.cpp $folder/screenpreviewwidget.cpp" sources_new=$folder/edgespage.cpp
    if [[ $name == edgepage ]]; then
      sources+=" $folder/kwinscreenedgeconfigform.cpp $folder/main.cpp" forms="main:KWinScreenEdgesConfigUI" data=KWinScreenEdgeData:KWinScreenEdgeSettings:KWin
      settings="kwinscreenedgesettings kwinscreenedgeeffectsettings kwinscreenedgescriptsettings"
    else
      sources+=" $folder/kwintouchscreenedgeconfigform.cpp $folder/touch.cpp" forms="touch:KWinTouchScreenConfigUi" data=KWinTouchScreenData:KWinTouchScreenSettings:KWin
      settings="kwintouchscreensettings kwintouchscreenedgeeffectsettings kwintouchscreenscriptsettings"
      echo 'namespace KWin { class KWinTouchScreenModuleData {}; }' > "$out/stubs/kwintouchscreenmoduledata.h"
    fi
    classes="${forms#*:} OrgKdeKwinEffectsInterface ScreenPreviewWidget" ;;
esac
for side in old new; do
  command mkdir -p "$out/$side"
  own=sources_$side own="$sources ${!own}"
  if [[ $side == new ]]; then tar -C "$ours" -c $own $headers $folder | tar -x -C "$out/$side"; else git -C "$ROOT" archive "$original:facet/src" $own $headers $folder | tar -x -C "$out/$side"; fi
  # A page is a plugin, but here it's simply there.
  for file in $own; do sed -i 's/^K_PLUGIN_.*[;)]$//; s/^#include ".*\.moc"$//' "$out/$side/$file"; done
  { [[ $side == new ]] || echo '#define KWin Original'
    echo '#include "pages-start.h"'
    printf '#include "%s"\n' $own "$name-side.h"; } > "$out/side-$side.cpp"
done
mended() { [[ $(grep -c "$2" "$out/old/$1") == "$3" ]] || die "the original is not what it was"; }
# What is wrong with the original is at the top of each comparison.
case $name in
  rulepage)
    sed -i '/^void RulesModel::setSettings(/,/^}/{/^    if (m_settings == settings) {/,/^    }/d}' "$out/old/kcms/rules/rulesmodel.cpp"
    sed -i 's/^    RuleSettings \*m_settings;/    RuleSettings *m_settings = nullptr;/' "$out/old/kcms/rules/rulesmodel.h"
    sed -i 's/index > m_ruleBookModel->rowCount()/index >= m_ruleBookModel->rowCount()/' "$out/old/kcms/rules/kcmrules.cpp"
    mended kcms/rules/rulesmodel.cpp 'm_settings == settings' 0
    mended kcms/rules/kcmrules.cpp 'index >= m_ruleBookModel->rowCount()) {' 5 ;;
  effectpage)
    command rm -f "$out"/{old,new}/$folder/genericscriptedconfig.* # another page
    sed -i -e 's/^        updateEffectStatus(index, enabled ? Status::Enabled : Status::Disabled);$/        if (static_cast<bool>(effect.status) != enabled) {\n    &\n        }/' \
      -e 's/^    } else if (static_cast<bool>(effect.status) != effect.enabledByDefault) {$/    } else if (!effect.enabledByDefaultFunction \&\& static_cast<bool>(effect.status) != effect.enabledByDefault) {/' \
      -e '/^    if (effect.enabledByDefaultFunction && effect.status != Status::EnabledUndeterminded) {$/{s/effect.status != Status::EnabledUndeterminded/!kwinConfig.hasDefault(enabledKey)/;n;s/false/effect.status == Status::EnabledUndeterminded/}' \
      -e 's/^    if (effect.status == Status::Enabled && !enabledByDefault) {$/    if (effect.status != Status::Disabled \&\& !enabledByDefault) {/' "$out/old/$folder/effectsmodel.cpp"
    mended $folder/effectsmodel.cpp 'bool>(effect.status) != enabled) {\|(!effect.enabledByDefaultFunction &&\|enabledByDefaultFunction && !kwinConfig\|return effect.status == Status::EnabledUnd\|!= Status::Disabled && !enabled' 5 ;;
  framepage)
    # KDecoration's own header says the same, and here everything is in one file.
    sed -i '/^Q_DECLARE_METATYPE(KDecoration3::BorderSize)$/d' "$out/old/$folder/kcm.cpp"
    mended $folder/kcm.cpp Q_DECLARE_METATYPE 0 ;;
  edgepage|touchpage)
    sed -i 's/^    if (ELECTRIC_COUNT == border || ElectricNone == border) {/    if (border < 0 || border >= ELECTRIC_COUNT) {/' "$out/old/$folder/kwinscreenedge.cpp"
    mended $folder/kwinscreenedge.cpp 'if (border < 0 || border >= ELECTRIC_COUNT)' 2
    # Only edges that somebody has changed come into a list and go from it.
    sed -i 's/monitorCheckEffectHasEdge(int index) const;/monitorCheckEffectHasEdge(int index, const QList<int> \&before) const;/' "$out/old/$folder/kwinscreenedge.h"
    sed -i -e '/^QList<int> KWinScreenEdge::monitorCheckEffectHasEdge(int index) const$/,/^}$/d' "$out/old/$folder/kwinscreenedge.cpp"
    cat >> "$out/old/$folder/kwinscreenedge.cpp" <<'C'
QList<int> KWin::KWinScreenEdge::monitorCheckEffectHasEdge(int index, const QList<int> &before) const
{
    QList<int> list = before;
    for (int border = 0; border < ELECTRIC_COUNT; ++border) {
        const int now = selectedEdgeItem(ElectricBorder(border));
        if (now == m_reference.value(ElectricBorder(border))) {
            continue;
        }
        if (now != index) {
            list.removeAll(border);
        } else if (!list.contains(border)) {
            list.append(border);
        }
    }
    if (list != before) {
        list.removeIf([](int border) { return border == ELECTRIC_COUNT || border == ElectricNone; });
        if (list.isEmpty()) {
            list.append(ElectricNone);
        }
    }
    return list;
}
C
    file=$folder/main.cpp; [[ $name == edgepage ]] || file=$folder/touch.cpp
    sed -i 's/^\( *\)\(.*->\)set\(\w*\)(m_form->monitorCheckEffectHasEdge(\(\w*\)));$/\1\2set\3(m_form->monitorCheckEffectHasEdge(\4, \2\l\3()));/' "$out/old/$file"
    mended $folder/kwinscreenedge.h 'HasEdge(int index, const' 1
    mended $file 'HasEdge(\w*, .*Activate\w*()));$' 9 ;;
esac
echo "domain=$domain defines='$defines' settings='$settings' data=$data classes='$classes' folder=$folder forms='$forms'" > "$out/prepare.sh"
cat >> "$out/prepare.sh" <<'P'
export QT_QPA_PLATFORM=offscreen
flags+=" $defines -DTRANSLATION_DOMAIN=\"$domain\" -I/usr/include/PlasmaActivities -I/usr/include/KDecoration3 $(printf -- '-I%s ' /usr/include/KF6 /usr/include/KF6/*/ /usr/include/qt6/*/)"
libs="-lKF6KCMUtils -lKF6XmlGui -lKF6GlobalAccel -lKF6KCMUtilsQuick -lKF6KCMUtilsCore -lKF6ColorScheme -lKF6I18n -lKF6ConfigGui -lKF6ConfigCore -lKF6CoreAddons -lKF6WindowSystem -lPlasmaActivities -lkdecorations3 -lKF6Svg -lKF6Package -lQt6Quick -lQt6DBus -lQt6Widgets $libs"
# As kcmutils_generate_module_data() does it: DATA:SETTINGS and a folder
module_data() {
  local name class space
  local open="{" close="}"
  IFS=: read -r name class space <<< "$1"
  cat > "$2/${name,,}.h" <<EOF
#pragma once
#include "${class,,}.h"
#include <kcmoduledata.h>
${space:+namespace $space $open}
class $name : public KCModuleData
{
    Q_OBJECT
public:
    explicit $name(QObject *parent = nullptr) : KCModuleData(parent), m_settings(new $class(this)) { autoRegisterSkeletons(); }
    $class *settings() const { return m_settings; }
    $class *m_settings;
};
${space:+$close}
EOF
  echo "#include \"moc_${name,,}.cpp\"" >> "side-${2%%/*}.cpp"
}
for side in old new; do
  mkdir -p $side/made
  [[ -z $data ]] || module_data $data $side/made
  own=; [[ $side == new ]] || own="-DKWin=Original $(for class in $classes; do echo "-D$class=Original$class"; done)"
  for file in $settings; do
    from=$(find $side -name "$file.kcfg")
    [[ -n $from ]] || continue
    /usr/lib/kf6/kconfig_compiler_kf6 -d $side/made "$from" "${from}c"
    echo "#include \"$file.cpp\"" >> side-$side.cpp
  done
  for form in $forms; do /usr/lib/qt6/uic "$side/$folder/${form%:*}.ui" -o "$side/made/ui_${form%:*}.h"; done
  if [[ $folder == kcms/screenedges ]]; then
    /usr/lib/qt6/bin/qdbusxml2cpp -p $side/made/kwin_effects_interface /src/facet/src/org.kde.kwin.Effects.xml
    /usr/lib/qt6/moc ${own#-DKWin=Original} $side/made/kwin_effects_interface.h -o $side/made/moc_kwin_effects_interface.cpp
    printf '#include "%s"\n' {,moc_}kwin_effects_interface.cpp >> side-$side.cpp
  fi
  for header in $(grep -rl Q_OBJECT $side --include=*.h); do
    /usr/lib/qt6/moc $own $defines -I$side -I$side/made -I./stubs "$header" -o "$side/made/moc_$(basename "$header" .h).cpp"
  done
  # These come before everything else: the comparison and the page can have files of the same name.
  all=$flags flags="-I$side -I$side/made ${folder:+-I$side/$folder} -I./stubs $flags"
  start ${own#-DKWin=Original} side-$side.cpp
  flags=$all
done
finish() { :; }
P
