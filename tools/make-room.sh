#!/usr/bin/env bash
# Make room for Saphirre next to a Linux system that fills the whole disk, while that system runs.
#   tools/make-room.sh GIB          looks, and says what would happen; changes nothing
#   tools/make-room.sh GIB --do     does it
#   tools/make-room.sh --undo       gives unused space behind the partition back to the system
# Only for the simple case: / is btrfs on one partition of a GPT disk, with nothing behind it. The file system
# gets smaller first, in steps, then the partition. Whenever it is interrupted, everything still fits.
# Needs root, for example: pkexec "$PWD/tools/make-room.sh" 100
# It is one file on purpose, so that people can download it on its own.
set -euo pipefail
export LC_ALL=C PATH=/usr/bin:/usr/sbin
MIB=$((1 << 20)) GIB=$((1 << 30)) KEEP_FREE=$((15 * (1 << 30))) SMALLEST=30
die() { echo "make-room: $*" >&2; exit 1; }
say() { echo "== $*"; }
human() { echo "$(($1 / GIB)) GiB"; }

want=0 mode=look
for a in "$@"; do
  case $a in
    --do) mode=do ;; --undo) mode=undo ;;
    *) [[ $a =~ ^[1-9][0-9]{0,4}$ ]] || die "how many GiB? For example: tools/make-room.sh 100"; want=$a ;;
  esac
done
[[ $mode == undo ]] || ((want >= SMALLEST)) || die "Saphirre needs at least $SMALLEST GiB"
((EUID == 0)) || die "this needs root; use pkexec with the whole path of this script"
for t in btrfs sfdisk partx findmnt lsblk blockdev flock; do command -v $t >/dev/null || die "$t is missing"; done
# Closing the lid must not stop it halfway.
if [[ $mode != look && -z "${MAKE_ROOM_AWAKE:-}" ]] && command -v systemd-inhibit > /dev/null; then
  MAKE_ROOM_AWAKE=1 exec systemd-inhibit --what=sleep:shutdown:handle-lid-switch --who=make-room --why="The disk is being changed" bash "$(readlink -f "$0")" "$@"
fi
exec 9>/run/saphirre-make-room.lock; flock -n 9 || die "it is already running"

