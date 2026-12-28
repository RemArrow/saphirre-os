# SPDX-FileCopyrightText: 2026 The Saphirre OS authors
# SPDX-License-Identifier: GPL-3.0-or-later
# Sourced by compare.sh. The whole files, with a made-up libei and D-Bus and stand-ins for everything of KWin's.
mkdir -p "$out"/{core,utils,remote,original/remote}
for file in config-{eis,kwin}.h core/{inputbackend,inputdevice,output}.h cursor.h input.h input_event.h input_event_spy.h inputcapture_logging.h inputmethod.h keyboard_input.h keyboard_layout.h libeis_logging.h main.h \
  main_wayland.h pointer_input.h utils/ramfile.h workspace.h xkb.h KGlobalAccel KLocalizedString QAction QDBus{Connection,Context,Message,MetaType,ObjectPath,ServiceWatcher,UnixFileDescriptor}; do
  echo '#include "remote-world.h"' > "$out/$file"
done
files=(eisbackend eiscontext eisdevice eisinputcapture eisinputcapturefilter eisinputcapturemanager)
for file in "${files[@]}"; do
  command cp -f "$ours/plugins/eis/$file".{h,cpp} "$out/remote/"
  git -C "$ROOT" archive "$original:facet/src/plugins/eis" "$file".{h,cpp} | tar -x -C "$out/original/remote"
done
command cp -f "$ours/plugins/eis/eisseat".{h,cpp} "$out/remote/"
# For all of these, see remote.cpp.
sed -i -e '/^EisDevice::~EisDevice()/,/^}/s/^    eis_device_remove(m_device);/    eis_device_set_user_data(m_device, nullptr);\n&/' \
  -e 's/(quint32 key : std::as_const(pressedKeys))/(quint32 key : QSet<quint32>(pressedKeys))/' "$out/original/remote/eisdevice.cpp"
sed -i '/case EIS_EVENT_DEVICE_CLOSED/,/break;/s/^            if (device == m_pointer) {/            if (device != m_pointer \&\& device != m_keyboard \&\& device != m_absoluteDevice) {\n                break;\n            } else if (device == m_pointer) {/' "$out/original/remote/eisinputcapture.cpp"
sed -i -e '/^void EisDevice::changeDevice(/,/^}/s/^{$/{\n    releasePressedAndTouches();/' \
  -e 's/^    pressedButtons.clear();$/    if (!pressedButtons.empty()) {\n        Q_EMIT pointerFrame(this);\n    }\n&/' \
  -e 's/^    std::optional<Xkb::KeyCode> keyCode = .*$/&\n    if (!keyCode \&\& keyState == KeyboardKeyState::Pressed) {\n        for (quint32 key : QSet<quint32>(pressedKeys)) {\n            sendKey(key, KeyboardKeyState::Released);\n        }\n    }/' \
  -e '/^        input()->keyboard()->xkb()->reconfigure();$/{n;s/.*/&\n        for (uint32_t key : input()->keyboard()->pressedKeys()) {\n            xkb_state_update_key(state, key + 8, XKB_KEY_DOWN);\n        }\n&/}' "$out/original/remote/eisdevice.cpp"
sed -i '/case EIS_EVENT_BUTTON_BUTTON:/,/^        }$/s/continue;/break;/' "$out/original/remote/eiscontext.cpp"
sed -i 's/std::chrono::milliseconds/std::chrono::microseconds/' "$out/original/remote/eisinputcapturefilter.cpp"
sed -i -e 's/^        m_serviceWatcher->removeWatchedService(service);$/        if (m_inputCaptures.empty()) {\n            input()->uninstallInputEventSpy(m_barrierSpy.get());\n        }\n&/' \
  -e '/^void EisInputCaptureManager::deactivate(/,/^}/s/^{$/{\n    world.ending();/' "$out/original/remote/eisinputcapturemanager.cpp"
sed -i '/case EIS_EVENT_CLIENT_DISCONNECT:/,/return;/s/^\( *\)eis_event_unref(event);$/\1if (m_manager->activeCapture() == this) {\n\1    m_manager->deactivate();\n\1}\n&/' "$out/original/remote/eisinputcapture.cpp"
mended() { [[ $(grep -c "$2" "$out/original/remote/$1.cpp") == "$3" ]] || die "the original is not what it was"; }
mended eisdevice 'user_data(m_device, nullptr)\|QSet<quint32>(pressedKeys)\|pointerFrame(this)\|^    releasePressedAndTouches();\|key + 8' 8
mended eisinputcapture 'device != m_pointer &&\|m_manager->deactivate();$' 2
mended eiscontext '                    break;' 2
mended eisinputcapturefilter 'milliseconds' 0
mended eisinputcapturemanager 'world.ending\|uninstallInputEventSpy' 4
printf '#define MAKE_SIDE makeBefore\n#include "remote-side.h"\n' > "$out/original/remote/side.cpp"
sed 's/makeBefore/makeAfter/' "$out/original/remote/side.cpp" > "$out/remote/side.cpp"
new='' old=''
for file in "${files[@]}" side moc_world; do old+=" remote/$file.cpp" here+=" remote/$file.cpp"; done
here+=' remote/eisseat.cpp'
inside='
  flags+=" $(pkg-config --cflags libeis-1.0 xkbcommon)"
  for side in "" original/; do
    moc() { /usr/lib/qt6/moc $([[ -z $side ]] || echo -DKWin=Original) "$@"; }
    moc /src/tests/facet/remote-world.h -o "${side}remote/moc_world.cpp"
    for file in eisbackend eisdevice eisinputcapture eisinputcapturemanager; do moc "${side}remote/$file.h" -o "${side}remote/moc_$file.cpp"; echo "#include \"moc_$file.cpp\"" >> "${side}remote/$file.cpp"; done
  done
  eval "one_$(declare -f start)"
  start() { local own=; [[ ${*: -1} != original/* ]] || own=original/; one_start -I"${own}remote" "$@"; }'
