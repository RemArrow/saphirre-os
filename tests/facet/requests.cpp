// Random programs ask the compositor for things, as it was in KWin and as it is now next to each other: what they are
// answered, in which order, for which mistakes they are ended and with which words, which signals the rest of the
// compositor gets, and what it could look at afterwards. Both are whole files, with the real libwayland around them, see
// requests.sh. The programs know every request from the protocols themselves, so none is left out: `choices` only makes
// numbers more likely that mean something.
//
// Ours differs on purpose where the original uses memory that is gone or what it does is undefined:
// - A source that is in the clipboard while somebody drags it, and is replaced in the clipboard, was forgotten when it went
//   away, and the drag went on with it. Any program could end the desktop like that. Both watch it here, see wayland.sh.
// - A picture of a negative size from the graphics card: ours says that it didn't work without asking the driver.
// - A program that lets go of the mode that a screen has, or a screen without a mode: the original looked for it anyway and
//   ended the desktop. Both say nothing about it here, see requests.sh.
// - A program that releases a screen: the original still knew its modes by where that screen's object was. If the next
//   program's object came to lie there, that one was told about a mode of the first one, and was ended for it. Neither does
//   it here, see requests.sh.
// - A mode of a program's own without a length: the original divides by zero as soon as it's asked for, so any program could
//   end the desktop. Ours takes the refresh rate as 0 and refuses the mode. Both do so here, see requests.sh.
// - An xdg_surface that a program makes two windows of: the original forgets the first one, which writes to where the
//   xdg_surface was if that goes first. All of them go with it now, here in both, see requests.sh.
// - An unknown rule for turning the screen: ours ignores it like the other unknown numbers. Later the original does something
//   undefined with it.
// - A color profile that is no file but for example a pipe: the original waits for its other end, and the whole desktop with
//   it. Ours refuses it.
// - Requests for a panel whose surface is gone: the original writes to where that was. Ours ignores them. Random programs
//   leave them out, and those for windows without a surface too, see wayland.cpp.
// - An input method that names an unknown direction of the text: ours ignores it.
// The third pass found these. In both here, see requests.patch and wayland.sh:
// - A picture in shared memory whose lines are shorter than its pixels: looking at it never ended for the original, and what
//   it looked at went away. Both refuse such a picture.
// - What a program asks for in the name of a seat, with an xdg_activation_token that outlives it: the original looked at where
//   the seat was.
// - A window that gets another name in a session that is gone or was taken over: the original looked into a session that
//   wasn't there.
// - A small window above the others (xx_pip_v1) that goes before its xdg_surface: the original wrote what the program said
//   about that one to where the window was.
// - Windows and decorations of surfaces that are gone: the original kept shortcut inhibitors, server side decorations and
//   their colors by where the surface was. The next surface there had them too, or couldn't get its own. The same with the child of a window
//   from another program (xdg_foreign), and with the window that a dialog or a decoration belongs to.
// - A program that ends the xdg_surface before the window or popup in it, and then names that one (for an icon, a tag, a
//   session or a panel): the original looked into nothing, which ended the desktop. Both do nothing.
// - A virtual screen without a size for a recording: the original makes one. Both say that it didn't work.
// - Colors whose brightest point is no brighter than their darkest, or no white: the protocol forbids it, but the original only
//   noticed if it was darker. How bright something is was no number then, and that is what the screen was told.
// - Numbers of the clipboard from the future: a program could keep everybody else from copying anything. They count as the
//   newest one that there is.
// - A program without the keyboard that says what is written in the older text fields (zwp_text_input_v2), what kind of field
//   it is, or closes the keyboard on the screen while somebody writes in another program. Both ignore it.
// - A mode for a screen with numbers that don't fit into 16 bits: the original cut them off and used another mode. Both leave
//   it out.
// - Slides without a direction: the original uses what nobody ever wrote there.
// - Where a window of the desktop shell wants to be (org_kde_plasma_surface), or the number of a window from Xwayland, after its
//   surface is gone: the original wrote to where that was, and the desktop could end much later. Both ignore it. The same
//   with where a small window above the others (xx_pip_v1) comes from.
// - A program that lets go of a screen and keeps its xdg_output: the original looked for the screen when the program's scale
//   changed.
// - A window that the panel sends to a screen that is just gone: the original passed on a null pointer. Both do nothing.
// - A window, panel or the like that goes while what was committed for it waits with a surface further up (a surface in a
//   surface in a surface): the original only forgot it where its own surface waited, and used where it had been when the
//   outermost one committed. It is forgotten everywhere now, here in both, see waitsFurtherUp().
// - Several windows on one xdg_surface that each get another geometry with the same commit: the original applied them in the
//   order of their addresses, so which one stayed was chance. Both apply what was made last first, as the original does with
//   two, see surface_p.h.
// Not in both, or not seen here:
// - An icon for a window with the scale 0: the original divides by it.
// - A pool of shared memory that grows beyond the end of a sealed file: the original only watched for such errors if the file
//   could shrink, and ended the desktop. Here it always watches, since the comparison has no config-kwin.h.
// - A program that asks for the icon of a window and doesn't read it: that kept one of the threads that everybody shares
//   waiting for good.
// - A color profile that is of no use: the original kept its file open. After a thousand of them the desktop has no more.
// - Leases of a screen that outlive its graphics card: the original told a list that was gone.
// - Programs in a sandbox see neither kde_output_management_v2 nor org_kde_kwin_dpms_manager any more, see start.cpp.
// Where both do the same here, the original was changed too, so that random programs can ask for it. The other six are in
// onlyOurs().
#include <QLoggingCategory>
#include <QtGui>
#include <QtCore/private/qobject_p.h>
#include <wayland-server-core.h>
#include "compare.h"
#include "requests.h"

#include <algorithm>
#include <climits>
#include <cstring>
#include <functional>
#include <map>
#include <span>
#include <string_view>
#include <unordered_map>

Side *current = nullptr;
Q_LOGGING_CATEGORY(KWIN_CORE, "kwin_core", QtCriticalMsg)
extern "C" [[noreturn]] void missing()
{
    fprintf(stderr, "something was called that isn't part of the comparison, see requests.sh\n");
    abort();
}

// Names that nobody can guess, except here.
QUuid QUuid::createUuid() { return QUuid(current ? ++current->uuids : 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0); }

// With CHECK=1, see requests.sh. Reading a file that got shorter is one of the things that are tried.
extern "C" const char *__asan_default_options() { return "detect_leaks=0:handle_sigbus=0"; }

static std::unique_ptr<Side> sides[2];
static bool chance(double percent) { return roll(0., 100.) < percent; }
static int64_t oneOf(std::initializer_list<int64_t> values) { return values.begin()[roll(values.size())]; }

// Numbers that are at the edge of something.
static int64_t anything()
{
    return chance(50) ? oneOf({0, 1, 2, 3, 4, 5, 7, 8, 15, 16, 255, 256, 65535, 65536, INT_MAX, INT_MIN, INT_MIN + 1, -1, -2, 0x40000000}) : int32_t(dice());
}
// The number of the last thing that happened, or close to it.
static int64_t serial() { return chance(99.8) ? sides[0]->serial() - roll(4) + roll(2) : anything(); }
static int64_t place() { return chance(97) ? roll(300) - 50 : anything(); }
static int64_t small() { return chance(97) ? roll(6) : anything(); }
// Red, green, blue and white of a screen, each with x and y, as far off as a program may be. Zeros are common too.
template<int Number>
static uint32_t corner()
{
    static constexpr int places[] = {680000, 320000, 265000, 690000, 150000, 60000, 312700, 329000};
    return chance(96) ? places[Number] + roll(40000) - 20000 : chance(80) ? 0 : anything();
}
static uint32_t nits() { return chance(90) ? roll(1200) : chance(50) ? roll(3) : anything(); }
static int64_t length() { return chance(97) ? 1 + roll(300) : anything(); }
static int64_t fixed(double value) { return std::lround(value * 256); }

