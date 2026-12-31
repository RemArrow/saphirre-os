# Install Saphirre

You need a 64-bit PC with an Intel or AMD processor, 30 GB of disk space (100 GB if you play games), and a USB stick of 4 GB
or more. Computers with Apple's or other ARM chips don't work.

If the computer has another Linux already, it works [without a stick](#without-a-usb-stick), too.

## 1. Make the USB stick

There is no finished release yet. You can get the image in two ways:

- **Download a test build** from the [releases](https://github.com/RemArrow/saphirre-os/releases). It is only for virtual machines, and
  it gets updates from Arch but not Saphirre's own. GitHub doesn't take files over 2 GB, so the image comes in two parts. The text of
  the release says how to join them and check the result. In a virtual machine you don't need a stick: use the image as its DVD, turn
  on UEFI, and go on with [step 4](#4-install).
- **Build it yourself** on a Linux computer, as in the [README](../../README.md#build-it). You get the `.iso` file and the `.sha256`
  file next to it in `out/`.

If you move the files you built to another computer, check that they arrived whole:

- **Windows**, in Terminal: `Get-FileHash .\saphirre-20261216-x86_64.iso`, and compare with the text in the `.sha256` file
- **macOS**, in Terminal: `shasum -a 256 -c saphirre-20261216-x86_64.iso.sha256`
- **Linux**: `sha256sum -c saphirre-20261216-x86_64.iso.sha256`

Your file has another date in its name. Then write the image to the stick with [balenaEtcher](https://etcher.balena.io/).
Everything on the stick gets deleted. Copying the file onto the stick is not enough.

## 2. Make room, if you want to keep Windows or another Linux

Skip this if Saphirre gets a whole disk.

1. In Windows, right-click the Start button and pick **Disk Management**.
2. Right-click the largest partition, usually C:, and pick **Shrink Volume**.
3. Enter 100000 MB, or at least 35000, and click **Shrink**. Leave the new space empty.

If Windows offers too little, open Terminal as administrator, run `powercfg /h off`, restart, and try again.

If Windows encrypts your disk (Settings, Privacy & security, Device encryption), save your recovery key somewhere else first:
Windows may ask for it after step 3 below. You find it at [aka.ms/myrecoverykey](https://aka.ms/myrecoverykey).

**Another Linux** on btrfs, as Manjaro, Fedora and openSUSE set it up, can make room while it runs. Make a backup and plug in
the charger. Then download [make-room.sh](../../tools/make-room.sh) and, for 100 GB, run in its folder:

```sh
sudo bash make-room.sh 100         # says what would happen
sudo bash make-room.sh 100 --do    # does it
sudo bash make-room.sh --undo      # takes the space back, as long as Saphirre isn't there
```

It refuses if the system there would have less than 15 GB left, or if the disk is set up in a way it doesn't know. For ext4 and
others, start a live system and use GParted.

## 3. Start from the stick

1. Restart and open the firmware settings, usually with F2 or Delete right after the computer turns on.
2. Turn **Secure Boot** off. Saphirre does not support it yet.
3. Open the boot menu, usually F12, F11 or F8, and pick the stick. If it is listed twice, take the entry with UEFI.

You now see a desktop that runs from the stick. Try your screen, sound, keyboard and Wi-Fi. Nothing on your disks changes
until you confirm it in the installer. If the screen stays black, start again and pick **Saphirre OS (safe graphics)**.

## 4. Install

The window **Install Saphirre** opens by itself. Connect to the internet first if you want Gaming or Development.

- **Language**: also your keyboard and time zone.
- **Disk**: pick the disk, then what happens to it.
  - **Erase this disk and use all of it** deletes everything on it. This is selected at first.
  - **Install alongside what's there** only uses space that no partition uses. Other systems stay as they are.
  - **Encrypt the disk with a password** protects your files when someone takes the computer. You type the password at every
    start, and nobody can recover your files without it.
- **Account**: your name, and the password for logging in and for changing the system.
- **Software**: Gaming, Development and Rices are ticked. You can add or remove all of these later.
- **Install**: read what will happen, confirm, and wait. It takes a few minutes, longer with downloads.

Take the stick out when the computer restarts. If Windows is on another partition, it is in the start menu of Saphirre, or in
the boot menu from step 3.

## Without a USB stick

A Linux system that starts with GRUB can start the image from its own disk, if that is btrfs or ext4 and not encrypted. Put the
`.iso` and the `.sha256` file in the same folder, download [start-without-stick.sh](../../tools/start-without-stick.sh), and run:

```sh
sudo bash start-without-stick.sh saphirre-20261216-x86_64.iso     # adds an entry to the start menu
sudo bash start-without-stick.sh --undo                           # removes it
```

Turn Secure Boot off as in step 3, restart, and pick **Saphirre OS (without a stick)** at the end of the menu. Your usual system
stays the default. With 6 GB of memory or more, the image runs from memory, and you can install Saphirre next to the other
system on the same disk. Make room first, as in step 2. With less memory, you can only try it.
