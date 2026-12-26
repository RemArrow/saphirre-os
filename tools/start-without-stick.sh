#!/usr/bin/env bash
# Start the Saphirre image from the disk of a Linux system that has GRUB, without a USB stick.
#   tools/start-without-stick.sh IMAGE.iso     adds an entry to the start menu
#   tools/start-without-stick.sh --undo        removes it
# The usual system stays the default. It only writes the file custom.cfg next to GRUB's own settings, which GRUB reads
# for this purpose. The image must stay where it is; Saphirre reads it and changes nothing on that disk.
# Needs root, for example: pkexec "$PWD/tools/start-without-stick.sh" "$PWD/image.iso"
# It is one file on purpose, so that people can download it on its own.
set -euo pipefail
export LC_ALL=C PATH=/usr/bin:/usr/sbin
die() { echo "start-without-stick: $*" >&2; exit 1; }
begin="# Saphirre without a stick: begin" end="# Saphirre without a stick: end"

(($# == 1)) || die "which image? For example: tools/start-without-stick.sh saphirre-20261224-x86_64.iso"
((EUID == 0)) || die "this needs root; use pkexec with the whole path of this script"
grub=/boot/grub
[[ -f $grub/grub.cfg ]] || grub=/boot/grub2
[[ -f $grub/grub.cfg ]] || die "this system doesn't start with GRUB"
own="$grub/custom.cfg"
# A file can only be replaced safely where the file system keeps a journal or copies.
[[ "$(findmnt -no FSTYPE -T "$grub")" != *fat ]] || die "$grub is on a FAT partition; this tool doesn't write there"
# What somebody else has written there stays.
marks="$([[ ! -f $own ]] || grep -xF -e "$begin" -e "$end" "$own" || true)"
[[ -z $marks || $marks == "$begin"$'\n'"$end" ]] || die "somebody has changed the lines of this tool in $own; please remove them by hand"
# The last line may lack its end; awk adds it.
others() { [[ ! -f $own ]] || awk -v begin="$begin" -v end="$end" '$0 == begin {skip = 1} !skip {print} $0 == end {skip = 0}' "$own"; }
write() {
  if [[ -s $1 ]]; then
    chmod 600 "$1"; sync "$1"; mv -f "$1" "$own"
  else
    rm -f "$1" "$own"
  fi
  sync -f "$grub"
}
new="$(mktemp "$own.XXXXXX")"
trap 'rm -f "$new"' EXIT

if [[ $1 == --undo ]]; then
  others > "$new"; write "$new"
  echo "The entry is gone. The image is still there."
  exit
fi

for t in blkid blockdev findmnt sha256sum; do command -v $t > /dev/null || die "$t is missing"; done
relative="$(command -v grub-mkrelpath || command -v grub2-mkrelpath)" || die "grub-mkrelpath is missing"
grep -q 'custom\.cfg' "$grub/grub.cfg" || die "GRUB doesn't read $own here (/etc/grub.d/41_custom is missing)"
image="$(readlink -e "$1")" || die "there is no $1"
label="$(blkid -p -s LABEL -o value "$image" || true)"
[[ $label == SAPHIRRE_* ]] || die "$image is not an image of Saphirre"
echo "Checking the image..."
[[ -f $image.sha256 ]] || die "$image.sha256 is missing; it belongs next to the image"
(cd "$(dirname "$image")" && sha256sum --quiet -c "$image.sha256") || die "the image is damaged; download it again"

kind="$(findmnt -no FSTYPE -T "$image")"
[[ $kind == btrfs || $kind == ext4 ]] || die "the image is on $kind; this works with btrfs and ext4"
device="$(findmnt -no SOURCE --nofsroot -T "$image")"
[[ "$(lsblk -dno TYPE "$device")" == part ]] || die "the image is not directly on a partition (encrypted, LVM or RAID?)"
uuid="$(findmnt -no UUID -T "$image")"
path="$("$relative" "$image")"
[[ $path =~ ^/[A-Za-z0-9@._/+-]+$ ]] || die "the image is in a folder with unusual letters or spaces: $path"

entry() {
  cat << G
menuentry "$1" --class saphirre {
  insmod part_gpt
  insmod part_msdos
  insmod $kind
  insmod loopback
  insmod iso9660
  search --no-floppy --fs-uuid --set=root $uuid
  loopback saphirre "$path"
  set gfxpayload=keep
  echo "Loading Saphirre OS..."
  linux (saphirre)/boot/vmlinuz saphirre.live=$label saphirre.image=$path saphirre.disk=$uuid $2
  initrd (saphirre)/boot/initramfs.img
}
G
}
{
  others
  echo "$begin"
  # Many systems hide the menu. What starts by itself stays the same.
  echo "set timeout_style=menu"
  echo "set timeout=10"
  entry "Saphirre OS (without a stick)" "quiet splash"
  entry "Saphirre OS (without a stick, safe graphics)" "nomodeset"
  echo "$end"
} > "$new"
if check="$(command -v grub-script-check || command -v grub2-script-check)"; then "$check" "$new" || die "GRUB would not understand the entry"; fi
write "$new"
cat << T

Done. Restart, and pick "Saphirre OS (without a stick)" at the end of the start menu. You have ten seconds.
If you pick nothing, your usual system starts as always. To remove the entry: $0 --undo
T
