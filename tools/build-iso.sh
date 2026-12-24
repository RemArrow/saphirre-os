#!/usr/bin/env bash
# Build the Saphirre ISO without root.
#   tools/build-iso.sh [--release]     --release compresses harder (slower, smaller)
# The core system is reused when its inputs did not change.
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/common.sh"
LEVEL=3; [[ "${1:-}" == --release ]] && LEVEL=19
LABEL="SAPHIRRE_$(tr -d / <<<"$SNAPSHOT")"
ISO="$OUT/saphirre-$(tr -d / <<<"$SNAPSHOT")-x86_64.iso"
[[ -f "$WORK/repo/saphirre.db.tar.gz" ]] || die "no packages yet; run tools/build-packages.sh"

pacman_conf $'\n[saphirre]\nSigLevel = Optional TrustAll\nServer = file:///work/repo' > "$WORK/pacman-iso.conf"
key="$(cat "$ROOT/iso/packages.core" "$ROOT/iso/snapshot" "$ROOT/tools/build-iso.sh" "$WORK/repo"/saphirre-{base,branding}-*.zst | sha256sum | cut -c1-16)-$LEVEL"

if [[ "$(cat "$WORK/core.key" 2>/dev/null)" != "$key" ]]; then
  msg "Building the core system"
  rm -f "$WORK/core.key"
  "$ROOT/tools/ns.sh" bash -euc '
    R=/work/core; rm -rf $R; mkdir -p $R/{proc,sys,dev,run,tmp,etc/pacman.d/hooks,var/lib/pacman}; chmod 1777 $R/tmp
    mount -t proc proc $R/proc; mount --rbind /sys $R/sys; mount --rbind /dev $R/dev; mount -t tmpfs tmpfs $R/run
    # Boot images are made on the machine that gets installed, not here.
    ln -s /dev/null $R/etc/pacman.d/hooks/90-mkinitcpio-install.hook
    pacman -r $R --config /work/pacman-iso.conf --cachedir /var/cache/pacman/pkg --gpgdir /etc/pacman.d/gnupg \
      -Sy --noconfirm --needed $(grep -vE "^\s*(#|$)" /src/iso/packages.core) saphirre-base saphirre-branding
    rm $R/etc/pacman.d/hooks/90-mkinitcpio-install.hook; rmdir $R/etc/pacman.d/hooks
    install -Dm644 /src/iso/pacman.conf $R/etc/pacman.conf
    cat > $R/etc/pacman.d/saphirre-mirrorlist <<M
