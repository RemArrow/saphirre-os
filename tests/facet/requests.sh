# Sourced from compare.sh. The same as wayland.sh with more protocols, and programs that ask for anything at random.
more="wayland/xdgtopleveldrag_v1 wayland/primaryselectionsource_v1 wayland/primaryselectionoffer_v1 wayland/primaryselectiondevice_v1 wayland/primaryselectiondevicemanager_v1
  wayland/datacontrolsource_v1 wayland/datacontroloffer_v1 wayland/datacontroldevice_v1 wayland/datacontroldevicemanager_v1 wayland/inputmethod_v1
  wayland/presentationtime wayland/linuxdmabufv1clientbuffer
  core/drm_formats core/output core/backendoutput core/outputbackend core/outputconfiguration utils/edid wayland/outputmanagement_v2 wayland/outputdevice_v2
  wayland/pointerconstraints_v1 wayland/layershell_v1"
protocols="xdg-toplevel-drag-v1 primary-selection-unstable-v1 ext-data-control-v1 input-method-unstable-v1 text-input-unstable-v1 presentation-time linux-dmabuf-v1 kde-output-management-v2 kde-output-device-v2 pointer-constraints-unstable-v1 wlr-layer-shell-unstable-v1"
libraries="KConfig KConfigCore KI18n"
. "$ROOT/tests/facet/wayland.sh"
for side in old new; do mkdir -p "$out/$side/core"; command cp -f "$ROOT/tests/facet/requests-gpumanager.h" "$out/$side/core/gpumanager.h"; done
# These two bring the whole compositor with them.
for side in old new; do
  command cp -f "$ROOT/tests/facet/requests-main.h" "$out/$side/main.h"; echo '#include "main.h"' > "$out/$side/workspace.h"
done
# The original looks for what programs have let go of already, see requests.cpp.
sed -i -e 's/^    send_current_mode(outputResource->handle, modeResource->handle);/    if (modeResource) {\n&\n    }/' \
  -e 's/OutputDeviceModeV2InterfacePrivate::get(m_currentMode)->findResource(outputResource);/m_currentMode ? OutputDeviceModeV2InterfacePrivate::get(m_currentMode)->findResource(outputResource) : nullptr;/' "$out/original/wayland/outputdevice_v2.cpp"
sed -i -e 's/^    void kde_output_device_v2_release(Resource \*resource) override;$/    void kde_output_device_v2_destroy_resource(Resource *resource) override;\n&/' \
  -e 's/^void OutputDeviceV2InterfacePrivate::kde_output_device_v2_release(/void OutputDeviceV2InterfacePrivate::kde_output_device_v2_destroy_resource(Resource *resource)\n{\n    for (const auto \&mode : m_modes) {\n        if (const auto it = OutputDeviceModeV2InterfacePrivate::get(mode.get())->findResource(resource)) {\n            static_cast<OutputDeviceModeV2InterfacePrivate::ModeResource *>(it)->output = nullptr;\n        }\n    }\n}\n\n&/' "$out/original/wayland/outputdevice_v2.cpp"
sed -i -e 's/^    delete d->popup;$/&\n    const auto others = children();\n    qDeleteAll(others);/' -e 's/^    surfacePrivate->\(toplevel\|popup\) = this;$/&\n    setParent(xdgSurface);/' "$out/original/wayland/xdgshell.cpp"
sed -i '/^uint32_t CvtModeline::refreshRate() const/{n;s/$/\n    if (!htotal || !vtotal) {\n        return 0;\n    }/}' "$out/original/core/output.cpp"
# Ours gives a screen no more than all of its brightness, colour, dimming and sharpness, whatever a program asks for.
sed -i "s#= \\(gamut_wideness\\|brightness\\|multiplier\\|sharpness\\) / 10'000.0;#= std::min(\\1 / 10'000.0, 1.0);#" "$out/original/wayland/outputmanagement_v2.cpp"
[ "$(grep -c "std::min(.* / 10'000.0, 1.0)" "$out/original/wayland/outputmanagement_v2.cpp")" = 4 ] || { echo "the original's four limits did not go in"; exit 1; }
