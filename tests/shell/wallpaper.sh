# Next wallpaper: by command, through all of them and round again. Meta+Alt+W is the next rice.
image() { shell 'var d = desktops()[0]; d.currentConfigGroup = ["Wallpaper", "org.kde.image", "General"]; print(d.readConfig("Image"))'; }
mkdir -p ~/Pictures/Wallpapers; cp /usr/share/wallpapers/rice-ruby/contents/images/*.* ~/Pictures/Wallpapers/"my picture.png" 2>/dev/null
sleep 3; echo "start $(image)"
for _ in 1 2 3 4 5 6 7 8 9; do saphirre-rice wallpaper || echo FAIL; done
echo "back one: $(saphirre-rice wallpaper prev)"; a="$(saphirre-rice list | grep '^\*')"
input key meta+alt+w; sleep 8; b="$(saphirre-rice list | grep '^\*')"
[[ "$a" != "$b" ]] && echo "ok    the shortcut switches the rice: $b" || echo "FAIL  still $b"
shot end 1