using Choice = std::function<int64_t()>;
// What goes into a request: the names of the object and of the request, and which of its values it is.
static const std::map<std::string, Choice> choices{
    {"wl_data_source.set_actions 0", [] { return chance(98) ? roll(8) : anything(); }},
    {"wl_data_offer.set_actions 0", [] { return chance(99) ? roll(8) : anything(); }},
    {"wl_data_offer.set_actions 1", [] { return chance(99) ? oneOf({0, 1, 2, 4}) : anything(); }},
    {"zwp_text_input_v2.set_content_type 0", [] { return chance(80) ? roll(0x400) : anything(); }},
    {"zwp_text_input_v2.set_content_type 1", [] { return chance(95) ? roll(15) : anything(); }},
    {"zwp_text_input_v3.set_content_type 0", [] { return chance(80) ? roll(0x2000) : anything(); }},
    {"zwp_text_input_v3.set_content_type 1", [] { return chance(95) ? roll(16) : anything(); }},
    {"zwp_text_input_v2.set_surrounding_text 1", [] { return chance(80) ? roll(12) : anything(); }},
    {"zwp_text_input_v2.set_surrounding_text 2", [] { return chance(80) ? roll(12) : anything(); }},
    {"zwp_text_input_v3.set_surrounding_text 1", [] { return chance(80) ? roll(12) : anything(); }},
    {"zwp_text_input_v3.set_surrounding_text 2", [] { return chance(80) ? roll(12) : anything(); }},
    // Another direction is undefined in the original.
    {"zwp_input_method_context_v1.text_direction 1", [] { return roll(3); }},
    {"zwp_input_method_context_v1.key 3", [] { return chance(95) ? roll(4) : anything(); }},
    {"zwp_input_method_context_v1.keysym 3", [] { return chance(95) ? roll(4) : anything(); }},
    {"zwp_pointer_constraints_v1.lock_pointer 4", [] { return chance(97) ? 1 + roll(2) : anything(); }},
    {"zwp_pointer_constraints_v1.confine_pointer 4", [] { return chance(97) ? 1 + roll(2) : anything(); }},
    {"wl_region.add 0", place}, {"wl_region.add 1", place}, {"wl_region.add 2", length}, {"wl_region.add 3", length},
    {"wl_region.subtract 0", place}, {"wl_region.subtract 1", place}, {"wl_region.subtract 2", length}, {"wl_region.subtract 3", length},
    {"zwlr_layer_shell_v1.get_layer_surface 3", [] { return chance(97) ? roll(4) : anything(); }},
    {"zwlr_layer_surface_v1.set_layer 0", [] { return chance(97) ? roll(4) : anything(); }},
    {"zwlr_layer_surface_v1.set_size 0", [] { return chance(20) ? 0 : length(); }},
    {"zwlr_layer_surface_v1.set_size 1", [] { return chance(20) ? 0 : length(); }},
    {"zwlr_layer_surface_v1.set_anchor 0", [] { return chance(97) ? oneOf({15, 7, 13, 11, 14, roll(16)}) : anything(); }},
    {"zwlr_layer_surface_v1.set_exclusive_edge 0", [] { return chance(97) ? oneOf({0, 1, 2, 4, 8}) : anything(); }},
    {"zwlr_layer_surface_v1.set_exclusive_zone 0", [] { return chance(80) ? roll(100) - 10 : anything(); }},
    {"zwlr_layer_surface_v1.set_margin 0", place}, {"zwlr_layer_surface_v1.set_margin 1", place}, {"zwlr_layer_surface_v1.set_margin 2", place}, {"zwlr_layer_surface_v1.set_margin 3", place},
    {"zwlr_layer_surface_v1.set_keyboard_interactivity 0", [] { return chance(80) ? roll(3) : anything(); }},
    {"zwlr_layer_surface_v1.ack_configure 0", serial},
    {"xdg_positioner.set_size 0", length}, {"xdg_positioner.set_size 1", length},
    {"xdg_positioner.set_anchor_rect 0", place}, {"xdg_positioner.set_anchor_rect 1", place}, {"xdg_positioner.set_anchor_rect 2", length}, {"xdg_positioner.set_anchor_rect 3", length},
    {"xdg_positioner.set_anchor 0", [] { return roll(9); }}, {"xdg_positioner.set_gravity 0", [] { return roll(9); }}, {"xdg_positioner.set_constraint_adjustment 0", [] { return roll(64); }},
    {"xdg_surface.ack_configure 0", serial},
    {"xdg_surface.set_window_geometry 2", length}, {"xdg_surface.set_window_geometry 3", length},
    {"kde_output_configuration_v2.enable 1", [] { return chance(95) ? chance(80) : anything(); }},
    {"kde_output_configuration_v2.transform 1", [] { return chance(90) ? roll(9) : anything(); }},
    {"kde_output_configuration_v2.position 1", [] { return chance(90) ? roll(3000) : oneOf({-1, 1000000, 1000001, -1000000, -1000001, INT_MIN, INT_MAX}); }},
    {"kde_output_configuration_v2.position 2", [] { return chance(90) ? roll(3000) : oneOf({-1, 1000000, 1000001, -1000000, -1000001, INT_MIN, INT_MAX}); }},
    {"kde_output_configuration_v2.scale 1", [] { return chance(90) ? fixed(roll(-0.2, 4.)) : anything(); }},
    {"kde_output_configuration_v2.overscan 1", [] { return chance(90) ? roll(104) : anything(); }},
    {"kde_output_configuration_v2.set_vrr_policy 1", [] { return chance(90) ? roll(4) : anything(); }},
    {"kde_output_configuration_v2.set_rgb_range 1", [] { return chance(90) ? roll(4) : anything(); }},
    // Others are undefined in the original as soon as somebody turns the screen.
    {"kde_output_configuration_v2.set_auto_rotate_policy 1", [] { return roll(3); }},
    {"kde_output_configuration_v2.set_brightness_overrides 1", [] { return chance(95) ? oneOf({-1, 50, 51, 400, 10000}) : chance(50) ? oneOf({49, 0, -2}) : anything(); }},
    {"kde_output_configuration_v2.set_brightness_overrides 2", [] { return chance(95) ? oneOf({-1, 50, 51, 400, 10000}) : chance(50) ? oneOf({49, 0, -2}) : anything(); }},
    {"kde_output_configuration_v2.set_color_profile_source 1", [] { return chance(90) ? roll(4) : anything(); }},
    {"kde_output_configuration_v2.set_hdr_color_profile_source 1", [] { return chance(90) ? roll(4) : anything(); }},
    {"kde_output_configuration_v2.set_color_power_tradeoff 1", [] { return chance(90) ? roll(3) : anything(); }},
    {"kde_output_configuration_v2.set_edr_policy 1", [] { return chance(90) ? roll(3) : anything(); }},
    {"kde_output_configuration_v2.set_abm_level 1", [] { return chance(95) ? roll(5) : anything(); }},
    {"kde_mode_list_v2.set_resolution 0", [] { return chance(97) ? 640 + roll(2000) : anything(); }},
    {"kde_mode_list_v2.set_resolution 1", [] { return chance(97) ? 480 + roll(2000) : anything(); }},
    {"kde_mode_list_v2.set_refresh_rate 0", [] { return chance(97) ? 24000 + roll(200000) : anything(); }},
    {"zwp_linux_buffer_params_v1.add 1", [] { return chance(97) ? oneOf({0, 0, 0, 0, 0, 1, 1, 2, 3}) : anything(); }},
    {"zwp_linux_buffer_params_v1.add 2", [] { return chance(60) ? 0 : chance(95) ? roll(10000) : chance(50) ? oneOf({99999, 100000, 100001}) : anything(); }},
    {"zwp_linux_buffer_params_v1.add 3", [] { return chance(95) ? roll(300) : chance(50) ? oneOf({99999, 100000, 100001}) : anything(); }},
    {"zwp_linux_buffer_params_v1.add 4", [] { return chance(97) ? 0 : anything(); }},
    {"zwp_linux_buffer_params_v1.add 5", [] { return chance(97) ? 0 : anything(); }},
    // The original asks the driver for pictures of a negative size, see onlyOurs().
    {"zwp_linux_buffer_params_v1.create 0", [] { return chance(97) ? 1 + roll(300) : anything() & INT_MAX; }},
    {"zwp_linux_buffer_params_v1.create 1", [] { return chance(97) ? 1 + roll(300) : anything() & INT_MAX; }},
    {"zwp_linux_buffer_params_v1.create 2", [] { return oneOf({0x34325258, 0x34325241, 0x3231564e, 0}); }},
    {"zwp_linux_buffer_params_v1.create 3", [] { return chance(97) ? 0 : anything(); }},
    {"zwp_linux_buffer_params_v1.create_immed 1", [] { return chance(97) ? 1 + roll(300) : anything() & INT_MAX; }},
    {"zwp_linux_buffer_params_v1.create_immed 2", [] { return chance(97) ? 1 + roll(300) : anything() & INT_MAX; }},
    {"zwp_linux_buffer_params_v1.create_immed 3", [] { return oneOf({0x34325258, 0x34325241, 0x3231564e, 0}); }},
    {"zwp_linux_buffer_params_v1.create_immed 4", [] { return chance(97) ? 0 : anything(); }},
    {"wp_viewport.set_source 0", [] { return chance(97) ? fixed(chance(20) ? -1 : roll(0., 30.)) : anything(); }},
    {"wp_viewport.set_source 1", [] { return chance(97) ? fixed(chance(20) ? -1 : roll(0., 30.)) : anything(); }},
    {"wp_viewport.set_source 2", [] { return chance(97) ? fixed(chance(20) ? -1 : roll(1., 30.)) : anything(); }},
    {"wp_viewport.set_source 3", [] { return chance(97) ? fixed(chance(20) ? -1 : roll(1., 30.)) : anything(); }},
    {"wp_viewport.set_destination 0", [] { return chance(97) ? chance(20) ? -1 : 1 + roll(300) : anything(); }},
    {"wp_viewport.set_destination 1", [] { return chance(97) ? chance(20) ? -1 : 1 + roll(300) : anything(); }},
    {"wl_surface.set_buffer_scale 0", [] { return chance(99) ? 1 + roll(3) : anything(); }},
    {"wl_surface.set_buffer_transform 0", [] { return chance(99) ? roll(8) : anything(); }},
    {"wl_subsurface.set_position 0", place}, {"wl_subsurface.set_position 1", place},
    {"wl_pointer.set_cursor 0", serial}, {"wl_pointer.set_cursor 2", place}, {"wl_pointer.set_cursor 3", place},
    {"zwp_tablet_tool_v2.set_cursor 0", serial}, {"zwp_tablet_tool_v2.set_cursor 2", place}, {"zwp_tablet_tool_v2.set_cursor 3", place},
    {"wp_cursor_shape_device_v1.set_shape 0", serial}, {"wp_cursor_shape_device_v1.set_shape 1", [] { return chance(97) ? roll(38) : anything(); }},
    {"wp_pointer_warp_v1.warp_pointer 4", serial},
    {"xdg_activation_token_v1.set_serial 0", serial},
    {"wl_shm.create_pool 2", [] { return chance(97) ? oneOf({4096, 8192, 60000, 100000, 100000, 200000}) : anything(); }},
    {"wl_shm_pool.resize 0", [] { return chance(97) ? oneOf({8192, 60000, 100000, 200000, 300000}) : anything(); }},
    {"wl_shm_pool.create_buffer 1", [] { return chance(97) ? oneOf({0, 0, 1, 4, 4096, 50000, 90000}) : anything(); }},
    {"wl_shm_pool.create_buffer 2", [] { return chance(98) ? oneOf({1, 16, 32, 48, 1 + roll(70)}) : anything(); }},
    {"wl_shm_pool.create_buffer 3", [] { return chance(98) ? oneOf({1, 16, 32, 48, 1 + roll(70)}) : anything(); }},
    {"wl_shm_pool.create_buffer 4", [] { return chance(95) ? 24 * (1 + roll(24)) : chance(80) ? roll(300) : anything(); }},
    {"wl_shm_pool.create_buffer 5", [] {
         return chance(97) ? oneOf({0, 1, 0, 1, 0x56555958, 0x30335241, 0x30335258, 0x30334241, 0x30334258, 0x38344241, 0x38344258, 0x48344241, 0x48344258, 0x34324742, 0x34324752}) : oneOf({0x34325241, 0x3231564e, anything()});
     }},
    // The original divides by 0 and what is below it later, see onlyOurs().
    {"xdg_toplevel_icon_v1.add_buffer 1", [] { return chance(97) ? 1 + roll(3) : (anything() & INT_MAX) | 1; }},
    {"xdg_toplevel.set_max_size 0", [] { return chance(20) ? 0 : length(); }}, {"xdg_toplevel.set_max_size 1", [] { return chance(20) ? 0 : length(); }},
    {"xdg_toplevel.set_min_size 0", [] { return chance(20) ? 0 : length(); }}, {"xdg_toplevel.set_min_size 1", [] { return chance(20) ? 0 : length(); }},
    {"xdg_toplevel.show_window_menu 1", serial}, {"xdg_toplevel.move 1", serial}, {"xdg_toplevel.resize 1", serial}, {"xdg_toplevel.resize 2", [] { return chance(97) ? roll(12) : anything(); }},
    {"xdg_popup.grab 1", serial}, {"xdg_wm_base.pong 0", serial},
    {"xdg_positioner.set_offset 0", place}, {"xdg_positioner.set_offset 1", place}, {"xdg_positioner.set_parent_size 0", length}, {"xdg_positioner.set_parent_size 1", length},
    {"xdg_positioner.set_parent_configure 0", serial},
    {"zxdg_toplevel_decoration_v1.set_mode 0", small}, {"xdg_session_manager_v1.get_session 1", small},
    {"org_kde_plasma_window_management.show_desktop 0", small}, {"org_kde_plasma_window_management.get_window 1", [] { return chance(97) ? 1 + roll(12) : anything(); }},
    {"org_kde_plasma_window.set_minimized_geometry 1", small}, {"org_kde_plasma_window.set_minimized_geometry 2", small}, {"org_kde_plasma_window.set_minimized_geometry 3", small}, {"org_kde_plasma_window.set_minimized_geometry 4", small},
    {"org_kde_plasma_virtual_desktop_management.request_create_virtual_desktop 1", small}, {"org_kde_kwin_server_decoration.request_mode 0", small},
    {"org_kde_kwin_slide.set_location 0", small}, {"org_kde_kwin_slide.set_offset 0", place},
    {"org_kde_plasma_surface.set_role 0", [] { return chance(97) ? roll(9) : anything(); }}, {"org_kde_plasma_surface.set_panel_behavior 0", small}, {"org_kde_plasma_surface.set_position 0", place},
    {"org_kde_plasma_surface.set_position 1", place}, {"org_kde_plasma_surface.set_skip_taskbar 0", small}, {"org_kde_plasma_surface.set_skip_switcher 0", small}, {"org_kde_plasma_surface.set_panel_takes_focus 0", small},
    {"zkde_screencast_unstable_v1.stream_window 2", small}, {"zkde_screencast_unstable_v1.stream_virtual_output 2", length}, {"zkde_screencast_unstable_v1.stream_virtual_output 3", length},
    {"zkde_screencast_unstable_v1.stream_virtual_output_with_description 3", length}, {"zkde_screencast_unstable_v1.stream_virtual_output_with_description 4", length},
    {"wp_color_management_surface_v1.set_image_description 1", [] { return roll(6); }}, {"wp_image_description_creator_params_v1.set_tf_named 0", [] { return chance(80) ? oneOf({1, 2, 5, 11, 13}) : chance(80) ? 1 + roll(15) : anything(); }},
    {"wp_image_description_creator_params_v1.set_primaries_named 0", [] { return chance(95) ? 1 + roll(11) : anything(); }},
    {"wp_image_description_creator_params_v1.set_primaries 0", corner<0>}, {"wp_image_description_creator_params_v1.set_primaries 1", corner<1>},
    {"wp_image_description_creator_params_v1.set_primaries 2", corner<2>}, {"wp_image_description_creator_params_v1.set_primaries 3", corner<3>},
    {"wp_image_description_creator_params_v1.set_primaries 4", corner<4>}, {"wp_image_description_creator_params_v1.set_primaries 5", corner<5>},
    {"wp_image_description_creator_params_v1.set_primaries 6", corner<6>}, {"wp_image_description_creator_params_v1.set_primaries 7", corner<7>},
    {"wp_image_description_creator_params_v1.set_mastering_display_primaries 0", corner<0>}, {"wp_image_description_creator_params_v1.set_mastering_display_primaries 1", corner<1>},
    {"wp_image_description_creator_params_v1.set_mastering_display_primaries 2", corner<2>}, {"wp_image_description_creator_params_v1.set_mastering_display_primaries 3", corner<3>},
    {"wp_image_description_creator_params_v1.set_mastering_display_primaries 4", corner<4>}, {"wp_image_description_creator_params_v1.set_mastering_display_primaries 5", corner<5>},
    {"wp_image_description_creator_params_v1.set_mastering_display_primaries 6", corner<6>}, {"wp_image_description_creator_params_v1.set_mastering_display_primaries 7", corner<7>},
    {"wp_image_description_creator_params_v1.set_luminances 0", [] { return chance(95) ? roll(20000) : anything(); }}, {"wp_image_description_creator_params_v1.set_luminances 1", nits},
    {"wp_image_description_creator_params_v1.set_luminances 2", nits}, {"wp_image_description_creator_params_v1.set_mastering_luminance 0", [] { return chance(95) ? roll(20000) : anything(); }},
    {"wp_image_description_creator_params_v1.set_mastering_luminance 1", nits}, {"wp_image_description_creator_params_v1.set_max_cll 0", nits}, {"wp_image_description_creator_params_v1.set_max_fall 0", nits},
    {"wp_color_representation_surface_v1.set_alpha_mode 0", [] { return chance(90) ? 0 : anything(); }}, {"wp_color_representation_surface_v1.set_coefficients_and_range 0", [] { return chance(97) ? 1 + roll(9) : anything(); }},
    {"wp_color_representation_surface_v1.set_coefficients_and_range 1", [] { return chance(97) ? 1 + roll(2) : anything(); }}, {"wp_content_type_v1.set_content_type 0", small},
    {"wp_tearing_control_v1.set_presentation_hint 0", small},
    {"wl_surface.attach 1", [] { return 0; }},
    {"wl_surface.attach 2", [] { return 0; }},
};
static const std::vector<std::string> types{"text/plain", "text/html", "STRING", "image/png", "application/x-kde-onlyReplaceEmpty", "", "text/plain;charset=utf-8", "ä€😀"};
static const std::vector<std::string> profiles{"", "good.icc", "good.icc", "good.icc", "bad.icc"};
static const std::vector<std::string> made = [] {
    std::vector<std::string> all{"", "nothing"};
    for (int i = 1; i < 12; ++i) {
        all.push_back(QUuid(i, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0).toString(QUuid::WithoutBraces).toStdString());
    }
    return all;
}();
static const std::vector<std::string> names{"", "main", "main", "second", "third"};
static const std::vector<std::string> desks{"", "desk 0", "desk 1", "desk 2", "desk 3"};
static const std::vector<std::string> tasks = [] {
    std::vector<std::string> all;
    std::ranges::transform(made, std::back_inserter(all), [](const std::string &name) { return "{" + name + "}"; });
    return all;
}();
static const std::map<std::string, std::vector<std::string>> texts{
    {"zxdg_importer_v2.import_toplevel 1", made}, {"xdg_session_manager_v1.get_session 2", made}, {"xdg_activation_v1.activate 0", {"", "token 1", "token 2", "nothing"}},
    {"org_kde_plasma_window_management.get_window_by_uuid 1", tasks}, {"org_kde_plasma_virtual_desktop_management.get_virtual_desktop 1", desks},
    {"org_kde_plasma_virtual_desktop_management.request_remove_virtual_desktop 0", desks}, {"org_kde_plasma_window.request_enter_virtual_desktop 0", desks},
    {"xdg_session_v1.add_toplevel 2", names}, {"xdg_session_v1.restore_toplevel 2", names}, {"xdg_session_v1.remove_toplevel 0", names}, {"xdg_toplevel_session_v1.rename 0", names},
    {"kde_output_configuration_v2.set_icc_profile_path 1", profiles}, {"kde_output_configuration_v2.set_hdr_icc_profile_path 1", profiles},
    {"kde_output_configuration_v2.set_replication_source 1", {"", "", "", "uuid 1", "uuid 2", "uuid 3"}},
};

