# SPDX-FileCopyrightText: 2026 The Saphirre OS authors
# SPDX-License-Identifier: GPL-3.0-or-later
# Sourced by compare.sh. Use KDE's actual callbacks with stand-ins for processes, timers and buses.
locker=${KDE_SRC:-$MAIN/kde-src}/kscreenlocker-6.8.4
[[ -r $locker/ksldapp.cpp ]] || die "Missing $locker"
callback() {
  echo "void $2 {"
  sed -n "/connect(.*$1, this, /,/^ *});$/{ /connect(/d; /^ *});$/d; p; }" "$locker/ksldapp.cpp"
  echo '}'
}
{
  callback 'idleTimeSignal' 'idle(int identifier)'
  callback 'finishedSignal' 'finished(int exitCode, QProcess::ExitStatus exitStatus)'
  callback 'LogindIntegration::requestUnlock' 'requestUnlock()'
  callback 'LogindIntegration::prepareForSleep' 'sleep(bool goingToSleep)'
  callback 'QAction::triggered' 'shortcut()'
  sed -n '/^\(void\|bool\|uint\) KSldApp::\(configure\|lock\|doUnlock\|isInhibited\|startLockProcess\|userActivity\|activeTime\|endGraceTime\|isGraceTime\|unlock\|inhibit\|uninhibit\|updateIdleTimeout\|solidSuspend\)(/,/^}/p' "$locker/ksldapp.cpp"
  sed -n '/^\(uint\|void\) Interface::\(Inhibit\|UnInhibit\|serviceUnregistered\)(/,/^}/p' "$locker/interface.cpp"
} | sed -E '/qCDebug|qCWarning|KNotification::event/d; s/KSldApp::self\(\)->//g; s/KSldApp::|Interface:://g; s/kill\(m_lockProcess->processId\(\), SIGUSR1\)/signalChild()/; s/auto greeterPath = KLibexec.*/QString greeterPath;/; /if \(!QFile::exists\(greeterPath\)\)/,+2d' > "$out/locker.inc"
sed -n '/^static const QMap/,/^};/p' "$locker/globalaccel.cpp" > "$out/allowed.inc"
sed -n '/^    const int keyCodeQt/,/^    const QKeySequence seq/p' "$locker/globalaccel.cpp" > "$out/key.inc"
