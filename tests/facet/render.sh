# SPDX-FileCopyrightText: 2026 The Saphirre OS authors
# SPDX-License-Identifier: GPL-3.0-or-later
# Sourced by compare.sh. The table of formats is whole, and the functions around it are cut out of both sides.
new="core/rect.cpp core/region.cpp core/drm_formats.cpp" old="$new"
sed -n '/^class KWIN_EXPORT AutoBrightnessCurve$/,/^};/p' "$ours/core/backendoutput.h" | sed 's/^private:/public:/' > "$out/types.inc"
sed -n '/^class KWIN_EXPORT OutputTransform/,/^};/p' "$out/original/core/output.h" > "$out/OutputTransform.h"
for side in original ours; do
  from="$out/original/core"; [[ $side == original ]] || from="$ours/core"
  part() { sed -n "/^$2.*[({]\$/,/^}\?};\?\$/p; /^$2.*)\( const\)\?\$/,/^}/p" "$from/$1.cpp"; }
  { part gpumanager 'QStringList GpuManager::splitPathList'
    part gpumanager 'RenderDevice \*GpuManager::findCompatibleRenderDevice'
    part renderdevice 'static QString prettify'
    sed -n '/^AutoBrightnessCurve::AutoBrightnessCurve()$/,/^}/p' "$from/backendoutput.cpp"
    part backendoutput 'static std::vector<Facet::CurvePoint> toRust'
    part backendoutput 'double AutoBrightnessCurve::sample'
    part backendoutput 'void AutoBrightnessCurve::adjust'
    part backendoutput 'QSize BackendOutput::orientateSize'
    part backendoutput 'static const std::array s_brokenDdcCi'
    part backendoutput 'bool BackendOutput::isDdcCiKnownBroken'
    part output 'QSize LogicalOutput::orientateSize'; } > "$out/$side.inc"
  sed -n '/^OutputTransform::Kind OutputTransform::kind/,/^LogicalOutput::LogicalOutput/{/^LogicalOutput/!p}' "$from/output.cpp" > "$out/$side-transform.inc"
done