struct Kind;
struct Value
{
    char type;
    bool optional = false;
    const Kind *kind = nullptr;
    const Choice *choice = nullptr;
    const std::vector<std::string> *texts = &types;
};
struct Request
{
    std::string name;
    int number, since = 1;
    bool ends;
    const Kind *made = nullptr;
    std::vector<Value> values;
};
struct Kind
{
    const wl_interface *interface;
    std::vector<Request> requests;
};

static std::unordered_map<std::string_view, Kind> kinds;
static const Kind *kindOf(const wl_interface *interface)
{
    if (!interface) {
        return nullptr;
    }
    const auto [found, isNew] = kinds.try_emplace(interface->name, Kind{interface});
    Kind &kind = found->second;
    if (!isNew) {
        return &kind;
    }
    for (int i = 0; i < interface->method_count; ++i) {
        const wl_message &message = interface->methods[i];
        Request request{.name = std::string(interface->name) + "." + message.name, .number = i, .ends = !strcmp(message.name, "destroy") || !strcmp(message.name, "release") || !strcmp(message.name, "remove")};
        bool optional = false;
        for (const char *letter = message.signature; *letter; ++letter) {
            if (isdigit(*letter)) {
                request.since = request.since == 1 ? *letter - '0' : request.since * 10 + *letter - '0';
            } else if (*letter == '?') {
                optional = true;
            } else {
                Value value{.type = *letter, .optional = std::exchange(optional, false), .kind = kindOf(message.types[request.values.size()])};
                if (value.type == 'n') {
                    request.made = value.kind;
                }
                const std::string name = request.name + " " + std::to_string(request.values.size());
                if (const auto it = choices.find(name); it != choices.end()) {
                    value.choice = &it->second;
                }
                if (const auto it = texts.find(name); it != texts.end()) {
                    value.texts = &it->second;
                }
                request.values.push_back(value);
            }
        }
        kind.requests.push_back(std::move(request));
    }
    for (int i = 0; i < interface->event_count; ++i) {
        for (int j = 0; j < int(std::ranges::count_if(std::string_view(interface->events[i].signature), isalpha)); ++j) {
            kindOf(interface->events[i].types[j]);
        }
    }
    return &kind;
}

struct Program
{
    uint32_t next; // number of an object
    int age;
    std::vector<Object> objects;
    std::map<uint32_t, uint32_t> panels; // and the surface that each is for
};
static Program programs[Side::programs];
static std::vector<uint32_t> requests;
static int files, errors, answers, asked, reordered;
static std::map<std::string, int> counts; // of each request

// The globals that a program may want, and how often anybody asks each kind of thing for something.
struct Area
{
    const char *name;
    std::vector<const wl_interface *> globals;
    std::map<std::string_view, int> weights;
    void (*happens)();
    // What a new program has already, since nobody gets that far by chance.
    void (*prepares)(int program) = nullptr;
};
static const Area *area;

static const Object *any(const Program &program, const Kind *kind)
{
    static std::vector<const Object *> found;
    found.clear();
    for (const Object &object : program.objects) {
        if (!strcmp(object.kind, kind->interface->name)) {
            found.push_back(&object);
        }
    }
    // The newest are the most interesting.
    return found.empty() ? nullptr : chance(40) ? found.back() : found[roll(found.size())];
}
static int count(const Program &program, std::string_view kind) { return std::ranges::count_if(program.objects, [&](const Object &object) { return object.kind == kind; }); }

static void word(const std::string &text)
{
    const uint32_t size = text.size() + 1;
    requests.push_back(size);
    requests.resize(requests.size() + (size + 3) / 4);
    memcpy(&requests[requests.size() - (size + 3) / 4], text.c_str(), size);
}

// Adds this request with random values, unless there is nothing that it could name.
static bool ask(Program &program, const Object &object, const Request &request)
{
    const size_t start = requests.size();
    const uint32_t next = program.next;
    const int before = files;
    requests.insert(requests.end(), {object.id, 0});
    for (const Value &value : request.values) {
        switch (value.type) {
        case 'n': requests.push_back(program.next++); break;
        case 'i': case 'u': requests.push_back(value.choice ? (*value.choice)() : anything()); break;
        case 'f': requests.push_back(value.choice ? (*value.choice)() : chance(95) ? fixed(roll(-20., 200.)) : anything()); break;
        case 'h': ++files; break;
        case 's': value.optional && chance(30) ? requests.push_back(0) : word((*value.texts)[roll(value.texts->size())]); break;
        case 'a': {
            const int size = chance(80) ? 8 : roll(40);
            requests.push_back(size);
            for (int i = 0; i < (size + 3) / 4; ++i) {
                requests.push_back(anything());
            }
            break;
        }
        case 'o': {
            const Object *other = value.optional && chance(20) ? nullptr : any(program, value.kind);
            if (!other && !value.optional) {
                requests.resize(start), program.next = next, files = before;
                return false;
            }
            requests.push_back(other ? other->id : 0);
            break;
        }
        }
    }
    // One panel for each surface. With more of them, it's only their addresses that say which one hears of a mistake.
    if (request.name == "zwlr_layer_shell_v1.get_layer_surface") {
        if (std::ranges::any_of(program.panels, [&](const auto &it) { return it.second == requests[start + 3]; })) {
            requests.resize(start), program.next = next, files = before;
            return false;
        }
        program.panels[requests[start + 2]] = requests[start + 3];
    } else if (request.name == "zwlr_layer_surface_v1.destroy") {
        program.panels.erase(object.id);
    }
    // Only older surfaces have parts, so that none is a part of itself: the original runs in a circle then, see wayland.cpp.
    if (request.name == "wl_subcompositor.get_subsurface" && requests[start + 3] < requests[start + 4]) {
        std::swap(requests[start + 3], requests[start + 4]);
    }
    requests[start + 1] = uint32_t((requests.size() - start) * 4 << 16) | request.number;
    ++counts[request.name];
    return true;
}

static void flush(int program)
{
    if (!requests.empty()) {
        for (const auto &side : sides) {
            side->send(program, requests, files);
        }
        requests.clear(), files = 0;
    }
}

static void look(int program)
{
    programs[program].objects = sides[0]->objects(program);
    // Some only tell things.
    std::erase_if(programs[program].objects, [](const Object &object) { return !kinds.contains(object.kind) || kinds.at(object.kind).requests.empty(); });
}

extern const wl_interface wl_output_interface;
static void outputsHappen();
static void prepareWindows(int program), prepareColors(int program);
static bool plain; // every program takes everything there is, as new as it is
static void begin(int index)
{
    Program &program = programs[index];
    program = {.next = 2, .age = 0};
    for (const auto &side : sides) {
        side->start(index);
        side->globals.clear();
    }
    requests = {1, 12 << 16 | 1, program.next++};
    flush(index);
    std::vector<Global> globals = sides[0]->globals;
    for (const wl_interface *interface : area->globals) {
        const auto global = std::ranges::find(globals, interface->name, &Global::kind);
        if (global == globals.end() && interface == &wl_output_interface) {
            continue; // it's just gone
        } else if (global == globals.end()) {
            printf("there is no %s\n", interface->name), exit(1);
        }
        if (plain || chance(95)) {
            const int highest = std::min(global->version, interface->version);
            const size_t start = requests.size();
            requests.insert(requests.end(), {2, 0, global->name});
            word(interface->name);
            requests.push_back(plain || chance(80) ? highest : 1 + roll(highest));
            requests.push_back(program.next++);
            requests[start + 1] = uint32_t((requests.size() - start) * 4 << 16);
        }
        globals.erase(global); // there may be two of them
    }
    flush(index);
    look(index);
    if (area->prepares && !plain) {
        area->prepares(index);
        flush(index);
        look(index);
    }
}