'"$(cat <<M
# Managed by saphirre-update. Snapshot: $SNAPSHOT
CacheServer = https://geo.mirror.pkgbuild.com/\$repo/os/\$arch
CacheServer = https://fastly.mirror.pkgbuild.com/\$repo/os/\$arch
Server = https://archive.archlinux.org/repos/$SNAPSHOT/\$repo/os/\$arch
M
)"'
M
    chroot $R systemctl preset-all >/dev/null 2>&1
    ln -sfn ../run/systemd/resolve/stub-resolv.conf $R/etc/resolv.conf
    echo uninitialized > $R/etc/machine-id
    printf "[Daemon]\nTheme=saphirre\n" > $R/etc/plymouth/plymouthd.conf
    echo saphirre > $R/etc/hostname
    rm -rf $R/var/log/pacman.log $R/var/lib/pacman/sync $R/etc/pacman.d/gnupg $R/var/cache/fontconfig/*
    umount -R $R/run $R/dev $R/sys $R/proc
  ' > "$OUT/build-core.log" 2>&1 || { tail -30 "$OUT/build-core.log"; die "core system failed; full log in out/build-core.log"; }
  msg "Compressing the core system"
  "$ROOT/tools/ns.sh" bash -euc '
    rm -f /work/core.sfs
    mksquashfs /work/core /work/core.sfs -comp zstd -Xcompression-level '"$LEVEL"' -b 1M -noappend -quiet -no-progress -wildcards -e "proc/*" "sys/*" "dev/*" "run/*" "tmp/*" "var/cache/pacman/pkg/*"'
  echo "$key" > "$WORK/core.key"
fi

msg "Building the live layer"
"$ROOT/tools/ns.sh" bash -euc '
  rm -rf /work/live; mkdir -p /work/live/{upper,work,root}
  R=/work/live/root
  mount -t overlay -o userxattr,lowerdir=/work/core,upperdir=/work/live/upper,workdir=/work/live/work overlay $R
  mount -t proc proc $R/proc; mount --rbind /sys $R/sys; mount --rbind /dev $R/dev; mount -t tmpfs tmpfs $R/run; mount -t tmpfs tmpfs $R/tmp
  mkdir -p $R/etc/pacman.d/hooks; ln -s /dev/null $R/etc/pacman.d/hooks/90-mkinitcpio-install.hook
  extra=; ls /work/repo/saphirre-installer-*.zst >/dev/null 2>&1 && extra=saphirre-installer
  pacman -r $R --config /work/pacman-iso.conf --cachedir /var/cache/pacman/pkg --gpgdir /etc/pacman.d/gnupg \
    -Sy --noconfirm --needed $(grep -vE "^\s*(#|$)" /src/iso/packages.live) saphirre-live $extra
  rm -r $R/etc/pacman.d/hooks $R/var/lib/pacman/sync
  chroot $R bash -euc "
    useradd -m -G wheel -c \"Live session\" live; passwd -d live
    sed -i s/^#en_US.UTF-8/en_US.UTF-8/ /etc/locale.gen; locale-gen; echo LANG=en_US.UTF-8 > /etc/locale.conf
    systemctl mask systemd-homed-firstboot.service systemd-firstboot.service"
  k=$(ls $R/usr/lib/modules | while read v; do [[ $(cat $R/usr/lib/modules/$v/pkgbase 2>/dev/null) == linux-zen ]] && echo $v; done)
  cat > $R/tmp/live.conf <<M
MODULES=()
HOOKS=(base udev microcode modconf kms keyboard keymap consolefont plymouth block saphirre-live filesystems)
COMPRESSION=zstd
M
  mkdir -p /work/iso; rm -rf /work/iso/*; mkdir -p /work/iso/{saphirre,boot/limine,EFI/BOOT}
  chroot $R mkinitcpio -k $k -c /tmp/live.conf -D /usr/lib/initcpio -g /tmp/live.img
  cp $R/tmp/live.img /work/iso/boot/initramfs.img
  cp $R/usr/lib/modules/$k/vmlinuz /work/iso/boot/vmlinuz
  rm -rf $R/var/log/pacman.log
  umount -R $R/tmp $R/run $R/dev $R/sys $R/proc
  umount $R
  rm -f /work/iso/saphirre/live.sfs
  mksquashfs /work/live/upper /work/iso/saphirre/live.sfs -comp zstd -Xcompression-level '"$LEVEL"' -noappend -quiet -no-progress
' > "$OUT/build-live.log" 2>&1 || { tail -30 "$OUT/build-live.log"; die "live layer failed; full log in out/build-live.log"; }

msg "Making the ISO"
"$ROOT/tools/ns.sh" bash -euc '
  ln /work/core.sfs /work/iso/saphirre/core.sfs 2>/dev/null || cp /work/core.sfs /work/iso/saphirre/
  L=/usr/share/limine; cp $L/limine-bios.sys $L/limine-bios-cd.bin $L/limine-uefi-cd.bin /work/iso/boot/limine/
  cp $L/BOOTX64.EFI $L/BOOTIA32.EFI /work/iso/EFI/BOOT/
  B=/work/core/usr/share/saphirre/limine
  [[ -f $B/background.png ]] && cp $B/background.png /work/iso/saphirre-boot.png
  {
    echo "timeout: 5"
    cat $B/colors.conf 2>/dev/null || true
    for e in "Saphirre OS|quiet splash" "Saphirre OS (safe graphics)|nomodeset" "Saphirre OS (show messages)|console=tty0 console=ttyS0,115200"; do
      printf "\n/%s\n    protocol: linux\n    path: boot():/boot/vmlinuz\n    module_path: boot():/boot/initramfs.img\n    cmdline: saphirre.live='"$LABEL"' %s\n" "${e%%|*}" "${e#*|}"
    done
  } > /work/iso/boot/limine/limine.conf
  rm -f /work/out.iso
  xorriso -as mkisofs -R -r -J -V '"$LABEL"' -b boot/limine/limine-bios-cd.bin -no-emul-boot -boot-load-size 4 -boot-info-table -hfsplus \
    -apm-block-size 2048 --efi-boot boot/limine/limine-uefi-cd.bin -efi-boot-part --efi-boot-image --protective-msdos-label \
    -iso-level 3 /work/iso -o /work/out.iso 2>&1 | grep -iE "error|fail|written" || true
  limine bios-install /work/out.iso 2>&1 | tail -1
'
mv "$WORK/out.iso" "$ISO"
(cd "$OUT" && sha256sum "$(basename "$ISO")" > "$(basename "$ISO").sha256")
msg "Done: $ISO ($(du -h "$ISO" | cut -f1))"
