# Next wallpaper: by command and by shortcut, through all of them and round again.
image() { shell 'var d = desktops()[0]; d.currentConfigGroup = ["Wallpaper", "org.kde.image", "General"]; print(d.readConfig("Image"))'; }
mkdir -p ~/Pictures/Wallpapers; cp /usr/share/wallpapers/rice-ruby/contents/images/*.* ~/Pictures/Wallpapers/"my picture.png" 2>/dev/null
sleep 3; echo "start $(image)"
for _ in 1 2 3 4 5 6 7 8 9; do saphirre-rice wallpaper || echo FAIL; done
echo "back one: $(saphirre-rice wallpaper prev)"; a="$(image)"
input key meta+alt+w; sleep 2; b="$(image)"
[[ "$a" != "$b" ]] && echo "ok    the shortcut works: $b" || echo "FAIL  still $b"
shot end 1