static void act(Act what, std::initializer_list<double> numbers = {})
{
    double all[6] = {};
    std::ranges::copy(numbers, all);
    for (const auto &side : sides) {
        side->act(what, all);
    }
}
// Somebody's surface, or nobody's.
static std::pair<double, double> anySurface()
{
    const int program = roll(Side::programs);
    const Object *surface = chance(15) ? nullptr : any(programs[program], &kinds.at("wl_surface"));
    return {program, surface ? surface->id : 0};
}

static void askForSomething(int index)
{
    Program &program = programs[index];
    for (int i = roll(3); i >= 0 && !program.objects.empty(); --i) {
        // Each kind as often as the others, no matter how many there are of it.
        static std::vector<std::pair<const char *, int>> choice;
        choice.clear();
        int all = 0;
        for (const Object &object : program.objects) {
            if (std::ranges::none_of(choice, [&](const auto &other) { return other.first == object.kind || !strcmp(other.first, object.kind); })) {
                const auto weight = area->weights.find(object.kind);
                choice.push_back({object.kind, weight == area->weights.end() ? 10 : weight->second});
                all += choice.back().second;
            }
        }
        int at = roll(std::max(all, 1));
        const auto chosen = std::ranges::find_if(choice, [&](const auto &it) { return (at -= it.second) < 0; });
        if (chosen == choice.end()) {
            return;
        }
        const Kind &kind = kinds.at(chosen->first);
        const Object object = *any(program, &kind);
        const bool many = count(program, object.kind) > 8;
        // Nothing new comes from what everything else is made with once that is gone, and a program gets it only once.
        const bool source = std::ranges::any_of(area->globals, [&](const wl_interface *interface) { return !strcmp(interface->name, object.kind); });
        for (int attempt = 0; attempt < 20; ++attempt) {
            const Request &request = kind.requests[roll(kind.requests.size())];
            // Nobody gets these, so ask for them now and then only: a program ends with it.
            if ((request.name == "wp_color_manager_v1.create_icc_creator" || request.name == "wp_image_description_creator_params_v1.set_tf_power") && chance(95)) {
                continue;
            }
            if (object.version < request.since || (request.ends ? !chance(source ? 0.3 : many ? 60 : 6) : many && chance(70)) || (request.made && count(program, request.made->interface->name) > 8)) {
                continue;
            }
            if (ask(program, object, request)) {
                ++asked;
                if (request.ends) {
                    // Others may go with it, so look first what is left.
                    flush(index);
                    return;
                }
                break;
            }
        }
    }
    flush(index);
}

// When several programs hear the same, it's in the order of where the memory for each of them is, on both sides. That is
// another one here than there, and no program can tell. So this puts them in the order of their numbers, and leaves what
// each of them hears as it was.
static std::string inOrder(const std::string &told)
{
    std::vector<std::string_view> lines;
    for (size_t at = 0, end; (end = told.find('\n', at)) != told.npos; at = end + 1) {
        lines.push_back(std::string_view(told).substr(at, end + 1 - at));
    }
    const auto sort = [&](auto belongs, auto less) {
        for (auto it = lines.begin(); it != lines.end();) {
            const auto end = std::find_if_not(it, lines.end(), belongs);
            std::stable_sort(it, end, less);
            it = std::find_if(end, lines.end(), belongs);
        }
    };
    sort([](std::string_view line) { return line.substr(1).starts_with(" hears "); }, [](std::string_view a, std::string_view b) { return a[0] < b[0]; });
    // Two panels on one surface.
    const auto panel = [](std::string_view line) { return line.starts_with("panel ") ? line.substr(0, line.find(" says ")) : std::string_view(); };
    sort([&](std::string_view line) { return !panel(line).empty(); }, [&](std::string_view a, std::string_view b) { return panel(a) < panel(b); });
    // The same goes for a window and its xdg_surface, which are two parts of one surface, and for the windows of a program
    // that ends.
    const auto window = [](std::string_view line) { return line.starts_with("Xdg") ? line.substr(0, line.find(" says ")) : std::string_view(); };
    sort([&](std::string_view line) { return !window(line).empty(); }, [&](std::string_view a, std::string_view b) { return window(a) < window(b); });
    std::string text;
    for (const auto line : lines) {
        text += line;
    }
    return text;
}

// The corners of the colors have a ~ in front: the original rounds them to single precision at every step, see color.cpp.
static bool alike(std::string_view a, std::string_view b)
{
    while (true) {
        const size_t i = a.find('~'), j = b.find('~');
        if (a.substr(0, i) != b.substr(0, j) || (i == a.npos) != (j == b.npos)) {
            return false;
        } else if (i == a.npos) {
            return true;
        }
        char *after[2];
        const double x = strtod(&a[i + 1], &after[0]), y = strtod(&b[j + 1], &after[1]);
        if (x != y && !(std::abs(x - y) < 1e-5 * std::max(1., std::abs(x))) && !(std::isnan(x) && std::isnan(y))) {
            return false;
        }
        a.remove_prefix(after[0] - a.data()), b.remove_prefix(after[1] - b.data());
    }
}

static bool same(int round)
{
    if (sides[0]->told != sides[1]->told && ++reordered && inOrder(sides[0]->told) != inOrder(sides[1]->told)) {
        if (++differences <= 10) {
            printf("round %d, they say something else:\n--- original\n%.3000s--- ours\n%.3000s\n", round, sides[0]->told.c_str(), sides[1]->told.c_str());
        }
        return false;
    }
    const std::string looks[2]{sides[0]->look(), sides[1]->look()};
    if (!alike(looks[0], looks[1])) {
        if (++differences <= 10) {
            printf("round %d, they look different after\n%.3000s--- original\n%s--- ours\n%s\n", round, sides[1]->told.c_str(), looks[0].c_str(), looks[1].c_str());
        }
        return false;
    }
    for (int i = 0; i < Side::programs; ++i) {
        const auto theirs = sides[0]->objects(i), ours = sides[1]->objects(i);
        if (!std::ranges::equal(theirs, ours, [](const Object &a, const Object &b) { return a.id == b.id && a.version == b.version && !strcmp(a.kind, b.kind); })) {
            if (++differences <= 10) {
                printf("round %d, program %d has %zu things in the original and %zu in ours:\n--- original\n%.3000s--- ours\n%.3000s\n", round, i, theirs.size(), ours.size(), sides[0]->told.c_str(), sides[1]->told.c_str());
            }
            return false;
        }
    }
    return true;
}

static void everythingAgain()
{
    for (int i = 0; i < 2; ++i) {
        sides[i].reset();
        sides[i] = i ? ours() : original();
    }
    for (int i = 0; i < Side::programs; ++i) {
        begin(i);
    }
}

static void turnTo(const Area &it)
{
    area = &it;
    for (const wl_interface *interface : it.globals) {
        kindOf(interface);
    }
}

static void run(const Area &it, int rounds)
{
    turnTo(it);
    errors = answers = asked = reordered = 0;
    counts.clear();
    everythingAgain();
    for (int round = 0, age = 0; round < rounds; ++round, ++age) {
        for (const auto &side : sides) {
            side->told.clear();
        }
        const int program = roll(Side::programs);
        if (chance(0.2)) {
            begin(program);
        } else if (chance(70)) {
            askForSomething(program);
        } else if (chance(3)) {
            outputsHappen();
        } else {
            it.happens();
        }
        answers += std::ranges::count(sides[0]->told, '\n');
        if (const size_t at = sides[0]->told.find(" hears wl_display 1: error "); getenv("STYLE") && at != std::string::npos) {
            std::string mistake = sides[0]->told.substr(at + 27, sides[0]->told.find('\n', at) - at - 27);
            std::erase_if(mistake, isdigit);
            ++counts[mistake];
        }
        const bool right = same(round);
        if (!right || age > 1000) {
            everythingAgain();
            age = 0;
            continue;
        }
        for (int i = 0; i < Side::programs; ++i) {
            look(i);
            if (programs[i].objects.empty() || ++programs[i].age > 1500) {
                errors += programs[i].objects.empty();
                begin(i);
            }
        }
    }
    printf("%s: %d rounds, %d requests of %zu kinds, %d answers and signals, %d programs with a mistake, %d times another one heard it first\n", it.name, rounds, asked, counts.size(), answers, errors, reordered);
    if (getenv("STYLE")) {
        for (const auto &[name, number] : counts) {
            printf("  %s %d\n", name.c_str(), number);
        }
    }
}

static void newBuffer()
{
    const int index = roll(Side::programs);
    Program &program = programs[index];
    if (!program.objects.empty() && count(program, "wl_buffer") < 5) {
        const Buffer buffer{1 + roll(300), 1 + roll(300), chance(60), 0};
        for (const auto &side : sides) {
            side->newBuffer(index, program.next, buffer);
        }
        ++program.next;
    }
}

static void clipboardHappens()
{
    const auto [program, surface] = anySurface();
    switch (roll(12)) {
    case 0: case 1: case 2: act(Focus, {program, surface}); break;
    case 3: act(Point, {program, surface, roll(0., 90.), roll(0., 90.)}); break;
    case 4: act(Click, {double(roll(3)), double(roll(2))}); break;
    case 5: case 6: act(DragTo, {program, surface, roll(0., 90.), roll(0., 90.)}); break;
    case 7: act(DragMotion, {roll(0., 90.), roll(0., 90.)}); break;
    case 8: act(chance(80) ? DragEnd : DragCancel); break;
    case 9: act(DragKeys, {double(roll(4)), double(chance(80) ? -1 : oneOf({0, 1, 2, 4}))}); break;
    case 10: act(chance(60) ? XwaylandCopies : XwaylandLeaves, {double(roll(2)), double(roll(3))}); break;
    case 11: newBuffer(); break;
    }
}

static void writingHappens()
{
    const auto [program, surface] = anySurface();
    const auto number = [] { return double(chance(90) ? roll(20) : anything()); };
    switch (roll(10)) {
    case 0: case 1: case 2: act(Focus, {program, surface}); break;
    case 3: act(Scale, {double(roll(Side::programs)), 1 + roll(5) * 0.25}); break;
    case 4: case 5: case 6: case 7: act(Write, {double(roll(21)), number(), number(), number()}); break;
    case 8: case 9: act(Assist, {double(roll(12)), chance(50) ? double(roll(0x2000)) : number(), number(), number()}); break;
    }
}

static void holdingHappens()
{
    const auto [program, surface] = anySurface();
    switch (roll(10)) {
    case 0: case 1: case 2: act(Hold, {program, surface, double(chance(70))}); break;
    case 3: case 4: act(Late, {program, surface}); break;
    case 5: case 6: act(Now, {program, surface}); break;
    case 7: act(Scale, {double(roll(Side::programs)), 1 + roll(5) * 0.25}); break;
    case 8: act(Point, {program, surface, roll(0., 90.), roll(0., 90.)}); break;
    case 9: newBuffer(); break;
    }
}

static void panelsHappen()
{
    const auto [program, surface] = anySurface();
    switch (roll(12)) {
    case 0: case 1: case 2: case 3: act(Configure, {double(roll(20)), roll(0., 2000.), roll(0., 2000.)}); break;
    case 4: chance(30) ? act(Close, {double(roll(20))}) : void(); break;
    case 5: act(Scale, {double(roll(Side::programs)), 1 + roll(5) * 0.25}); break;
    case 6: act(Late, {program, surface}); break;
    case 7: case 8: act(Now, {program, surface}); break;
    default: newBuffer(); break;
    }
}