# What is there. Anything unexpected ends it here.
[[ "$(findmnt -no FSTYPE /)" == btrfs ]] || die "/ is not btrfs"
part=$(readlink -f "$(findmnt -no SOURCE --nofsroot /)")
[[ "$(lsblk -dno TYPE "$part")" == part ]] || die "/ is not directly on a partition (encrypted, LVM or RAID?)"
name=${part#/dev/}
number=$(cat "/sys/class/block/$name/partition")
disk=/dev/$(basename "$(readlink -f "/sys/class/block/$name/..")")
[[ "$(lsblk -dno PTTYPE "$disk")" == gpt ]] || die "$disk has an old kind of partition table"
uuid=$(findmnt -no UUID /)
show() { btrfs filesystem show --raw / | awk '$1 == "devid" {print $2, $4, $6, $8}'; }
[[ "$(show | wc -l)" == 1 ]] || die "this file system spans several disks"
read -r devid _ _ path <<< "$(show)"
[[ "$(readlink -f "$path")" == "$part" ]] || die "btrfs says it is on $path, not on $part"
sector=$(blockdev --getss "$disk")
start() { echo $(($(cat "/sys/class/block/$name/start") * 512)); }
size() { blockdev --getsize64 "$part"; }
fs_size() { show | cut -d' ' -f2; }
from=$(start) old=$(size)
# Without a restart the kernel sometimes keeps the old size. Then "all of the partition" would mean more than there is.
in_table() { sfdisk --dump "$disk" | awk -v part="$part" -v sector="$sector" -F'[:=,]' '$1 ~ "^" part " *$" {printf "%.0f\n", $5 * sector}'; }
[[ "$(in_table)" == "$old" ]] || die "the partition table says $(in_table) bytes for $part, and Linux still uses $old. Restart the computer first."
# Where the next partition or the end of the disk is.
end=$(sfdisk --json "$disk" | python3 -Ic '
import json, sys
t = json.load(sys.stdin)["partitiontable"]; s, start = t.get("sectorsize", 512), int(sys.argv[1])
print(min([p["start"] * s for p in t["partitions"] if p["start"] * s > start] + [(t["lastlba"] + 1) * s]))' "$from")
unused=$((end - from - old))
identity() { sfdisk --part-uuid "$disk" "$number"; sfdisk --part-type "$disk" "$number"; start; sfdisk --dump "$disk" | grep -v "^$part "; }
before=$(identity)

busy=$(cat "/sys/fs/btrfs/$uuid/exclusive_operation" 2>/dev/null || echo none)
[[ "$busy" == none ]] || die "btrfs is busy with: $busy"
btrfs device stats -c / > /dev/null || die "btrfs has counted errors on this disk; see: btrfs device stats /"
swap=$(awk 'NR > 1 && $2 == "file"' /proc/swaps)
[[ -z "$swap" ]] || die "a swap file is in use; turn it off first: swapoff -a"

set_partition() { # NEW SIZE IN BYTES
  sync -f /
  echo ",$(($1 / sector))" | sfdisk --quiet --no-reread --no-tell-kernel --force -N "$number" "$disk"
  partx --update --nr "$number" "$disk" || die "Linux doesn't take the new size. Nothing is lost; restart the computer, then look again."
  [[ "$(size)" == "$1" ]] || die "the partition is $(size) bytes instead of $1. Restart the computer, then look again."
  [[ "$(identity)" == "$before" ]] || die "the partition table changed in a way it should not. The old one is in $saved"
}
save_table() {
  saved=/root/partitions-before-saphirre-$(date +%Y%m%d-%H%M%S).txt
  (umask 077; sfdisk --dump "$disk" > "$saved"); sync -f "$saved"
  say "The old partition table is saved in $saved"
}

if [[ $mode == undo ]]; then
  if ((unused < MIB && $(fs_size) + MIB <= old)); then
    # It was interrupted before the partition's turn came.
    btrfs filesystem resize "$devid:max" / > /dev/null
    say "The file system fills $part again"
    exit
  fi
  ((unused >= MIB)) || die "there is no unused space behind $part"
  save_table
  set_partition $(((from + old + unused) / MIB * MIB - from))
  btrfs filesystem resize "$devid:max" / > /dev/null
  say "$part has $(human "$(size)") again"
  exit
fi

((unused < SMALLEST * GIB)) || die "there are already $(human $unused) of unused space behind $part"
new=$(((end - want * GIB) / MIB * MIB - from))
((new > 0 && new < old)) || die "$part is only $(human "$old")"
free=$(btrfs filesystem usage -b / | awk '/Free \(estimated\)/ {print $3}')
[[ $free =~ ^[0-9]+$ ]] || die "could not read how much space is free"
say "$part on $disk: $(human "$old"), $(human "$free") free"
say "Afterwards: $(human "$new") with $(human $((free - old + new > 0 ? free - old + new : 0))) free, and $want GiB unused for Saphirre"
if ((free - (old - new) < KEEP_FREE)); then
  die "the system here should keep $(human $KEEP_FREE) free. Delete or move $(((old - new + KEEP_FREE - free) / GIB + 1)) GiB first, or ask for less."
fi
batteries=$(grep -lx Battery /sys/class/power_supply/*/type 2>/dev/null || true)
if [[ -n "$batteries" ]] && ! cat /sys/class/power_supply/*/online 2>/dev/null | grep -qx 1; then
  die "plug in the charger first"
fi
[[ $mode == do ]] || { say "Nothing was changed. Make a backup, then run it again with --do."; exit; }

save_table
say "Reading everything once, to be sure that the disk is fine. This takes some minutes."
btrfs scrub start -B / | sed 's/^/   /' || die "the disk could not be read without errors. Nothing was changed."
btrfs device stats -c / > /dev/null || die "the disk has errors. Nothing was changed."
say "Making the file system smaller"
btrfs balance start -dusage=20 / > /dev/null
# A little smaller than the partition will be. The end is filled up again afterwards.
goal=$((new - 64 * MIB)) now=$(fs_size) whole=$(fs_size)
while ((now > goal)); do
  now=$((now - 8 * GIB > goal ? now - 8 * GIB : goal))
  if ! btrfs filesystem resize "$devid:$now" / > /dev/null; then
    btrfs filesystem resize "$devid:$whole" / > /dev/null
    die "btrfs could not move everything out of the way. The size is as it was; free more space and try again."
  fi
  echo "   $(human "$now")"
done
(($(fs_size) <= goal)) || die "the file system is still too big. The partition was not changed."
say "Making the partition smaller"
set_partition "$new"
btrfs filesystem resize "$devid:max" / > /dev/null
(($(fs_size) <= new)) || die "the file system is bigger than its partition. Do not restart; run: btrfs filesystem resize $devid:$goal /"
say "Done. $part has $(human "$(size)"), and $want GiB behind it are unused."
say "Start the Saphirre stick and pick: next to the other system."
say "To take it back before that: $(readlink -f "$0") --undo"
