#!/usr/bin/env bash
# Build the Saphirre ISO without root.
#   tools/build-iso.sh [--release] [--clean] [--next]
#     --release  compress harder (slower, smaller)
#     --clean    rebuild every layer, even if its inputs did not change
#     --next     put it next to the image from before, which somebody may be using. The VM tests take the newest one.
# Layers: base (Arch packages), core (base + Saphirre; this is what gets
# installed), live (only what the live session adds).
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
PACK="zstd -Xcompression-level 3" name="" release=""
for a in "$@"; do case $a in
  --release) PACK="xz -Xbcj x86" release=yes ;;
  --next) name=-next ;;
  --clean) rm -f "$WORK/base.key" "$WORK/core.key" ;;
  *) die "unknown option $a" ;;
esac; done
DATE="$(tr -d / <<<"$SNAPSHOT")"
LABEL="SAPHIRRE_$DATE"
ISO="$OUT/saphirre-$DATE$name-x86_64.iso"
[[ -f "$WORK/repo/saphirre.db.tar.gz" ]] || die "no packages yet; run tools/build-packages.sh"

pacman_conf $'\n[saphirre]\nSigLevel = Optional TrustAll\nServer = file:///work/repo' > "$WORK/pacman-iso.conf"
cat > "$WORK/mirrorlist" <<LIST
# Managed by saphirre-update. Snapshot: $SNAPSHOT
CacheServer = https://geo.mirror.pkgbuild.com/\$repo/os/\$arch
Server = https://archive.archlinux.org/repos/$SNAPSHOT/\$repo/os/\$arch
LIST
cat > "$WORK/packages-list" <<LIST
# Managed by saphirre-update.
Server = https://github.com/RemArrow/saphirre-os/releases/download/packages-${SNAPSHOT//\//.}
LIST

# Our own packages, as tools/repo.sh signed them. pacman installs nothing at all while one of its lists is missing, so without
# them the image knows nothing about ours.
SIGNED="$OUT/packages-${SNAPSHOT//\//.}"
rm -rf "$WORK/signed"; mkdir -p "$WORK/signed"
if [[ -f "$SIGNED/saphirre.db.sig" ]]; then
  # An older list names packages that are not the ones in the image, and lacks new ones.
  if ! "$ROOT/tools/repo.sh" current "$SIGNED"; then
    [[ -z $release ]] || die "the image would carry an old list; run tools/repo.sh build first"
    msg "The image carries an old list of our packages. Fine for a test, not for giving it out"
  fi
  cp "$SIGNED"/saphirre.db{,.sig} "$WORK/signed"; cp "$ROOT/iso/pacman.conf" "$WORK/pacman-image.conf"
else
  msg "No signed packages (tools/repo.sh build). Systems installed from this image get updates from Arch, but not ours"
  sed '/^# Saphirre.s own packages/,$d' "$ROOT/iso/pacman.conf" > "$WORK/pacman-image.conf"
fi

