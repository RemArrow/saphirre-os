#!/usr/bin/env bash
# Put our versions of KDE's background services into DEST. Used by the package and by tools/preview.sh.
#   install.sh DEST [FOLDER WITH THE PROGRAMS]
# KDE's stay installed and untouched. Its units start ours instead, until this package is removed.
set -euo pipefail
dest="$1" programs="${2:-/work/target/release}" here="$(dirname "${BASH_SOURCE[0]}")"
for name in gmenudbusmenuproxy kaccess kactivitymanagerd knighttimed ksmserver ksystemstats polkit-agent xembedsniproxy; do
  install -Dm755 "$programs/saphirre-$name" "$dest/usr/lib/saphirre/$name"
  mkdir -p "$dest/usr/lib/systemd/user/plasma-$name.service.d"
  printf '[Service]\nExecStart=\nExecStart=/usr/lib/saphirre/%s\n' "$name" > "$dest/usr/lib/systemd/user/plasma-$name.service.d/saphirre.conf"
done
# Icons, menus, beeps and settings of X11 programs. Each of these would start Xwayland at every login.
install -Dm644 "$here/x11/saphirre-x11.service" "$dest/usr/lib/systemd/user/saphirre-x11.service"
install -Dm755 "$here/x11/start.sh" "$dest/etc/xdg/Xwayland-session.d/50-saphirre"
for name in plasma-gmenudbusmenuproxy plasma-kaccess plasma-xembedsniproxy xsettingsd; do
  mkdir -p "$dest/usr/lib/systemd/user/$name.service.d"
  printf '[Unit]\nConditionPathExists=%%t/saphirre-x11\n' > "$dest/usr/lib/systemd/user/$name.service.d/only-with-x11.conf"
done
# It ends if there are no settings yet.
printf '\n[Service]\nRestart=on-failure\nRestartSec=1\n' >> "$dest/usr/lib/systemd/user/xsettingsd.service.d/only-with-x11.conf"
# Only runs while somebody is asked for a password.
install -Dm755 "$programs/saphirre-polkit-window" "$dest/usr/lib/saphirre/polkit-window"
# In place of kded6, with the windows that it opens and the program for modules of other packages.
for name in modules guests ask-window menu-window space-window; do
  install -Dm755 "$programs/saphirre-$name" "$dest/usr/lib/saphirre/$name"
done
# The modules start these in place of kconf_update and "kded6 --check": new names for old settings, and the list of programs.
for name in settings-update program-cache; do install -Dm755 "$programs/saphirre-$name" "$dest/usr/lib/saphirre/$name"; done
# People and packages call the second one by KDE's name. It still starts KDE's for a few odd files and languages.
mkdir -p "$dest/usr/local/bin"
ln -sf /usr/lib/saphirre/program-cache "$dest/usr/local/bin/kbuildsycoca6"
mkdir -p "$dest/usr/lib/systemd/user/plasma-kded6.service.d"
# Programs that start with the session look for the tray. At the end, first the modules and then the settings have five seconds.
printf '[Unit]\nBefore=xdg-desktop-autostart.target\n\n[Service]\nExecStart=\nExecStart=/usr/lib/saphirre/modules\nTimeoutStopSec=15\n' > "$dest/usr/lib/systemd/user/plasma-kded6.service.d/saphirre.conf"
# The bus starts these when somebody calls them. It looks in /usr/local/share before /usr/share, where KDE's are.
mkdir -p "$dest/usr/local/share/dbus-1/services"
on_bus() { printf '[D-BUS Service]\nName=%s\nExec=/usr/lib/saphirre/%s\n' "$1" "$2" > "$dest/usr/local/share/dbus-1/services/$1.service"; }
install -Dm755 "$programs/saphirre-shutdown" "$dest/usr/lib/saphirre/shutdown"
on_bus org.kde.Shutdown shutdown
# It lets this write down which programs are open. At the next login, this starts those again that don't know about sessions.
install -Dm755 "$programs/saphirre-last-session" "$dest/usr/lib/saphirre/last-session"
restore='app-org.kde.plasma\x2dfallback\x2dsession\x2drestore@autostart.service'
mkdir -p "$dest/usr/lib/systemd/user/$restore.d" "$dest/usr/lib/systemd/user/plasma-restoresession.service.d"
printf '[Service]\nExecStart=\nExecStart=/usr/lib/saphirre/last-session restore\n' > "$dest/usr/lib/systemd/user/$restore.d/saphirre.conf"
# KDE's unit asks with a program of Qt's, from the tools for developers.
printf '[Service]\nExecStart=\nExecStart=-/usr/bin/busctl --user call org.kde.ksmserver /KSMServer org.kde.KSMServerInterface restoreSession\n' > "$dest/usr/lib/systemd/user/plasma-restoresession.service.d/saphirre.conf"
# Asks before that. The compositor knows it by this name.
install -Dm755 "$programs/saphirre-logout-window" "$dest/usr/lib/saphirre/ksmserver-logout-greeter"
on_bus org.kde.LogoutPrompt ksmserver-logout-greeter
# Asks which screens to use, in place of KScreen's.
install -Dm755 "$programs/saphirre-screens-window" "$dest/usr/lib/saphirre/kscreen_osd_service"
on_bus org.kde.kscreen.osdService kscreen_osd_service
# In place of KDE's splash screen. The compositor knows it by this name, and the settings start it by this name.
install -Dm755 "$programs/saphirre-splash" "$dest/usr/lib/saphirre/ksplashqml"
mkdir -p "$dest/usr/lib/systemd/user/plasma-ksplash.service.d" "$dest/usr/local/bin"
printf '[Service]\nExecStart=\nExecStart=/usr/lib/saphirre/ksplashqml\n' > "$dest/usr/lib/systemd/user/plasma-ksplash.service.d/saphirre.conf"
ln -sf /usr/lib/saphirre/ksplashqml "$dest/usr/local/bin/ksplashqml"
# The search field that Alt+Space opens. The first one who needs it starts it, by the bus or by its name.
install -Dm755 "$programs/saphirre-krunner" "$dest/usr/lib/saphirre/krunner"
mkdir -p "$dest/usr/lib/systemd/user/plasma-krunner.service.d"
printf '[Service]\nExecStart=\nExecStart=/usr/lib/saphirre/krunner --daemon\n' > "$dest/usr/lib/systemd/user/plasma-krunner.service.d/saphirre.conf"
printf '[D-BUS Service]\nName=org.kde.krunner\nExec=/usr/lib/saphirre/krunner --daemon\nSystemdService=plasma-krunner.service\n' > "$dest/usr/local/share/dbus-1/services/org.kde.krunner.service"
ln -sf /usr/lib/saphirre/krunner "$dest/usr/local/bin/krunner"
# KDE's small tools. It is one program, which looks at the name it is called by.
install -Dm755 "$programs/saphirre-tools" "$dest/usr/lib/saphirre/tools"
for name in kquitapp6 kreadconfig6 kwriteconfig6 plasma-apply-{colorscheme,cursortheme,desktoptheme,lookandfeel,wallpaperimage} plasma_waitforname; do
  ln -sf /usr/lib/saphirre/tools "$dest/usr/local/bin/$name"