static void inputHappens()
{
    const auto [program, surface] = anySurface();
    const double x = roll(0., 90.), y = roll(0., 90.);
    const auto number = [](int below) { return double(roll(below)); };
    switch (roll(24)) {
    case 0: case 1: act(Focus, {program, surface, chance(60) ? 0 : number(4)}); break;
    case 2: case 3: act(Point, {program, surface, x, y}); break;
    case 4: act(Click, {number(3), number(2)}); break;
    case 5: act(Key, {29 + number(5), number(3)}); break;
    case 6: act(Modify, {number(3), number(2), number(2), number(2)}); break;
    case 7: chance(50) ? act(Repeat, {roll(-1., 40.), 200 + number(3)}) : act(Repeat, {0, 0, 1 + number(4000)}); break;
    case 8: act(Move, {chance(98) ? x : 1e9, y, number(2)}); break;
    case 9: act(Scroll, {number(2), chance(20) ? 0 : roll(-30., 30.), chance(50) ? 0 : 30 * (number(9) - 4), number(5), number(2)}); break;
    case 10: act(Frame, {number(2)}); break;
    case 11: act(Slip, {x - 45, y - 45, x / 3, y / 3, roll(0., 1e13)}); break;
    case 12: case 13: act(Gesture, {number(3), number(4), 2 + number(3), x - 45, y - 45, roll(0.5, 2.)}); break;
    case 14: case 15: act(Finger, {double(chance(50) ? 0 : 1 + roll(3)), number(3), x, y, program, surface}); break;
    case 16: chance(20) ? act(Have, {number(3), number(2)}) : act(Have, {number(3), 1}); break;
    case 17: case 18: act(Pen, {number(2), number(6), x, y, program, surface}); break;
    case 19: act(Pad, {number(3), number(5), x, y, program, surface}); break;
    case 20: act(Plug, {number(2)}); break;
    case 21: act(Inhibit, {program, surface, number(2)}); break;
    case 22: act(Scale, {number(Side::programs), 1 + roll(5) * 0.25}); break;
    default: newBuffer(); break;
    }
}

static void windowsHappen()
{
    const auto [program, surface] = anySurface();
    switch (roll(12)) {
    case 0: case 1: case 2: case 3: case 4: case 5: act(Window, {double(roll(20)), double(roll(16)), double(roll(300)), double(roll(300)), double(roll(0x800))}); break;
    case 6: act(Focus, {program, surface}); break;
    case 7: act(Point, {program, surface, roll(0., 90.), roll(0., 90.)}); break;
    case 8: act(Click, {double(roll(3)), double(roll(2))}); break;
    case 9: chance(20) ? act(Scale, {double(roll(Side::programs)), 1 + roll(5) * 0.25}) : void(); break;
    default: newBuffer(); break;
    }
}

static void desktopHappens()
{
    const auto [program, surface] = anySurface();
    const auto number = [] { return double(roll(20)); };
    switch (roll(10)) {
    case 0: act(Decorate, {program, surface, number(), number()}); break;
    case 1: case 2: case 3: act(Desk, {double(roll(11)), number(), number(), number()}); break;
    case 4: newBuffer(); break;
    default: act(Task, {number(), number(), number(), number(), number() - 3, number() - 3}); break;
    }
}

static void outputsHappen()
{
    const auto [program, surface] = anySurface();
    const double which = roll(2), what = std::max(0, roll(7) - 2);
    what == 3 ? act(Show, {which, what, program, surface, double(roll(4))}) : act(Show, {which, what, double(roll(9)), double(roll(9)), 1 + roll(5) * 0.25});
}

static void colorsHappen()
{
    const auto [program, surface] = anySurface();
    if (chance(30)) {
        newBuffer();
    } else {
        act(Prefer, {program, surface, double(roll(4)), double(roll(24))});
    }
}

static void memoryHappens()
{
    const auto [program, surface] = anySurface();
    switch (roll(10)) {
    case 0: act(Shrink, {double(oneOf({0, 4096, 5000, 50000, 100000, 100000}))}); break;
    case 1: act(Window, {double(roll(20)), 0, 100, 100, 0}); break;
    default: act(Picture, {program, surface}); break;
    }
}

static void screensHappen()
{
    const auto number = [] { return double(chance(90) ? roll(20000) : anything()); };
    switch (roll(20)) {
    case 0: act(ScreenComes); break;
    case 1: act(ScreenGoes, {double(roll(4))}); break;
    case 2: case 3: act(Refuse, {1. + roll(3)}); break;
    default: act(ScreenChanges, {double(roll(4)), double(roll(14)), number(), number(), number()}); break;
    }
}

static void picturesHappen()
{
    const auto [program, surface] = anySurface();
    switch (roll(10)) {
    case 0: case 1: case 2: case 3:
        act(Present, {program, surface, chance(80) ? roll(0., 1e15) : roll(0., 9e18), chance(80) ? roll(0., 5e7) : chance(50) ? roll(0., 1e11) : 0, double(roll(8))});
        break;
    case 4: act(Formats, {double(roll(1 << 16))}); break;
    case 5: act(Scanout, {program, surface, chance(30) ? -1. : double(roll(1 << 16))}); break;
    case 6: act(Cards, {chance(10) ? -1. : double(roll(256))}); break;
    default: newBuffer(); break;
    }
}

extern const wl_interface wl_compositor_interface, wl_seat_interface, wl_data_device_manager_interface, xdg_wm_base_interface, xdg_toplevel_drag_manager_v1_interface,
    zwp_primary_selection_device_manager_v1_interface, ext_data_control_manager_v1_interface,
    zwp_text_input_manager_v2_interface, zwp_text_input_manager_v3_interface, zwp_input_method_v1_interface, zwp_input_panel_v1_interface,
    wp_viewporter_interface, wp_presentation_interface, zwp_linux_dmabuf_v1_interface,
    kde_output_management_v2_interface, kde_output_device_registry_v2_interface,
    wl_subcompositor_interface, zwp_pointer_constraints_v1_interface, zwlr_layer_shell_v1_interface,
    zwp_relative_pointer_manager_v1_interface, zwp_pointer_gestures_v1_interface, wp_cursor_shape_manager_v1_interface, wp_pointer_warp_v1_interface, zwp_keyboard_shortcuts_inhibit_manager_v1_interface,
    zwp_idle_inhibit_manager_v1_interface, zwp_tablet_manager_v2_interface, xdg_activation_v1_interface, wl_shm_interface, wp_single_pixel_buffer_manager_v1_interface, xdg_toplevel_icon_manager_v1_interface,
    zxdg_decoration_manager_v1_interface, xdg_wm_dialog_v1_interface, xdg_toplevel_tag_manager_v1_interface, zxdg_exporter_v2_interface, zxdg_importer_v2_interface, xdg_session_manager_v1_interface, xx_pip_shell_v1_interface,
    org_kde_plasma_window_management_interface, org_kde_plasma_activation_feedback_interface, org_kde_plasma_virtual_desktop_management_interface, org_kde_kwin_server_decoration_manager_interface,
    org_kde_kwin_server_decoration_palette_manager_interface, org_kde_kwin_appmenu_manager_interface, org_kde_kwin_slide_manager_interface, org_kde_kwin_shadow_manager_interface, org_kde_plasma_shell_interface,
    zkde_screencast_unstable_v1_interface, wp_color_manager_v1_interface, wp_color_representation_manager_v1_interface, wp_alpha_modifier_v1_interface, wp_content_type_manager_v1_interface,
    wp_tearing_control_manager_v1_interface, wp_fractional_scale_manager_v1_interface, zxdg_output_manager_v1_interface, kde_output_order_v1_interface;

