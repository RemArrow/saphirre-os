# SPDX-FileCopyrightText: 2026 The Saphirre OS authors
# SPDX-License-Identifier: GPL-3.0-or-later
# Sourced by compare.sh. Cuts the functions out of both sides, and the numbers of all enums out of the headers. Text fields,
# windows and devices are stand-ins that write down what they are told.
git -C "$ROOT" archive "$original:facet/src" inputmethod.{cpp,h} inputpanelv1window.{cpp,h} tabletmodemanager.{cpp,h} idledetector.{cpp,h} \
  idle_inhibition.cpp wayland/textinput_v{2,3}.h | tar -x -C "$out/original"
values() { sed -n "/^ *enum class $1\b.*{\$/,/^ *};/p" "$2"; }
{ values KeyboardKeyState "$out/original/core/inputdevice.h"; values SwitchState "$out/original/core/inputdevice.h"; } > "$out/states.inc"
{ values UpdateReason "$out/original/wayland/textinput_v2.h"; values PreeditHint "$out/original/wayland/textinput_v3.h"; } > "$out/fields.inc"
"$ROOT/tools/ns.sh" cat /usr/share/wayland-protocols/unstable/text-input/text-input-unstable-v1.xml |
  sed -nE '/<enum name="preedit_style"/,/<\/enum>/s/.*<entry name="([^"]+)" value="([0-9]+)".*/preedit_style_\1 = \2,/p' > "$out/styles.inc"
for side in old new; do
  from="$ours"; [[ $side == new ]] || from="$out/original"
  # The bodies of what is connected to timers, the program and its window, without the messages for the journal.
  inner() { echo "void InputMethod::$1 {"; sed -n "$2" "$from/inputmethod.cpp" | sed '/qWarning/d'; echo '}'; }
  {
    echo 'struct Modes {'
    values Mode "$from/inputpanelv1window.h"; values ConfiguredMode "$from/tabletmodemanager.h"; values OperatingMode "$from/idledetector.h"
    echo '};'
    echo '#include "method-world.h"'
    sed -n '/^class KWIN_EXPORT InputMethod :/,/^};/p' "$from/inputmethod.h" |
      sed -E 's/class KWIN_EXPORT InputMethod : public QObject/struct InputMethod/
        /Q_OBJECT|Q_ENUM|^    InputMethod\(\);|~InputMethod|^private|^Q_SIGNALS/d
        s/QPointer<([^>]+)> ([a-zA-Z_]+);/Handle<\1> \2;/
        s/QTimer m_inputMethodCrashTimer/Timer m_inputMethodCrashTimer/
        s/^    void init\(\);/    void init(); void quiet(); void closed(); void finish(QProcess::ExitStatus exitStatus);/'
    echo '#include "method-signals.inc"'
    inner 'init()' '/m_inputMethodCrashTimer.setInterval/p'
    inner 'quiet()' '/&QTimer::timeout, this/,/^    });/{//!p}'
    inner 'closed()' '/connect(m_panel, &Window::closed/,/^    });/{//!p}'
    inner 'finish(QProcess::ExitStatus exitStatus)' '/if (exitStatus == QProcess::CrashExit)/,/^        }$/p'
    sed -nE '/^(void|bool) InputPanelV1Window::(allow|show|hide|maybeShow|handleMapped|handleUnmapped|wasUnmapped)\(/,/^}/p' "$from/inputpanelv1window.cpp"
    sed -nE '/^struct TextClients$/,/^};/p; /^static Facet::KeyboardRoom room\(/,/^}/p
      /^(bool|void|RectF) InputMethod::(show|hide|forceActivate|refreshActive|shouldShowOnActive|isActive|setActive|setPanel|setTrackedWindow|handleFocusedSurfaceChanged|updateVisible|updateInputPanelState|cursorRectangle|commitPendingText|resetPendingPreedit|sendText|commitString|setPreedit[A-Za-z]+|deleteSurroundingText|keysymReceived|key|forwardKeySym|forwardModifiers|installKeyboardGrab|adoptInputMethodContext|stateCommitted|textInputInterface[A-Za-z0-9]+|contentTypeChanged|surroundingTextChanged)\(/,/^}/p' "$from/inputmethod.cpp" |
      sed '/connect(m_panel, &Window::closed/,/^    });/d; s/^    connect(m_panel, &InputPanelV1Window::modeChanged.*/    m_panel->listener = this;/; /connect(\|qCWarning\|qCDebug\|Q_ASSERT/d'
    sed -nE '/^void IdleDetector::(activity|setInhibited|markAsIdle|markAsResumed)\(/,/^}/p; /^void IdleInhibition::update\(/,/^}/p' "$from"/{idledetector,idle_inhibition}.cpp
    sed -nE '/^static (bool blocksTabletMode|Facet::TabletDevice tabletDevice)\(/,/^}/p; /^class TabletMode.*Spy :/,/^};/p
      /^(void|bool) (KWin::)?TabletModeManager::(refreshSettings|setIsTablet|setTabletModeAvailable|effectiveTabletMode|isTabletModeAvailable)\(/,/^}/p' "$from/tabletmodemanager.cpp" |
      sed -E 's/ : public QObject.*//; s/ : QObject\(parent\)/ /; s/, m_parent\(parent\)/: m_parent(parent)/; s/ override//; /connect\(|KSharedConfig|KConfigGroup/d
        s/KWin::TabletModeManager/TabletModeManager/; s/cg.readPathEntry.*/settingValue;/; s/qobject_cast<LibInput::Device \*>\(device\)/device->native()/'
  } > "$out/method-$side.inc"
done