done
# Shows and changes the screens from a terminal. It looks at its name, too.
install -Dm755 "$programs/saphirre-screen-tools" "$dest/usr/lib/saphirre/screen-tools"
for name in kscreen-{console,doctor}; do ln -sf /usr/lib/saphirre/screen-tools "$dest/usr/local/bin/$name"; done
# What opens files and links, starts programs and empties the trash, called by its name as well. What it can't do itself it
# leaves to KDE's in /usr/bin.
install -Dm755 "$programs/saphirre-open" "$dest/usr/lib/saphirre/open"
for name in k{broadcastnotification,info,trash6} kde-{inhibit,systemd-start-condition} {kde-open,kdecp,kdemv,kioclient,kmimetypefinder,kstart}{,5} plasma-open-settings; do
  ln -sf /usr/lib/saphirre/open "$dest/usr/local/bin/$name"
done
# In place of kiod6. KDE's module for phones needs a library in C, so it stays.
install -Dm755 "$programs/saphirre-kiod" "$dest/usr/lib/saphirre/kiod"
for name in org.kde.{kpasswdserver6,kssld6,kioexecd6}; do on_bus "$name" kiod; done
on_bus org.kde.kmtpd5 "guests --only kf6/kiod/kmtpd"
# In place of ksecretd and kwalletd6. The login starts it, so that the wallet opens with the same password.
install -Dm755 "$programs/saphirre-wallet" "$dest/usr/lib/saphirre/wallet"
for name in org.freedesktop.secrets org.freedesktop.impl.portal.desktop.kwallet org.kde.{kwalletd5,kwalletd6,secretservicecompat}; do on_bus "$name" wallet; done
for name in plasmalogin plasmalogin-autologin; do install -Dm644 "$here/pam/$name" "$dest/etc/pam.d/$name"; done
printf '[D-BUS Service]\nName=org.kde.kded6\nExec=/usr/lib/saphirre/modules\nSystemdService=plasma-kded6.service\n' > "$dest/usr/local/share/dbus-1/services/org.kde.kded6.service"
# In place of baloo_file. The disk and the processor are for whoever is in a hurry.
install -Dm755 "$programs/saphirre-search" "$dest/usr/lib/saphirre/search"
mkdir -p "$dest/usr/lib/systemd/user/kde-baloo.service.d"
# Its unit asks with KDE's program whether files may be searched, by the full path. Ours answers the same, without Qt.
printf '[Service]\nExecCondition=\nExecCondition=/usr/local/bin/kde-systemd-start-condition --condition "baloofilerc:Basic Settings:Indexing-Enabled:true"\nExecStart=\nExecStart=/usr/lib/saphirre/search\nNice=19\nCPUSchedulingPolicy=batch\nIOSchedulingClass=idle\nRestart=on-failure\n' > "$dest/usr/lib/systemd/user/kde-baloo.service.d/saphirre.conf"
printf '[D-BUS Service]\nName=org.kde.baloo\nExec=/usr/lib/saphirre/search\nSystemdService=kde-baloo.service\n' > "$dest/usr/local/share/dbus-1/services/org.kde.baloo.service"
# It is also the commands around the search. It looks at the name that it's started with.
for name in baloosearch6 balooctl6 balooshow6; do ln -sf /usr/lib/saphirre/search "$dest/usr/local/bin/$name"; done
# In place of baloorunner. Somebody waits for this one.
mkdir -p "$dest/usr/lib/systemd/user/plasma-baloorunner.service.d"
printf '[Service]\nExecStart=\nExecStart=/usr/lib/saphirre/search launcher\nSlice=session.slice\n' > "$dest/usr/lib/systemd/user/plasma-baloorunner.service.d/saphirre.conf"
printf '[D-BUS Service]\nName=org.kde.runners.baloo\nExec=/usr/lib/saphirre/search launcher\nSystemdService=plasma-baloorunner.service\n' > "$dest/usr/local/share/dbus-1/services/org.kde.runners.baloo.service"
# In front of xdg-desktop-portal-kde, which starts when somebody needs one of its windows. The settings of KDE say that
# programs ask "kde" for everything. Our file with this name comes first, so that means us.
install -Dm755 "$programs/saphirre-portal" "$dest/usr/lib/saphirre/portal"
install -Dm755 "$programs/saphirre-portal-window" "$dest/usr/lib/saphirre/portal-window"
portal=org.freedesktop.impl.portal.desktop.saphirre
install -Dm644 "$here/portal/saphirre-portal.service" "$dest/usr/lib/systemd/user/saphirre-portal.service"
install -Dm644 "$here/portal/kde.portal" "$dest/usr/local/share/xdg-desktop-portal/portals/kde.portal"
# Ours knows the settings of GTK's programs as well. Without them in its file, GTK's portal doesn't have to start.
install -Dm644 "$here/portal/gtk.portal" "$dest/usr/local/share/xdg-desktop-portal/portals/gtk.portal"
# The compositor only tells programs with such a file about windows. Those that take pictures say so in it, too.
for name in $portal{,.window}; do install -Dm644 "$here/portal/$name.desktop" "$dest/usr/share/applications/$name.desktop"; done
printf '[D-BUS Service]\nName=%s\nExec=/usr/lib/saphirre/portal\nSystemdService=saphirre-portal.service\n' $portal > "$dest/usr/local/share/dbus-1/services/$portal.service"
# The system's bus starts these, as root. One program for all of KDE's power helpers.
install -Dm755 "$programs/saphirre-power-helper" "$dest/usr/lib/saphirre/power-helper"
install -Dm644 "$here/saphirre-power@.service" "$dest/usr/lib/systemd/system/saphirre-power@.service"
mkdir -p "$dest/usr/local/share/dbus-1/system-services"
for helper in backlighthelper chargethresholdhelper discretegpuhelper wakeupsourcehelper; do
  printf '[D-BUS Service]\nName=org.kde.powerdevil.%s\nExec=/usr/lib/saphirre/power-helper %s\nUser=root\nSystemdService=saphirre-power@%s.service\n' $helper $helper $helper \
    > "$dest/usr/local/share/dbus-1/system-services/org.kde.powerdevil.$helper.service"
done
# Others that the system's bus starts as root, each with a unit that takes away what it doesn't need.
install -Dm755 "$programs/saphirre-root-helpers" "$dest/usr/lib/saphirre/root-helpers"
while read -r name unit helper; do
  install -Dm644 "$here/$unit.service" "$dest/usr/lib/systemd/system/$unit.service"
  printf '[D-BUS Service]\nName=%s\nExec=/usr/lib/saphirre/root-helpers %s\nUser=root\nSystemdService=%s.service\n' "$name" "$helper" "$unit" > "$dest/usr/local/share/dbus-1/system-services/$name.service"
done <<'END'
org.kde.ksysguard.processlisthelper saphirre-processes processes
org.kde.kcontrol.kcmplasmalogin saphirre-login-settings login
org.kde.fontinst saphirre-fonts fonts
END
# In place of ksystemstats_{intel,xe}_helper. The package gives it a right that only files can have.
install -Dm755 "$programs/saphirre-gpu-counters" "$dest/usr/lib/saphirre/gpu-counters"