static const Area areas[]{
    {.name = "clipboard",
     .globals = {&wl_compositor_interface, &wl_seat_interface, &wl_data_device_manager_interface, &zwp_primary_selection_device_manager_v1_interface, &ext_data_control_manager_v1_interface,
                 &xdg_toplevel_drag_manager_v1_interface},
     .weights = {{"wl_display", 0}, {"wl_registry", 0}, {"wl_compositor", 3}, {"wl_region", 1}, {"wl_surface", 3}, {"wl_buffer", 1}, {"wl_seat", 3}, {"wl_pointer", 1}, {"wl_keyboard", 1}, {"wl_touch", 1}, {"wl_callback", 0},
                 {"wl_data_source", 20}, {"wl_data_offer", 20}, {"wl_data_device", 15}, {"zwp_primary_selection_device_v1", 20}, {"ext_data_control_device_v1", 20}, {"ext_data_control_offer_v1", 5}, {"zwp_primary_selection_offer_v1", 5}},
     .happens = clipboardHappens},
    {.name = "writing",
     .globals = {&wl_compositor_interface, &wl_seat_interface, &zwp_text_input_manager_v2_interface, &zwp_text_input_manager_v3_interface, &zwp_input_method_v1_interface, &zwp_input_panel_v1_interface, &wl_output_interface},
     .weights = {{"wl_display", 0}, {"wl_registry", 0}, {"wl_compositor", 3}, {"wl_region", 0}, {"wl_surface", 6}, {"wl_buffer", 0}, {"wl_seat", 0}, {"wl_callback", 0},
                 {"zwp_text_input_v2", 20}, {"zwp_text_input_v3", 60}, {"zwp_input_panel_v1", 2}, {"zwp_input_panel_surface_v1", 3}, {"wl_keyboard", 1}, {"wl_output", 1}},
     .happens = writingHappens},
    {.name = "pictures",
     .globals = {&wl_compositor_interface, &wp_viewporter_interface, &wp_presentation_interface, &zwp_linux_dmabuf_v1_interface},
     .weights = {{"wl_display", 0}, {"wl_registry", 0}, {"wl_compositor", 3}, {"wl_region", 0}, {"wl_callback", 0}, {"wl_surface", 20}, {"wl_buffer", 2}, {"wp_viewporter", 4}, {"wp_viewport", 15},
                 {"wp_presentation", 8}, {"zwp_linux_dmabuf_v1", 10}, {"zwp_linux_buffer_params_v1", 30}, {"zwp_linux_dmabuf_feedback_v1", 1}},
     .happens = picturesHappen},
    {.name = "screens",
     .globals = {&wl_compositor_interface, &kde_output_management_v2_interface, &kde_output_device_registry_v2_interface},
     .weights = {{"wl_display", 0}, {"wl_registry", 0}, {"wl_compositor", 0}, {"wl_callback", 0}, {"kde_output_management_v2", 10}, {"kde_output_configuration_v2", 100}, {"kde_mode_list_v2", 20},
                 {"kde_output_device_registry_v2", 0}, {"kde_output_device_v2", 1}, {"kde_output_device_mode_v2", 1}},
     .happens = screensHappen},
    {.name = "holding",
     .globals = {&wl_compositor_interface, &wl_subcompositor_interface, &wl_seat_interface, &zwp_pointer_constraints_v1_interface},
     .weights = {{"wl_display", 0}, {"wl_registry", 0}, {"wl_compositor", 5}, {"wl_subcompositor", 1}, {"wl_subsurface", 3}, {"wl_region", 10}, {"wl_surface", 25}, {"wl_buffer", 1}, {"wl_seat", 3}, {"wl_pointer", 1},
                 {"wl_keyboard", 1}, {"wl_touch", 1}, {"wl_callback", 0}, {"zwp_pointer_constraints_v1", 20}, {"zwp_locked_pointer_v1", 15}, {"zwp_confined_pointer_v1", 15}},
     .happens = holdingHappens},
    {.name = "panels",
     .globals = {&wl_compositor_interface, &zwlr_layer_shell_v1_interface, &xdg_wm_base_interface, &wl_output_interface},
     .weights = {{"wl_display", 0}, {"wl_registry", 0}, {"wl_compositor", 5}, {"wl_region", 0}, {"wl_surface", 40}, {"wl_buffer", 1}, {"wl_callback", 0}, {"zwlr_layer_shell_v1", 10}, {"zwlr_layer_surface_v1", 50},
                 {"xdg_wm_base", 3}, {"xdg_positioner", 6}, {"xdg_surface", 5}, {"xdg_toplevel", 1}, {"xdg_popup", 3}, {"wl_output", 1}},
     .happens = panelsHappen},
    {.name = "input",
     .globals = {&wl_compositor_interface, &wl_subcompositor_interface, &wl_seat_interface, &zwp_relative_pointer_manager_v1_interface, &zwp_pointer_gestures_v1_interface, &wp_cursor_shape_manager_v1_interface,
                 &wp_pointer_warp_v1_interface, &zwp_keyboard_shortcuts_inhibit_manager_v1_interface, &zwp_idle_inhibit_manager_v1_interface, &zwp_tablet_manager_v2_interface, &xdg_activation_v1_interface},
     .weights = {{"wl_display", 0}, {"wl_registry", 0}, {"wl_compositor", 5}, {"wl_subcompositor", 2}, {"wl_subsurface", 3}, {"wl_region", 2}, {"wl_surface", 20}, {"wl_buffer", 1}, {"wl_seat", 15}, {"wl_pointer", 15},
                 {"wl_keyboard", 1}, {"wl_touch", 1}, {"wl_callback", 0}, {"zwp_relative_pointer_v1", 1}, {"zwp_pointer_gesture_swipe_v1", 1}, {"zwp_pointer_gesture_pinch_v1", 1}, {"zwp_pointer_gesture_hold_v1", 1},
                 {"wp_cursor_shape_device_v1", 15}, {"zwp_idle_inhibitor_v1", 3}, {"zwp_keyboard_shortcuts_inhibitor_v1", 3}, {"zwp_tablet_v2", 1}, {"zwp_tablet_seat_v2", 1}, {"zwp_tablet_pad_v2", 1},
                 {"zwp_tablet_pad_group_v2", 1}, {"zwp_tablet_pad_ring_v2", 1}, {"zwp_tablet_pad_strip_v2", 1}, {"zwp_tablet_pad_dial_v2", 1}},
     .happens = inputHappens},
    {.name = "windows",
     .globals = {&wl_compositor_interface, &wl_subcompositor_interface, &wl_seat_interface, &xdg_wm_base_interface, &zxdg_decoration_manager_v1_interface, &xdg_wm_dialog_v1_interface, &xdg_toplevel_tag_manager_v1_interface,
                 &zxdg_exporter_v2_interface, &zxdg_importer_v2_interface, &xdg_session_manager_v1_interface, &xx_pip_shell_v1_interface, &wl_data_device_manager_interface, &xdg_toplevel_drag_manager_v1_interface, &wl_output_interface},
     .weights = {{"wl_display", 0}, {"wl_registry", 0}, {"wl_compositor", 5}, {"wl_subcompositor", 2}, {"wl_subsurface", 8}, {"wl_region", 0}, {"wl_surface", 40}, {"wl_buffer", 1}, {"wl_seat", 2}, {"wl_pointer", 1},
                 {"wl_keyboard", 1}, {"wl_touch", 1}, {"wl_callback", 0}, {"xdg_positioner", 25}, {"xdg_surface", 30}, {"xdg_toplevel", 60}, {"xdg_popup", 40}, {"xdg_session_manager_v1", 4}, {"xdg_session_v1", 8}, {"zxdg_importer_v2", 4}, {"wl_data_device_manager", 2}, {"wl_data_device", 5},
                 {"wl_data_source", 3}, {"wl_data_offer", 1}, {"xx_pip_v1", 40}, {"wl_output", 1}},
     .happens = windowsHappen,
     .prepares = prepareWindows},
    {.name = "memory",
     .globals = {&wl_compositor_interface, &wl_shm_interface, &wp_single_pixel_buffer_manager_v1_interface, &xdg_wm_base_interface, &xdg_toplevel_icon_manager_v1_interface},
     .weights = {{"wl_display", 0}, {"wl_registry", 0}, {"wl_compositor", 3}, {"wl_region", 0}, {"wl_callback", 0}, {"wl_surface", 30}, {"wl_buffer", 3}, {"wl_shm", 10}, {"wl_shm_pool", 40},
                 {"xdg_wm_base", 3}, {"xdg_positioner", 0}, {"xdg_surface", 3}, {"xdg_toplevel", 1}, {"xdg_toplevel_icon_manager_v1", 10}, {"xdg_toplevel_icon_v1", 15}},
     .happens = memoryHappens,
     .prepares = prepareWindows},
    {.name = "desktop",
     .globals = {&wl_compositor_interface, &org_kde_plasma_window_management_interface, &org_kde_plasma_activation_feedback_interface, &org_kde_plasma_virtual_desktop_management_interface,
                 &org_kde_kwin_server_decoration_manager_interface, &org_kde_kwin_server_decoration_palette_manager_interface, &org_kde_kwin_appmenu_manager_interface, &org_kde_kwin_slide_manager_interface,
                 &org_kde_kwin_shadow_manager_interface, &org_kde_plasma_shell_interface, &zkde_screencast_unstable_v1_interface, &wl_output_interface, &wl_subcompositor_interface},
     .weights = {{"wl_display", 0}, {"wl_registry", 0}, {"wl_compositor", 5}, {"wl_region", 0}, {"wl_callback", 0}, {"wl_surface", 25}, {"wl_subcompositor", 5}, {"wl_subsurface", 3}, {"wl_buffer", 1}, {"org_kde_plasma_window", 25}, {"org_kde_kwin_shadow", 25},
                 {"org_kde_plasma_surface", 25}, {"org_kde_plasma_activation", 1}, {"org_kde_plasma_activation_feedback", 0}, {"zkde_screencast_unstable_v1", 4}, {"zkde_screencast_stream_unstable_v1", 1}, {"wl_output", 1}},
     .happens = desktopHappens},
    {.name = "colors",
     .globals = {&wl_compositor_interface, &wp_color_manager_v1_interface, &wp_color_representation_manager_v1_interface, &wp_alpha_modifier_v1_interface, &wp_content_type_manager_v1_interface,
                 &wp_tearing_control_manager_v1_interface, &wp_fractional_scale_manager_v1_interface},
     .weights = {{"wl_display", 0}, {"wl_registry", 0}, {"wl_compositor", 5}, {"wl_region", 0}, {"wl_callback", 0}, {"wl_surface", 25}, {"wl_buffer", 1}, {"wp_color_manager_v1", 25},
                 {"wp_image_description_creator_params_v1", 60}, {"wp_image_description_v1", 10}, {"wp_color_management_surface_v1", 20}, {"wp_color_representation_manager_v1", 5}},
     .happens = colorsHappen,
     .prepares = prepareColors},
    {.name = "outputs",
     .globals = {&wl_compositor_interface, &wl_output_interface, &wl_output_interface, &zxdg_output_manager_v1_interface, &kde_output_order_v1_interface, &wp_color_manager_v1_interface},
     .weights = {{"wl_display", 0}, {"wl_registry", 0}, {"wl_compositor", 5}, {"wl_region", 0}, {"wl_callback", 0}, {"wl_surface", 2}, {"wl_output", 5}, {"zxdg_output_manager_v1", 20}, {"zxdg_output_v1", 5},
                 {"kde_output_order_v1", 1}, {"wp_color_manager_v1", 5}, {"wp_color_management_output_v1", 10}, {"wp_image_description_creator_params_v1", 1}, {"wp_image_description_v1", 1}},
     .happens = outputsHappen},
};

static std::vector<uint32_t> text(const std::string &words)
{
    word(words);
    return std::exchange(requests, {});
}
// Adds the request with this name.
static void say(std::vector<uint32_t> &all, uint32_t object, std::string_view name, std::initializer_list<std::vector<uint32_t>> values = {})
{
    const Kind &kind = kinds.at(name.substr(0, name.find('.')));
    const auto request = std::ranges::find(kind.requests, name, &Request::name);
    const size_t start = all.size();
    all.insert(all.end(), {object, 0});
    for (const auto &value : values) {
        all.insert(all.end(), value.begin(), value.end());
    }
    all[start + 1] = uint32_t((all.size() - start) * 4 << 16) | request->number;
}

static uint32_t global(const Program &program, std::string_view name)
{
    const auto kind = kinds.find(name);
    const Object *it = kind == kinds.end() ? nullptr : any(program, &kind->second);
    return it ? it->id : 0;
}

// A few recipes for colors with what each of them needs, so that the rest of them matters.
static void prepareColors(int index)
{
    Program &program = programs[index];
    const uint32_t manager = global(program, "wp_color_manager_v1");
    for (int i = roll(4); i > 0 && manager; --i) {
        const uint32_t recipe = program.next++;
        say(requests, manager, "wp_color_manager_v1.create_parametric_creator", {{recipe}});
        say(requests, recipe, "wp_image_description_creator_params_v1.set_tf_named", {{uint32_t(oneOf({1, 2, 5, 11, 13}))}});
        say(requests, recipe, "wp_image_description_creator_params_v1.set_primaries_named", {{uint32_t(oneOf({1, 6}))}});
    }
}

// A few surfaces, most of them with a window, a popup or a small window, which want to appear.
static void prepareWindows(int index)
{
    Program &program = programs[index];
    const uint32_t surfaces = global(program, "wl_compositor"), shell = global(program, "xdg_wm_base"), small = global(program, "xx_pip_shell_v1");
    uint32_t parent = 0;
    for (int i = roll(4); i > 0 && surfaces && shell; --i) {
        const uint32_t surface = program.next, part = surface + 1, window = surface + 2;
        program.next += 3;
        say(requests, surfaces, "wl_compositor.create_surface", {{surface}}), say(requests, shell, "xdg_wm_base.get_xdg_surface", {{part, surface}});
        if (small && chance(15)) {
            say(requests, small, "xx_pip_shell_v1.get_pip", {{window, part}});
        } else if (parent && chance(40)) {
            const uint32_t positioner = program.next++;
            say(requests, shell, "xdg_wm_base.create_positioner", {{positioner}}), say(requests, positioner, "xdg_positioner.set_size", {{30, 20}}), say(requests, positioner, "xdg_positioner.set_anchor_rect", {{0, 0, 10, 10}});
            say(requests, part, "xdg_surface.get_popup", {{window, parent, positioner}});
        } else {
            say(requests, part, "xdg_surface.get_toplevel", {{window}}), parent = part;
        }
        say(requests, surface, "wl_surface.commit");
    }
}

// Three programs with everything there is, in its newest version, and a surface each. The numbers of the globals follow
// the order in the area, from 3 on, and then comes the surface.
static uint32_t fresh(std::string_view name)
{
    turnTo(*std::ranges::find(areas, name, [](const Area &it) { return std::string_view(it.name); }));
    plain = true;
    everythingAgain();
    plain = false;
    const uint32_t surface = 3 + area->globals.size();
    std::vector<uint32_t> all;
    say(all, 3, "wl_compositor.create_surface", {{surface}});
    for (const auto &side : sides) {
        for (int i = 0; i < Side::programs; ++i) {
            side->send(i, all, 0);
        }
    }
    return surface;
}

// Every way to hold the pointer, also with everything wrong at once.
static void everyHold()
{
    int tried = 0;
    const char *const names[]{"zwp_pointer_constraints_v1.lock_pointer", "zwp_pointer_constraints_v1.confine_pointer"};
    for (const char *name : names) {
        for (const char *before : {static_cast<const char *>(nullptr), names[0], names[1]}) {
            for (const uint32_t lifetime : {0u, 1u, 2u, 3u, UINT32_MAX}) {
                const uint32_t surface = fresh("holding"), pointer = surface + 1;
                std::vector<uint32_t> all;
                say(all, 5, "wl_seat.get_pointer", {{pointer}});
                if (before) {
                    say(all, 6, before, {{pointer + 1, surface, pointer, 0, 2}});
                }
                say(all, 6, name, {{pointer + 1 + (before != nullptr), surface, pointer, 0, lifetime}});
                for (const auto &side : sides) {
                    side->told.clear(), side->send(0, all, 0);
                }
                same(++tried);
            }
        }
    }
    printf("ways to hold the pointer: %d\n", tried);
}

