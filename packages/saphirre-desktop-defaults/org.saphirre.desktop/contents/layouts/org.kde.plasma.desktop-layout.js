var panel = new Panel();
panel.location = "bottom";
panel.height = 2 * Math.ceil(gridUnit * 1.25);
panel.floating = false;
panel.floatingApplets = false;

var launcher = panel.addWidget("org.kde.plasma.kickoff");
launcher.currentConfigGroup = ["General"];
launcher.writeConfig("icon", "saphirre-symbolic");

panel.addWidget("org.kde.plasma.panelspacer");
var tasks = panel.addWidget("org.kde.plasma.icontasks");
tasks.currentConfigGroup = ["General"];
tasks.writeConfig("launchers", [
    "applications:firefox.desktop",
    "applications:org.kde.dolphin.desktop",
    "applications:org.kde.konsole.desktop",
    "applications:org.kde.kate.desktop"
]);
panel.addWidget("org.kde.plasma.panelspacer");

panel.addWidget("org.kde.plasma.marginsseparator");
panel.addWidget("org.kde.plasma.systemtray");
panel.addWidget("org.kde.plasma.digitalclock");

// Let the image plugin resolve the global theme's wallpaper for each screen.
var screens = desktopsForActivity(currentActivity());
for (var i = 0; i < screens.length; ++i) {
    screens[i].wallpaperPlugin = "org.kde.image";
}
