# What tests/facet/asks.cpp needs, for tests/facet/compare.sh.
# Without Qt's own checks, as in the package: a rectangle of a script can be larger than any number.
new=core/rect.cpp here=moc_rect.cpp inside='flags="$flags -DQT_NO_DEBUG"; /usr/lib/qt6/moc /src/facet/src/core/rect.h -o moc_rect.cpp'
git -C "$ROOT" archive "$original:facet/src" scripting | tar -x -C "$out/original"
for side in old new; do
  from="$ours/scripting"; [[ $side == new ]] || from="$out/original/scripting"
  body='/^{/,/^}/{/^{/d;/^}/d;p}'
  { [[ $side == old ]] || { sed -n '/^class ScriptHooks/,/^};/p' "$from/scripthooks.h"; sed -n '/^ScriptHooks::ScriptHooks(/,/^} \/\/ namespace/{/^} \/\/ namespace/!p}' "$from/scripthooks.cpp"; }
    sed -n '/^static Q[A-Za-z]* scriptValueTo/,/^}/p; /^template<typename T, typename Number>/,/^}/p; /^template<typename From, typename To>/,/^}/p; /^static const QString s_x/p' "$from/scripting.cpp"
    echo 'static void converters() {'
    sed -n '/^KWin::Script::Script(/,/^}/p' "$from/scripting.cpp" | sed -n "$body"
    sed -n '/^KWin::Scripting::Scripting()/,/^}/p' "$from/scripting.cpp" | sed -n "$body" | sed '/m_qmlEngine->setProperty/,$d'
    echo '}'; } | sed 's/KWin:://g' > "$out/asks-$side-first.inc"
  { sed -n '/^[a-zA-Z<> *:]*KWin::Script::\(callDBus\|register[A-Za-z]*\|unregister[A-Za-z]*\|actionsForUserActionMenu\|slotBorderActivated\|scriptValueToAction\|create[A-Z][a-z]*\|menuEntry\)(/,/^}/p' "$from/scripting.cpp"
    sed -n '/^static void \*grabber(/,/^}/p
      /^[a-zA-Z ]* \**ScriptedEffect::\(isGrabbed\|grab\|ungrab\|registerShortcut\|borderActivated\|register[A-Za-z]*Edge\|unregister[A-Za-z]*Edge\|setUniform\)(/,/^}/p' "$from/scriptedeffect.cpp"
    sed -n '/^ScreenEdgeHandler::ScreenEdgeHandler(/,/^}/p; /^template<typename T>/p; /^\(void\|bool\) ScreenEdgeHandler::/,/^}/p' "$from/screenedgehandler.cpp"
    sed -n '/^static bool is\(Usable\|Here\)(/,/^}/p
      /^[a-zA-Z<> *:]*WorkspaceWrapper::\(setCurrentDesktop\|currentDesktopForScreen\|setCurrentDesktopForScreen\|clientArea\|removeDesktop\|moveDesktop\|windowAt\|sendClientToScreen\)(/,/^}/p
      /WorkspaceWrapper::tilingForScreen(const QString/,/^}/p' "$from/workspace_wrapper.cpp"; } | sed 's/KWin:://g' > "$out/asks-$side.inc"
  sed -n '/^static int freeId(/,/^}/p; /^template<typename AnyScript>/p
    /^[a-zA-Z<> *:]*KWin::Scripting::\(start\|isScriptLoaded\|findScript\|unloadScript\|runScripts\|scriptDestroyed\|load\|loadScript\|loadDeclarativeScript\)(/,/^}/p' "$from/scripting.cpp" | sed 's/KWin:://g' > "$out/asks-$side-loading.inc"
done
# What we have repaired
sed -i 's|: it\.value())|: QJSValueList(it.value()))|; s|std::as_const(m_userActionsMenuCallbacks)|QJSValueList(m_userActionsMenuCallbacks)|; s|Q_UNREACHABLE();|break;|' "$out/asks-old.inc"
sed -i 's|const int id = scripts.size();|int id = scripts.size(); while (std::ranges::contains(scripts, id, \&AbstractScript::scriptId)) { ++id; }|' "$out/asks-old-loading.inc"