// The places that a screen may just have, and those that it may not. Random programs hardly ever get this far.
static void everyPlace()
{
    uint32_t configuration = fresh("screens"), tried = 0;
    const uint32_t screen = 0xff000000;
    for (const auto &side : sides) {
        side->act(ScreenComes, {}), side->act(ScreenComes, {}); // one of them has to stay on
    }
    const uint32_t numbers[]{0, 5, 1000000, 1000001, INT_MAX, uint32_t(-1), uint32_t(-1000000), uint32_t(-1000001), uint32_t(INT_MIN)};
    for (const uint32_t enabled : {0, 1}) {
        for (const uint32_t x : numbers) {
            for (const uint32_t y : numbers) {
                std::vector<uint32_t> all;
                say(all, 4, "kde_output_management_v2.create_configuration", {{++configuration}}), say(all, configuration, "kde_output_configuration_v2.enable", {{screen, enabled}});
                say(all, configuration, "kde_output_configuration_v2.position", {{screen, x, y}}), say(all, configuration, "kde_output_configuration_v2.apply"), say(all, configuration, "kde_output_configuration_v2.destroy");
                for (const auto &side : sides) {
                    side->told.clear(), side->send(0, all, 0);
                }
                same(++tried);
            }
        }
    }
    printf("places of a screen: %d\n", tried);
}

// A surface in a surface in a surface. What the innermost one has committed waits with the middle one, when the program lets
// go of its org_kde_plasma_surface.
static void waitsFurtherUp()
{
    const uint32_t outer = fresh("desktop"), middle = outer + 1, inner = outer + 2, place = outer + 5;
    std::vector<uint32_t> all;
    say(all, 3, "wl_compositor.create_surface", {{middle}}), say(all, 3, "wl_compositor.create_surface", {{inner}});
    say(all, 15, "wl_subcompositor.get_subsurface", {{outer + 3, middle, outer}}), say(all, 15, "wl_subcompositor.get_subsurface", {{outer + 4, inner, middle}});
    say(all, 12, "org_kde_plasma_shell.get_surface", {{place, inner}}), say(all, place, "org_kde_plasma_surface.set_position", {{3, 4}});
    say(all, inner, "wl_surface.commit"), say(all, middle, "wl_surface.commit"), say(all, place, "org_kde_plasma_surface.destroy"), say(all, outer, "wl_surface.commit");
    for (const auto &side : sides) {
        side->told.clear(), side->send(0, all, 0);
    }
    same(1);
}

// What the original doesn't survive, or what it does is undefined.
// Panels that mostly do everything right, so that they live long enough to be shown, hidden and changed again and again.
static void longLives()
{
    int steps = 0, ended = 0;
    for (int life = 0; life < 4000; ++life) {
        const uint32_t surface = fresh("panels"), panel = surface + 1, buffer = surface + 2;
        std::vector<uint32_t> all;
        say(all, 4, "zwlr_layer_shell_v1.get_layer_surface", {{panel, surface, 0, uint32_t(roll(4))}, text("panel")});
        say(all, panel, "zwlr_layer_surface_v1.set_size", {{30, 30}}), say(all, surface, "wl_surface.commit");
        for (const auto &side : sides) {
            side->told.clear(), side->send(0, all, 0), side->newBuffer(0, buffer, {30, 30, true, 0});
        }
        const auto change = [&](std::string_view name, std::initializer_list<std::vector<uint32_t>> values) { say(all, panel, name, values); };
        bool shown = false;
        for (int step = 0; step < 30; ++step) {
            all.clear();
            switch (roll(9)) {
            case 0: change("zwlr_layer_surface_v1.set_size", {{uint32_t(chance(10) ? 0 : 20 + roll(3)), uint32_t(chance(10) ? 0 : 20 + roll(3))}}); break;
            case 1: change("zwlr_layer_surface_v1.set_anchor", {{uint32_t(roll(16))}}); break;
            case 2: change("zwlr_layer_surface_v1.set_exclusive_edge", {{uint32_t(oneOf({0, 0, 0, 1, 2, 4, 8}))}}); break;
            case 3: change("zwlr_layer_surface_v1.set_exclusive_zone", {{uint32_t(roll(4) - 1)}}); break;
            case 4: change("zwlr_layer_surface_v1.set_margin", {{uint32_t(roll(3)), uint32_t(roll(3)), uint32_t(roll(3)), uint32_t(roll(3))}}); break;
            case 5: change("zwlr_layer_surface_v1.set_keyboard_interactivity", {{uint32_t(roll(3))}}); break;
            case 6: change("zwlr_layer_surface_v1.set_layer", {{uint32_t(roll(4))}}); break;
            default:
                // It may show something only after it was told a size and said that it knows.
                if (!shown) {
                    for (const auto &side : sides) {
                        side->act(Configure, {0, 30, 30});
                    }
                    change("zwlr_layer_surface_v1.ack_configure", {{sides[0]->serial()}}), say(all, surface, "wl_surface.commit");
                }
                shown = !shown;
                say(all, surface, "wl_surface.attach", {{shown ? buffer : 0, 0, 0}});
            }
            if (chance(60)) {
                say(all, surface, "wl_surface.commit");
            }
            for (const auto &side : sides) {
                side->send(0, all, 0);
            }
            ++steps;
            if (!same(steps)) {
                return;
            }
            if (sides[0]->objects(0).empty()) {
                ++ended;
                break;
            }
        }
    }
    printf("lives of a panel: 4000, %d steps, %d ended with a mistake\n", steps, ended);
}

// Every odd part of a picture of 30 by 30, every odd size on the screen, and everything that is told about a shown picture.
static void everyPart()
{
    int tried = 0;
    const auto ask = [&](std::string_view name, const std::vector<uint32_t> &numbers) {
        const uint32_t surface = fresh("pictures"), part = surface + 1, buffer = surface + 2;
        std::vector<uint32_t> all;
        say(all, 4, "wp_viewporter.get_viewport", {{part, surface}}), say(all, part, name, {numbers});
        for (const auto &side : sides) {
            side->told.clear(), side->send(0, all, 0);
        }
        if (!sides[0]->objects(0).empty()) {
            all.clear(), say(all, surface, "wl_surface.attach", {{buffer, 0, 0}}), say(all, surface, "wl_surface.commit");
            for (const auto &side : sides) {
                side->newBuffer(0, buffer, {30, 30, true, 0}), side->send(0, all, 0);
            }
        }
        same(++tried);
    };
    const uint32_t places[]{uint32_t(-256), uint32_t(-1), 0, 128, 7680, 7681}, sizes[]{uint32_t(-256), uint32_t(-1), 0, 1, 256, 384, 7680};
    for (const uint32_t x : places) {
        for (const uint32_t y : places) {
            for (const uint32_t width : sizes) {
                for (const uint32_t height : sizes) {
                    ask("wp_viewport.set_source", {x, y, width, height});
                }
            }
        }
    }
    const uint32_t edges[]{0, 1, 2, 30, INT_MAX, uint32_t(-1), uint32_t(-2), uint32_t(INT_MIN)};
    for (const uint32_t width : edges) {
        for (const uint32_t height : edges) {
            ask("wp_viewport.set_destination", {width, height});
        }
    }
    for (int way = 0; way < 8; ++way) {
        for (const double when : {0., 1., 999999999., 1e9, 5e18}) {
            const uint32_t surface = fresh("pictures");
            std::vector<uint32_t> all;
            say(all, 5, "wp_presentation.feedback", {{surface, surface + 1}}), say(all, surface, "wl_surface.commit");
            for (const auto &side : sides) {
                side->told.clear(), side->send(0, all, 0), side->act(Present, {0, double(surface), when, 16666666, double(way)});
            }
            same(++tried);
        }
    }
    printf("parts of a picture: %d\n", tried);
}

static void onlyOurs()
{
    const auto expect = [](const char *what, bool alive) {
        if (!alive || sides[1]->objects(0).empty()) {
            printf("%s: ours ends the program for it\n", what), ++differences;
        }
    };
    fresh("writing");
    std::vector<uint32_t> all;
    sides[1]->act(Shrink, {100000}); // the file is as long as it was at first
    sides[1]->act(Assist, {});
    sides[1]->told.clear();
    say(all, 0xff000000, "zwp_input_method_context_v1.text_direction", {{1, 99}});
    say(all, 0xff000000, "zwp_input_method_context_v1.text_direction", {{2, 1}});
    sides[1]->send(0, all, 0);
    expect("an unknown direction", sides[1]->told.contains("textDirection"));

    const uint32_t picture = fresh("pictures") + 1;
    all.clear();
    sides[1]->told.clear();
    say(all, 6, "zwp_linux_dmabuf_v1.create_params", {{picture}});
    say(all, picture, "zwp_linux_buffer_params_v1.add", {{0, 0, 0, 0, 0}}), say(all, picture, "zwp_linux_buffer_params_v1.create", {{uint32_t(-1), uint32_t(-1), 0x34325258, 0}});
    sides[1]->send(0, all, 1);
    expect("a picture of a negative size", sides[1]->told.contains(": failed") && !sides[1]->told.contains("looks at"));

    const uint32_t configuration = fresh("screens") + 1, screen = 0xff000000;
    all.clear();
    sides[1]->act(ScreenComes, {});
    sides[1]->told.clear();
    say(all, 4, "kde_output_management_v2.create_configuration", {{configuration}}), say(all, configuration, "kde_output_configuration_v2.set_auto_rotate_policy", {{screen, 3}});
    say(all, configuration, "kde_output_configuration_v2.set_priority", {{screen, 1}}), say(all, configuration, "kde_output_configuration_v2.apply");
    sides[1]->send(0, all, 0);
    expect("an unknown rule for turning the screen", sides[1]->told.contains("priority 1") && !sides[1]->told.contains("autoRotationPolicy"));
    all.clear();
    sides[1]->told.clear();
    say(all, 4, "kde_output_management_v2.create_configuration", {{configuration + 1}});
    say(all, configuration + 1, "kde_output_configuration_v2.set_icc_profile_path", {{screen}, text("/dev/null")}), say(all, configuration + 1, "kde_output_configuration_v2.apply");
    sides[1]->send(0, all, 0);
    expect("a color profile that is no file", sides[1]->told.contains("Failed to open ICC profile"));

    const uint32_t surface = fresh("panels"), panel = surface + 1, positioner = surface + 2;
    all.clear();
    sides[1]->told.clear();
    say(all, 4, "zwlr_layer_shell_v1.get_layer_surface", {{panel, surface, 0, 2}, text("panel")}), say(all, surface, "wl_surface.destroy");
    say(all, panel, "zwlr_layer_surface_v1.set_size", {{10, 10}}), say(all, panel, "zwlr_layer_surface_v1.set_anchor", {{1}}), say(all, panel, "zwlr_layer_surface_v1.set_exclusive_edge", {{1}});
    say(all, panel, "zwlr_layer_surface_v1.set_exclusive_zone", {{10}}), say(all, panel, "zwlr_layer_surface_v1.set_margin", {{1, 2, 3, 4}});
    say(all, panel, "zwlr_layer_surface_v1.set_keyboard_interactivity", {{1}}), say(all, panel, "zwlr_layer_surface_v1.set_layer", {{3}}), say(all, 5, "xdg_wm_base.create_positioner", {{positioner}});
    sides[1]->send(0, all, 0);
    expect("a panel without its surface", true);

    const uint32_t window = fresh("memory") + 2, pool = window + 1, pixels = window + 2, icon = window + 3;
    all.clear();
    sides[1]->told.clear();
    say(all, 6, "xdg_wm_base.get_xdg_surface", {{window - 1, window - 2}}), say(all, window - 1, "xdg_surface.get_toplevel", {{window}}), say(all, 4, "wl_shm.create_pool", {{pool, 4096}});
    say(all, pool, "wl_shm_pool.create_buffer", {{pixels, 0, 16, 16, 64, 0}}), say(all, 7, "xdg_toplevel_icon_manager_v1.create_icon", {{icon}});
    say(all, icon, "xdg_toplevel_icon_v1.add_buffer", {{pixels, 0}}), say(all, 7, "xdg_toplevel_icon_manager_v1.set_icon", {{window, icon}});
    sides[1]->send(0, all, 1);
    expect("an icon of the scale 0", sides[1]->told.contains("customIconChanged"));
}