# Runs inside the build environment, before every layer's own script.
PRELUDE='
  enter() {
    R=$1; mkdir -p $R/{proc,sys,dev,run,tmp,etc/pacman.d/hooks,var/lib/pacman}
    mount -t proc proc $R/proc; mount --rbind /sys $R/sys; mount --rbind /dev $R/dev
    mount -t tmpfs tmpfs $R/run; mount -t tmpfs -o mode=1777 tmpfs $R/tmp
    # Boot images are made on the machine that gets installed, not here.
    ln -sf /dev/null $R/etc/pacman.d/hooks/90-mkinitcpio-install.hook
  }
  leave() {
    # The package lists from Arch stay: they belong to the pinned date, so people can install software right away.
    rm -rf $R/etc/pacman.d/hooks $R/var/lib/pacman/sync/{saphirre.*,download-*} $R/var/log/pacman.log
    umount -l $R/tmp $R/run $R/dev $R/sys $R/proc
  }
  # The builder does not know our key, so our signed list only goes in after everything is installed.
  signed() { local f; for f in /work/signed/*; do [[ ! -f $f ]] || install -m644 -t $R/var/lib/pacman/sync $f; done; }
  add() {
    rm -f $R/var/lib/pacman/sync/saphirre.*
    pacman -r $R --config /work/pacman-iso.conf --cachedir /var/cache/pacman/pkg --gpgdir /etc/pacman.d/gnupg \
      --hookdir $R/etc/pacman.d/hooks -Sy --noconfirm --needed "$@"
  }
  list() { grep -vE "^\s*(#|$)" "$1"; }
'
layer() { # NAME SCRIPT
  msg "Building the $1 layer"
  "$ROOT/tools/ns.sh" bash -euc "$PRELUDE $2" > "$OUT/build-$1.log" 2>&1 \
    || { tail -30 "$OUT/build-$1.log"; die "the $1 layer failed; full log in out/build-$1.log"; }
}
hash_of() { cat "$@" | sha256sum | cut -c1-20; }

base_key="$(hash_of "$ROOT/iso/packages.core" "$ROOT/iso/snapshot")"
if [[ "$(cat "$WORK/base.key" 2>/dev/null)" != "$base_key" ]]; then
  rm -f "$WORK/base.key" "$WORK/core.key"
  layer base '
    rm -rf /work/base; enter /work/base
    add $(list /src/iso/packages.core)
    rm -rf $R/etc/pacman.d/gnupg $R/var/cache/fontconfig/*
    leave'
  echo "$base_key" > "$WORK/base.key"
fi

# Without our key there is nothing in here.
signed=("$WORK/signed"/*); [[ -e "${signed[0]}" ]] || signed=()
core_key="$base_key-$(hash_of "$ROOT/tools/build-iso.sh" "$WORK/pacman-image.conf" "${signed[@]}" "$WORK/repo"/{saphirre-{base,branding,facet,keyring,services,shell,rices,pip,console,coding-agents},paru}-*.zst)-$PACK"
if [[ "$(cat "$WORK/core.key" 2>/dev/null)" != "$core_key" ]]; then
  rm -f "$WORK/core.key"
  layer core '
    rm -rf /work/core; cp -a --reflink=auto /work/base /work/core; enter /work/core
    # The 4 says yes to replacing kwin.
    add --ask 4 saphirre-base saphirre-branding saphirre-facet saphirre-keyring saphirre-shell paru
    # Optional, and small: ticked in the installer or added later, both without internet.
    install -Dm644 -t $R/usr/share/saphirre/packages /work/repo/saphirre-{rices,pip,console,coding-agents}-*.pkg.tar.zst
    install -m644 /work/pacman-image.conf $R/etc/pacman.conf
    install -m644 /work/mirrorlist $R/etc/pacman.d/saphirre-mirrorlist
    install -m644 /work/packages-list $R/etc/pacman.d/saphirre-packages
    printf "[Daemon]\nTheme=saphirre\n" > $R/etc/plymouth/plymouthd.conf
    chroot $R systemctl preset-all
    ln -sfn ../run/systemd/resolve/stub-resolv.conf $R/etc/resolv.conf
    # Names in the local network. Only IPv4: many devices have nothing else, and the wait for an answer takes seconds.
    sed -i "s/^hosts: mymachines /&mdns4_minimal [NOTFOUND=return] /" $R/etc/nsswitch.conf
    grep -q "^hosts:.*mdns4_minimal.*resolve" $R/etc/nsswitch.conf
    # Empty, not "uninitialized", which would start the systemd setup questions.
    : > $R/etc/machine-id
    echo saphirre > $R/etc/hostname
    # GitHub takes files up to 2 GB. These come back when their packages are updated: rare weights of the Chinese, Japanese and
    # Korean fonts, manuals that no program here opens (man pages and licences stay), and a wallpaper of KDE.
    find $R/usr/share/fonts/noto-cjk -name "*.ttc" ! -name "NotoSansCJK-Regular.ttc" ! -name "NotoSansCJK-Bold.ttc" ! -name "NotoSerifCJK-Regular.ttc" -delete
    find $R/usr/share/doc ! -type d ! -iname "*licen[sc]e*" ! -iname "*copying*" ! -iname "*copyright*" -delete
    find $R/usr/share/doc -type d -empty -delete
    rm -rf $R/usr/share/wallpapers/Next
    rm -f $R/boot/initramfs-*.img $R/boot/vmlinuz-* $R/etc/mkinitcpio.d/*.preset
    leave; signed'
  msg "Compressing the core layer"
  "$ROOT/tools/ns.sh" bash -euc "
    rm -f /work/core.sfs
    mksquashfs /work/core /work/core.sfs -comp $PACK -b 1M -noappend -quiet -no-progress"
  echo "$core_key" > "$WORK/core.key"
fi

layer live '
  rm -rf /work/live; mkdir -p /work/live/{upper,work,root}
  mount -t overlay -o userxattr,lowerdir=/work/core,upperdir=/work/live/upper,workdir=/work/live/work overlay /work/live/root
  enter /work/live/root
  add $(list /src/iso/packages.live) saphirre-live saphirre-installer
  chroot $R bash -euc "
    useradd -m -G wheel -c \"Live session\" live; passwd -d live
    sed -i s/^#en_US.UTF-8/en_US.UTF-8/ /etc/locale.gen; locale-gen; echo LANG=en_US.UTF-8 > /etc/locale.conf
    echo KEYMAP=us > /etc/vconsole.conf"
  k=$(grep -lx linux-zen $R/usr/lib/modules/*/pkgbase | head -1); k=${k%/pkgbase}; k=${k##*/}
  # No kms: graphics drivers and their firmware are in the core layer already, and start from there.
  cat > $R/tmp/live.conf <<M
MODULES=()
HOOKS=(base udev microcode modconf keyboard keymap consolefont plymouth block saphirre-live filesystems)
COMPRESSION=zstd
M
  rm -rf /work/iso; mkdir -p /work/iso/{saphirre,boot/limine,EFI/BOOT}
  chroot $R mkinitcpio -k $k -c /tmp/live.conf -g /tmp/live.img
  cp $R/tmp/live.img /work/iso/boot/initramfs.img
  cp $R/usr/lib/modules/$k/vmlinuz /work/iso/boot/vmlinuz
  # What is in the image, for docs/LICENSES.md.
  LC_ALL=C pacman -r $R --config /work/pacman-iso.conf -Qi | awk -F" +: " "
    \$1 == \"Name\" { n = \$2 } \$1 == \"Version\" { v = \$2 } \$1 == \"Licenses\" { printf \"%-40s %-34s %s\n\", n, v, \$2 }" > /work/packages.txt
  leave; signed
  umount -l /work/live/root
  mksquashfs /work/live/upper /work/iso/saphirre/live.sfs -comp '"$PACK"' -noappend -quiet -no-progress'

layer image '
  cp --reflink=auto /work/core.sfs /work/iso/saphirre/core.sfs
  L=/usr/share/limine; B=/work/core/usr/share/saphirre/limine
  cp $L/limine-bios.sys $L/limine-bios-cd.bin $L/limine-uefi-cd.bin /work/iso/boot/limine/
  cp $L/BOOTX64.EFI $L/BOOTIA32.EFI /work/iso/EFI/BOOT/
  cp $B/background.png /work/iso/saphirre-boot.png
  {
    echo "timeout: 5"
    cat $B/colors.conf
    echo "wallpaper: boot():/saphirre-boot.png"
    for e in "Saphirre OS|quiet splash" "Saphirre OS (safe graphics)|nomodeset" "Saphirre OS (show messages)|console=tty0 console=ttyS0,115200"; do
      printf "\n/%s\n    protocol: linux\n    path: boot():/boot/vmlinuz\n    module_path: boot():/boot/initramfs.img\n    cmdline: saphirre.live='"$LABEL"' %s\n" "${e%%|*}" "${e#*|}"
    done
  } > /work/iso/boot/limine/limine.conf
  rm -f /work/out.iso
  xorriso -as mkisofs -R -r -J -V '"$LABEL"' -b boot/limine/limine-bios-cd.bin -no-emul-boot -boot-load-size 4 -boot-info-table \
    --efi-boot boot/limine/limine-uefi-cd.bin -efi-boot-part --efi-boot-image --protective-msdos-label \
    -iso-level 3 /work/iso -o /work/out.iso
  limine bios-install /work/out.iso'
mv "$WORK/out.iso" "$ISO"
cp "$WORK/packages.txt" "$OUT/saphirre-$DATE$name-packages.txt"
(cd "$OUT" && sha256sum "$(basename "$ISO")" > "$(basename "$ISO").sha256")
msg "Done: $ISO ($(du -h "$ISO" | cut -f1))"
