# Sourced from compare.sh. The same as wayland.sh with more protocols, and programs that ask for anything at random.
more="wayland/xdgtopleveldrag_v1 wayland/primaryselectionsource_v1 wayland/primaryselectionoffer_v1 wayland/primaryselectiondevice_v1 wayland/primaryselectiondevicemanager_v1
  wayland/datacontrolsource_v1 wayland/datacontroloffer_v1 wayland/datacontroldevice_v1 wayland/datacontroldevicemanager_v1 wayland/inputmethod_v1
  wayland/presentationtime wayland/linuxdmabufv1clientbuffer
  core/drm_formats core/output core/backendoutput core/outputbackend core/outputconfiguration utils/edid wayland/outputmanagement_v2 wayland/outputdevice_v2
  wayland/pointerconstraints_v1 wayland/layershell_v1
  core/inputdevice core/graphicsbufferview utils/memorymap wayland/tablet_v2 wayland/cursorshape_v1 wayland/pointerwarp_v1 wayland/keyboard_shortcuts_inhibit_v1 wayland/idleinhibit_v1 wayland/xdgactivation_v1
  wayland/shmclientbuffer wayland/singlepixelbuffer wayland/xdgdecoration_v1 wayland/xdgdialog_v1 wayland/xdgtoplevelicon_v1 wayland/xdgtopleveltag_v1 wayland/xdgforeign_v2 wayland/xdgsession_v1
  wayland/plasmawindowmanagement wayland/plasmavirtualdesktop wayland/server_decoration wayland/server_decoration_palette wayland/appmenu wayland/slide wayland/shadow_interface wayland/plasmashell wayland/screencast_v1
  wayland/output_interface wayland/xdgoutput_v1 wayland/output_order_v1 wayland/colormanagement_v1 wayland/colorrepresentation_v1 wayland/alphamodifier_v1 wayland/contenttype_v1 wayland/tearingcontrol_v1 wayland/fractionalscale_v1"
protocols="xdg-toplevel-drag-v1 primary-selection-unstable-v1 ext-data-control-v1 input-method-unstable-v1 text-input-unstable-v1 presentation-time linux-dmabuf-v1 kde-output-management-v2 kde-output-device-v2 pointer-constraints-unstable-v1 wlr-layer-shell-unstable-v1
  tablet-v2 cursor-shape-v1 pointer-warp-v1 keyboard-shortcuts-inhibit-unstable-v1 idle-inhibit-unstable-v1 xdg-activation-v1 single-pixel-buffer-v1 xdg-decoration-unstable-v1 xdg-dialog-v1
  xdg-toplevel-icon-v1 xdg-toplevel-tag-v1 xdg-foreign-unstable-v2 xdg-session-management-v1
  plasma-window-management org-kde-plasma-virtual-desktop server-decoration server-decoration-palette appmenu slide shadow plasma-shell zkde-screencast-unstable-v1
  xdg-output-unstable-v1 kde-output-order-v1 color-management-v1 color-representation-v1 alpha-modifier-v1 content-type-v1 tearing-control-v1 fractional-scale-v1"
libraries="KConfig KConfigCore KI18n KCoreAddons"
. "$ROOT/tests/facet/wayland.sh"
# CHECK=1 tests/facet/compare.sh requests stops where either side uses memory that isn't there any more.
[[ -z ${CHECK:-} ]] || echo 'flags+=" -g1 -fsanitize=address -fno-omit-frame-pointer" libs+=" -fsanitize=address"' >> "$out/prepare.sh"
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
# What else the original doesn't survive, see requests.cpp.
patch --quiet --strip 0 --directory "$out/original" < "$ROOT/tests/facet/requests.patch"
# Ours tells a window list only what its version of the protocol knows.
f="$out/original/wayland/plasmawindowmanagement.cpp"
sed -i -e 's/^\( *\)\(d->\)\?send_\(virtual_desktop_entered\|virtual_desktop_left\|pid_changed\|application_menu\|parent_window\)(resource->handle, .*;$/\1if (resource->version() >= ORG_KDE_PLASMA_WINDOW_\U\3\E_SINCE_VERSION) {\n&\n\1}/' \
  -e '/tellAll(\*d, 1, /{N;s/tellAll(\*d, 1,\(.*\n.*send_\)\(pid_changed\|virtual_desktop_entered\|virtual_desktop_left\)(/tellAll(*d, ORG_KDE_PLASMA_WINDOW_\U\2\E_SINCE_VERSION,\1\2(/}' "$f"
[[ $(grep -c "resource->version() >= ORG_KDE_PLASMA_WINDOW_\(VIRTUAL_DESKTOP_ENTERED\|VIRTUAL_DESKTOP_LEFT\|PID_CHANGED\|APPLICATION_MENU\|PARENT_WINDOW\)_SINCE\|tellAll(\*d, ORG_KDE_PLASMA_WINDOW_\(PID_CHANGED\|VIRTUAL_DESKTOP\)" "$f") -ge 9 ]] || { echo "the original's version checks did not go in"; exit 1; }
# These two call something of their own `version`, like half of what is in the headers.
for side in old new; do
  from="$ours"; [[ $side == new ]] || from="$out/original"
  for file in xdgdialog_v1 xdgtoplevelicon_v1; do
    sed -e "s/int version = 1;/int version_$file = 1;/; s/(\*display, version)/(*display, version_$file)/" -e 's#^\#include "\([a-z0-9_]*\.h\)"#\#include "wayland/\1"#' "$from/wayland/$file.cpp" > "$out/$side/wayland/$file.cpp"
  done
done