static void times()
{
    const auto both = [](const char *name, const auto &work) {
        double spent[2];
        for (int i = 0; i < 2; ++i) {
            sides[i]->quiet = true;
            spent[i] = nanoseconds([&]() { work(*sides[i]); });
            sides[i]->quiet = false;
        }
        printTimes(name, spent[0], spent[1]);
    };
    printTimesHeader();
    for (const auto &side : sides) {
        side->act(Shrink, {100000}); // each has its own file, which may be short after the rounds
    }

    uint32_t surface = fresh("clipboard"), device = surface + 1, source = surface + 2;
    std::vector<uint32_t> prepare, all;
    say(prepare, 5, "wl_data_device_manager.get_data_device", {{device, 4}});
    for (const auto &side : sides) {
        side->send(0, prepare, 0), side->send(1, prepare, 0);
        side->act(Focus, {0, double(surface)});
    }
    say(all, 5, "wl_data_device_manager.create_data_source", {{source}});
    say(all, source, "wl_data_source.offer", {text("text/plain")}), say(all, source, "wl_data_source.offer", {text("text/html")});
    say(all, device, "wl_data_device.set_selection", {{source, sides[0]->serial() + 1000000}});
    say(all, 0xff000000, "wl_data_offer.destroy"), say(all, source, "wl_data_source.destroy");
    both("something is copied", [&](Side &side) { side.send(0, all, 0); });
    both("the keyboard goes back and forth", [&](Side &side) { side.act(Focus, {1, double(surface)}), side.act(Focus, {0, double(surface)}); });

    surface = fresh("writing");
    const uint32_t field = surface + 1;
    prepare.clear(), all.clear();
    say(prepare, 6, "zwp_text_input_manager_v3.get_text_input", {{field, 4}});
    for (const auto &side : sides) {
        side->send(0, prepare, 0), side->send(1, prepare, 0);
        side->act(Focus, {0, double(surface)});
    }
    say(all, field, "zwp_text_input_v3.enable");
    say(all, field, "zwp_text_input_v3.set_surrounding_text", {text("The quick brown fox jumps over the lazy dog"), {5, 5}});
    say(all, field, "zwp_text_input_v3.set_content_type", {{3, 2}}), say(all, field, "zwp_text_input_v3.set_cursor_rectangle", {{10, 20, 2, 18}});
    say(all, field, "zwp_text_input_v3.commit");
    both("a field changes", [&](Side &side) { side.send(0, all, 0); });
    both("the keyboard goes to other fields", [&](Side &side) { side.act(Focus, {1, double(surface)}), side.act(Focus, {0, double(surface)}); });

    surface = fresh("holding");
    const uint32_t pointer = surface + 1, region = surface + 2, lock = surface + 3;
    prepare.clear(), all.clear();
    say(prepare, 5, "wl_seat.get_pointer", {{pointer}}), say(prepare, 3, "wl_compositor.create_region", {{region}}), say(prepare, region, "wl_region.add", {{0, 0, 100, 100}});
    for (const auto &side : sides) {
        side->send(0, prepare, 0);
    }
    say(all, 6, "zwp_pointer_constraints_v1.lock_pointer", {{lock, surface, pointer, region, 2}}), say(all, surface, "wl_surface.commit");
    say(all, lock, "zwp_locked_pointer_v1.set_cursor_position_hint", {{256, 256}}), say(all, surface, "wl_surface.commit");
    say(all, lock, "zwp_locked_pointer_v1.destroy"), say(all, surface, "wl_surface.commit");
    both("the pointer is locked", [&](Side &side) { side.send(0, all, 0); });

    surface = fresh("panels");
    const uint32_t panel = surface + 1;
    prepare.clear(), all.clear();
    say(prepare, 4, "zwlr_layer_shell_v1.get_layer_surface", {{panel, surface, 0, 2}, text("panel")});
    for (const auto &side : sides) {
        side->send(0, prepare, 0);
    }
    for (const uint32_t height : {30, 40}) {
        say(all, panel, "zwlr_layer_surface_v1.set_size", {{0, height}}), say(all, panel, "zwlr_layer_surface_v1.set_anchor", {{13}});
        say(all, panel, "zwlr_layer_surface_v1.set_exclusive_zone", {{height}}), say(all, surface, "wl_surface.commit");
    }
    both("a panel changes", [&](Side &side) { side.send(0, all, 0); });

    surface = fresh("screens");
    const uint32_t configuration = surface + 1, screen = 0xff000000;
    all.clear();
    for (const auto &side : sides) {
        side->act(ScreenComes, {});
    }
    say(all, 4, "kde_output_management_v2.create_configuration", {{configuration}}), say(all, configuration, "kde_output_configuration_v2.enable", {{screen, 1}});
    say(all, configuration, "kde_output_configuration_v2.position", {{screen, 0, 0}}), say(all, configuration, "kde_output_configuration_v2.scale", {{screen, 320}});
    say(all, configuration, "kde_output_configuration_v2.set_vrr_policy", {{screen, 1}}), say(all, configuration, "kde_output_configuration_v2.apply");
    say(all, configuration, "kde_output_configuration_v2.destroy");
    both("the screens are configured", [&](Side &side) { side.send(0, all, 0); });
    both("a screen moves", [&](Side &side) { side.act(ScreenChanges, {0, 0, 100, 0}), side.act(ScreenChanges, {0, 0, 0, 0}); });

    surface = fresh("pictures");
    const uint32_t making = surface + 1, picture = surface + 2, part = surface + 3, answer = surface + 4;
    all.clear();
    say(all, 6, "zwp_linux_dmabuf_v1.create_params", {{making}}), say(all, making, "zwp_linux_buffer_params_v1.add", {{0, 0, 400, 0, 0}});
    say(all, making, "zwp_linux_buffer_params_v1.create_immed", {{picture, 100, 100, 0x34325258, 0}}), say(all, making, "zwp_linux_buffer_params_v1.destroy");
    say(all, picture, "wl_buffer.destroy");
    both("a picture from the card", [&](Side &side) { side.send(0, all, 1); });
    prepare.clear(), all.clear();
    say(prepare, 4, "wp_viewporter.get_viewport", {{part, surface}});
    for (const auto &side : sides) {
        side->send(0, prepare, 0);
    }
    say(all, part, "wp_viewport.set_source", {{256, 256, 512, 512}}), say(all, part, "wp_viewport.set_destination", {{50, 50}});
    say(all, 5, "wp_presentation.feedback", {{surface, answer}}), say(all, surface, "wl_surface.commit");
    both("part of a picture is shown", [&](Side &side) { side.send(0, all, 0), side.act(Present, {0, double(surface), 1e15, 16666666, 0}); });

    surface = fresh("input");
    prepare.clear();
    say(prepare, 5, "wl_seat.get_keyboard", {{surface + 1}}), say(prepare, 5, "wl_seat.get_pointer", {{surface + 2}});
    for (const auto &side : sides) {
        side->send(0, prepare, 0), side->act(Focus, {0, double(surface)}), side->act(Point, {0, double(surface), 10, 10});
    }
    both("a key is pressed and released", [&](Side &side) { side.act(Key, {30, 1}), side.act(Key, {30, 0}); });
    both("the pointer moves", [&](Side &side) { side.act(Move, {11, 12, 0}), side.act(Frame, {0}), side.act(Move, {12, 11, 0}), side.act(Frame, {0}); });

    surface = fresh("windows");
    prepare.clear(), all.clear();
    say(prepare, 6, "xdg_wm_base.get_xdg_surface", {{surface + 1, surface}}), say(prepare, surface + 1, "xdg_surface.get_toplevel", {{surface + 2}}), say(prepare, surface, "wl_surface.commit");
    for (const auto &side : sides) {
        side->send(0, prepare, 0);
    }
    both("a window gets another size", [&](Side &side) {
        std::vector<uint32_t> known;
        side.act(Window, {0, 0, 300, 200, 4});
        say(known, surface + 1, "xdg_surface.ack_configure", {{side.serial()}}), say(known, surface + 1, "xdg_surface.set_window_geometry", {{0, 0, 300, 200}}), say(known, surface, "wl_surface.commit");
        side.send(0, known, 0);
    });

    surface = fresh("memory");
    all.clear();
    say(all, 4, "wl_shm.create_pool", {{surface + 1, 100000}}), say(all, surface + 1, "wl_shm_pool.create_buffer", {{surface + 2, 0, 100, 100, 400, 0}});
    say(all, surface + 1, "wl_shm_pool.destroy"), say(all, surface + 2, "wl_buffer.destroy");
    both("a picture from memory", [&](Side &side) { side.send(0, all, 1); });

    surface = fresh("desktop");
    prepare.clear();
    say(prepare, 4, "org_kde_plasma_window_management.get_window", {{surface + 1, 1}});
    for (const auto &side : sides) {
        side->act(Task, {0}), side->send(0, prepare, 0), side->send(1, prepare, 0);
    }
    both("the panel hears of a title", [&](Side &side) { side.act(Task, {3, 0, 1}), side.act(Task, {3, 0, 2}); });

    surface = fresh("colors");
    all.clear();
    say(all, 4, "wp_color_manager_v1.create_parametric_creator", {{surface + 1}}), say(all, surface + 1, "wp_image_description_creator_params_v1.set_tf_named", {{11}});
    say(all, surface + 1, "wp_image_description_creator_params_v1.set_primaries_named", {{6}}), say(all, surface + 1, "wp_image_description_creator_params_v1.set_luminances", {{50, 10000, 203}});
    say(all, surface + 1, "wp_image_description_creator_params_v1.set_max_cll", {{1000}}), say(all, surface + 1, "wp_image_description_creator_params_v1.create", {{surface + 2}});
    say(all, surface + 2, "wp_image_description_v1.destroy");
    both("a picture's colors", [&](Side &side) { side.send(0, all, 0); });

    fresh("outputs");
    both("a screen gets another scale", [&](Side &side) { side.act(Show, {0, 0, 0, 0, 1.25}), side.act(Show, {0, 0, 0, 0, 2}); });
}

int main(int argc, char **argv)
{
    qputenv("QT_QPA_PLATFORM", "offscreen"); // icons need one
    QGuiApplication app(argc, argv);
    QLoggingCategory::setFilterRules(QStringLiteral("kf.i18n.warning=false")); // nobody loads translations here
    wl_log_set_handler_server([](const char *, va_list) { }); // or every mistake of a program gets a line
    static QSignalSpyCallbackSet spy{[](QObject *from, int signal, void **values) {
        if (current && QThread::isMainThread()) { // icons are written by another one
            current->heard(from, signal, values);
        }
    }, nullptr, nullptr, nullptr};
    qt_register_signal_spy_callbacks(&spy);
    if (const char *seed = getenv("SEED")) { // other programs than always
        dice.seed(atoi(seed));
    }
    const int rounds = argc > 1 ? atoi(argv[1]) : 300000;
    for (const Area &it : areas) {
        if (argc < 3 || !strcmp(argv[2], it.name)) {
            run(it, rounds);
        }
    }
    if (argc < 3 || !strcmp(argv[2], "screens")) {
        everyPlace();
    }
    if (argc < 3 || !strcmp(argv[2], "holding")) {
        everyHold();
    }
    if (argc < 3 || !strcmp(argv[2], "pictures")) {
        everyPart();
    }
    if (argc < 3 || !strcmp(argv[2], "panels")) {
        longLives();
    }
    if (argc < 3 || !strcmp(argv[2], "desktop")) {
        waitsFurtherUp();
    }
    onlyOurs();
    times();
    sides[0].reset(), sides[1].reset();
    qt_register_signal_spy_callbacks(nullptr);
    printf("differences: %d\n", differences);
    return differences != 0;
}
