# Licences

What Saphirre OS is made of, and how we keep the promises that come with it. This is how we understand it, not legal advice.

## Ours

Everything in this repository is under GPL-3.0-or-later ([LICENSE](../LICENSE)), except:

- `facet/` is KDE's KWin 6.8.4 with our changes. Each file names its own licence, mostly GPL-2.0-or-later, and its authors. The texts
  are in `facet/LICENSES`. What we ported to Rust is based on those files and stays under a licence they allow.
- Pictures, wallpapers and the logo are ours, under the same licence as the code.

## On the image

Packages from Arch Linux, unchanged, and our own. Next to every image lies a list, `saphirre-DATE-packages.txt`, with the name, version
and licence of each one. On an installed system the texts are in `/usr/share/licenses`.

- Most of it is free software: the Linux kernel (GPL-2.0), systemd, the GNU tools, KDE's desktop, Qt, Mesa, Firefox and so on.
- Firmware and processor updates (`linux-firmware`, `sof-firmware`, `intel-ucode`, `amd-ucode`) are not free software. Their makers allow
  passing them on unchanged.

Not on the image: Steam, NVIDIA's driver, Claude Code. They are downloaded from Arch or from their makers when someone picks them.
NVIDIA's driver for older cards comes from our own packages, because Arch doesn't have it. Section 1.1 of NVIDIA's licence allows
passing on its Linux driver as long as the compiled files in it stay unchanged and the licence comes along, and allows changing
what comes as source. We only patch the source of the part that is compiled on each computer. The patches lie next to the recipe,
and the licence is in each of the packages.

## Source code

Whoever gives out programs under the GPL also has to offer their source.

- **Ours and Facet**: this repository. Each release `packages-DATE` and each image belongs to one commit, which is tagged.
- **From Arch**: the recipe of every package is at `https://gitlab.archlinux.org/archlinux/packaging/packages/NAME`, under the tag of the
  version in our list. It names the exact source with its checksum. Arch keeps copies of sources at
  `https://geo.mirror.pkgbuild.com/sources/`, and all package files at `https://archive.archlinux.org`.
- **If something can't be found there any more**, open an issue. We provide the source of anything on an image for three years after
  we last gave that image out.

## Names

Arch Linux, KDE, Plasma, KWin, Steam, Proton, NVIDIA, Windows, Claude and Codex are names or trademarks of their owners. We use them to say
what something is. None of them made, checked or recommends Saphirre OS.

## Thank you

KDE made the desktop that Saphirre stands on, and KWin, which Facet is growing out of. Arch Linux packages and tests nearly everything
here. Valve made gamescope and Proton. Morgan made paru. Limine starts it all.
