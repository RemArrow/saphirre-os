"""Run Saphirre in a QEMU virtual machine and drive it: serial console, keyboard, mouse, screenshots."""
import atexit, base64, fcntl, gzip, json, os, re, shutil, signal, socket, struct, subprocess, sys, tempfile, time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "out"
OVMF = Path("/usr/share/edk2/x64")


# Being stopped from outside must still shut the virtual machine down.
signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))


class Timeout(Exception):
    pass


class VM:
    current = None  # the one started last
    lock = None

    def __init__(self, name, disks, iso=None, uefi=True, memory=2560, cpus=4, vars_file=None, net=True, vulkan=False, sleep=False):
        self.vulkan = vulkan
        self.name, self.dir = name, Path(tempfile.mkdtemp(prefix=f"saphirre-{name}-"))
        self.log = open(OUT / f"vm-{name}.log", "ab")
        self.buffer = ""
        args = ["qemu-system-x86_64", "-name", name, "-enable-kvm", "-cpu", "host", "-smp", str(cpus), "-m", str(memory),
                "-audio", "none",
                "-device", "qemu-xhci", "-device", "usb-tablet", "-device", "usb-kbd", "-device", "virtio-rng-pci",
                "-serial", f"unix:{self.dir}/serial,server=on,wait=off", "-qmp", f"unix:{self.dir}/qmp,server=on,wait=off"]
        if vulkan:
            # Lends this computer's graphics card to the machine; the guest needs vulkan-virtio.
            args += ["-machine", "q35,memory-backend=ram", "-object", f"memory-backend-memfd,id=ram,size={memory}M,share=on",
                     "-display", "egl-headless,rendernode=/dev/dri/renderD128", "-vnc", f"unix:{self.dir}/vnc",
                     "-device", "virtio-vga-gl,xres=1280,yres=800,blob=true,venus=true,hostmem=2G"]
        else:
            # QEMU empties its virtio card during deep sleep, and nothing in the machine can bring the picture back.
            args += ["-machine", "q35", "-display", "none", "-device", ("VGA" if sleep else "virtio-vga") + ",xres=1280,yres=800"]
        if sleep:
            args += ["-global", "ICH9-LPC.disable_s3=0"]
        args += ["-nic", "user,model=virtio-net-pci" if net else "none"]
        if uefi:
            self.vars = Path(vars_file) if vars_file else self.dir / "vars.fd"
            if not self.vars.exists():
                shutil.copy(OVMF / "OVMF_VARS.4m.fd", self.vars)
            args += ["-drive", f"if=pflash,format=raw,readonly=on,file={OVMF}/OVMF_CODE.4m.fd",
                     "-drive", f"if=pflash,format=raw,file={self.vars}"]
        for i, d in enumerate(disks):
            args += ["-drive", f"if=none,id=d{i},file={d},format=qcow2,cache=unsafe,discard=unmap",
                     "-device", f"virtio-blk-pci,drive=d{i},serial=TESTDISK{i},bootindex={i + 1}"]
        if iso:
            # Root shell on the serial port, granted from outside; the image itself has no such login.
            args += ["-smbios", "type=11,value=io.systemd.credential:agetty.autologin=root"]
            # As a USB stick, the way people will really boot it.
            args += ["-drive", f"if=none,id=stick,file={iso},format=raw,readonly=on",
                     "-device", "usb-storage,drive=stick,removable=on,bootindex=0"]
        self._wait_for_memory(memory)
        # If this computer runs out of memory, the machine goes before anyone's programs do. See tools/common.sh.
        self.proc = subprocess.Popen(["choom", "-n", "900", "--", *args], stdout=self.log, stderr=self.log)
        VM.current = self
        VM.starting.close()
        atexit.register(self.close)  # whatever happens, leave no virtual machine behind
        self.serial = self._connect("serial")
        self.qmp_file = self._connect("qmp").makefile("rw")
        json.loads(self.qmp_file.readline())
        self.qmp("qmp_capabilities")

    @staticmethod
    def _wait_for_memory(megabytes):
        """Several tests may run at once, but not next to a big build (one_at_a_time in tools/common.sh)."""
        if not VM.lock:
            main = ROOT / ".build/main"  # see tools/worktree.sh
            VM.lock = open((Path(main.read_text().strip()) if main.exists() else ROOT / ".build") / "heavy.lock", "a+")
            fcntl.flock(VM.lock, fcntl.LOCK_SH)
        # One at a time from here until QEMU runs, so that two don't count on the same memory.
        VM.starting = open(Path(VM.lock.name).with_name("vm-start.lock"), "a+")
        fcntl.flock(VM.starting, fcntl.LOCK_EX)
        for _ in range(1800):  # the test next to it may take this long
            free = int(re.search(r"MemAvailable:\s+(\d+)", Path("/proc/meminfo").read_text())[1]) // 1024 - VM._promised()
            if free > megabytes + 1500:
                return
            time.sleep(1)
        raise RuntimeError(f"not enough free memory for a virtual machine ({free} MB)")

    @staticmethod
    def _promised():
        """What the running machines may still take, in megabytes. They only take it when they use it."""
        total = 0
        for process in Path("/proc").glob("[0-9]*"):
            try:
                args = (process / "cmdline").read_bytes().split(b"\0")
                if b"qemu-system" in args[0]:
                    used = int(re.search(r"VmRSS:\s+(\d+)", (process / "status").read_text())[1]) // 1024
                    total += max(0, int(args[args.index(b"-m") + 1]) - used)
            except (OSError, ValueError, TypeError):
                pass  # it just ended, or it is not one of ours
        return total

    def _connect(self, name):
        for _ in range(100):
            if self.proc.poll() is not None:
                raise RuntimeError(f"QEMU stopped; see {self.log.name}")
            try:
                s = socket.socket(socket.AF_UNIX)
                s.connect(str(self.dir / name))
                return s
            except OSError:
                time.sleep(0.05)
        raise Timeout(f"no {name} socket")

    def qmp(self, command, **arguments):
        self.qmp_file.write(json.dumps({"execute": command, "arguments": arguments}) + "\n")
        self.qmp_file.flush()
        while True:
            reply = json.loads(self.qmp_file.readline())
            if "error" in reply:
                raise RuntimeError(f"{command}: {reply['error']['desc']}")
            if "return" in reply:
                return reply["return"]

    def load_tools(self):
        """Use the command line tools as last compiled, instead of the ones on the disk."""
        folder = ROOT / ".build/target/release"
        server = subprocess.Popen([sys.executable, "-m", "http.server", "0", "--bind", "127.0.0.1", "-d", str(folder)],
                                  stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, env=os.environ | {"PYTHONUNBUFFERED": "1"})
        try:
            port = re.search(r"port (\d+)", server.stdout.readline())[1]
            self.run(f"cd /usr/bin && for t in boot bundle snapshot update; do curl -fsS -o saphirre-$t http://10.0.2.2:{port}/saphirre-$t; done; sync; cd /", 60)
        finally:
            server.terminate()
            server.wait()

    def serve(self, folder):
        """Offer a folder of this computer to the machine over HTTP. Returns the address to use inside."""
        server = subprocess.Popen([sys.executable, "-m", "http.server", "0", "--bind", "127.0.0.1", "-d", str(folder)],
                                  stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, env=os.environ | {"PYTHONUNBUFFERED": "1"})
        atexit.register(server.kill)
        return "http://10.0.2.2:" + re.search(r"port (\d+)", server.stdout.readline())[1]

    # --- serial console
    ESCAPES = re.compile(r"\x1b(\[[0-9;?]*[ -/]*[@-~]|\][^\x07\x1b]*(\x07|\x1b\\)|[()][A-Z0-9]|[=>])")

    def _read(self, timeout):
        """Add whatever the console sent to the buffer."""
        self.serial.settimeout(max(0.05, timeout))
        try:
            data = self.serial.recv(65536)
        except socket.timeout:
            if self.proc.poll() is not None:
                raise RuntimeError(f"{self.name}: the VM stopped")
            return
        if not data:
            raise RuntimeError(f"{self.name}: the serial console closed")
        self.log.write(data)
        self.log.flush()
        # Only clean up the end; an escape sequence may have arrived in two pieces.
        cut = max(0, len(self.buffer) - 300)
        tail = self.buffer[cut:] + data.decode(errors="replace").replace("\r", "")
        self.buffer = self.buffer[:cut] + self.ESCAPES.sub("", tail)

    def wait(self, pattern, timeout):
        """Wait for text on the console. Returns the match; drops everything up to its end."""
        end, rx = time.time() + timeout, re.compile(pattern)
        seen = 0
        while True:
            # Only look at new text, or long output takes forever.
            if m := rx.search(self.buffer, max(0, seen - 400)):
                self.before = self.buffer[:m.start()]
                self.buffer = self.buffer[m.end():]
                return m
            seen = len(self.buffer)
            if "job control turned off" in self.buffer or "Kernel panic" in self.buffer:
                raise RuntimeError(f"{self.name}: boot stopped early:\n{self.buffer[-2500:]}")
            if time.time() >= end:
                raise Timeout(f"{self.name}: no {pattern!r} within {timeout}s. Last output:\n{self.buffer[-1500:]}")
            self._read(min(end - time.time(), 1))

    def send(self, text):
        self.serial.sendall(text.encode())

    def shell_ready(self, timeout=20):
        """Quiet the shell so that command output can be read back exactly."""
        self.send("exec bash --norc --noprofile\n")
        time.sleep(0.5)
        self.send("stty -echo; PROMPT_COMMAND=; PS0=; PS1=; PS2=; bind 'set enable-bracketed-paste off'; TERM=dumb; echo sh''ell-ready\n")
        self.wait("shell-ready\n", timeout)

    def run(self, command, timeout=30, check=True):
        """Run a command in the serial shell; returns its output."""
        self.buffer = ""
        self.send(f"{{ {command}\n}} 2>&1; printf '@@%s@@\\n' $?\n")
        code = self.wait(r"@@(\d+)@@\n", timeout)[1]
        self.last = int(code)
        if check and code != "0":
            raise RuntimeError(f"{self.name}: {command!r} failed ({code}):\n{self.before}")
        return self.before.strip()

    def fetch(self, command, timeout=30):
        """Like run(), for long output: the serial line only carries about 11 KB/s."""
        return gzip.decompress(base64.b64decode(self.run(f"(set -o pipefail; {command} | gzip -9 | base64 -w0; echo)", timeout))).decode()

    # --- screen, keyboard, mouse
    def shot(self, path):
        path = Path(path)
        path.parent.mkdir(parents=True, exist_ok=True)
        if self.vulkan:  # QEMU's own screen pictures don't work with a borrowed graphics card
            vnc_picture(self.dir / "vnc").save(path)
            return path
        self.qmp("screendump", filename=str(path), format="png")
        return path

    def key(self, *keys):
        """Press keys together, for example key('ctrl', 'a')."""
        self.qmp("send-key", keys=[{"type": "qcode", "data": k} for k in keys])
        time.sleep(0.05)

    def type(self, text):
        names = {" ": "spc", "-": "minus", "\n": "ret", ".": "dot", "/": "slash", "\t": "tab"}
        for c in text:
            if c.isupper():
                self.key("shift", c.lower())
            else:
                self.key(names.get(c, c))

    def move(self, x, y, width=1280, height=800):
        pos = [{"type": "abs", "data": {"axis": a, "value": int(v * 32767 / m)}} for a, v, m in (("x", x, width), ("y", y, height))]
        self.qmp("input-send-event", events=pos)
        time.sleep(0.1)

    def click(self, x, y):
        self.move(x, y)
        for down in (True, False):
            self.qmp("input-send-event", events=[{"type": "btn", "data": {"button": "left", "down": down}}])
            time.sleep(0.08)

    def close(self):
        if self.proc.poll() is None:
            try:
                self.qmp("quit")
                self.proc.wait(10)
            except Exception:
                self.proc.kill()
        shutil.rmtree(self.dir, ignore_errors=True)

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()


def vnc_picture(path):
    """One picture of the screen from a VNC server without a password."""
    from PIL import Image
    with socket.socket(socket.AF_UNIX) as s:
        s.settimeout(20)
        s.connect(str(path))
        f = s.makefile("rb")
        s.sendall(f.read(12))  # the version, unchanged
        assert 1 in f.read(f.read(1)[0]), "the VNC server wants a password"
        s.sendall(b"\1")
        assert f.read(4) == bytes(4)
        s.sendall(b"\1")
        width, height = struct.unpack(">HH", f.read(4))
        f.read(16)
        f.read(struct.unpack(">I", f.read(4))[0])
        # 32 bits per pixel, blue first; plain pixels only; the whole screen.
        s.sendall(struct.pack(">Bxxx4B3H3Bxxx", 0, 32, 24, 0, 1, 255, 255, 255, 16, 8, 0) + struct.pack(">BxHi", 2, 1, 0))
        s.sendall(struct.pack(">BB4H", 3, 0, 0, 0, width, height))
        picture = Image.new("RGB", (width, height))
        while (kind := f.read(1)[0]) != 0:
            assert kind == 2, f"unexpected VNC message {kind}"  # 2 is a beep
        for _ in range(struct.unpack(">xH", f.read(3))[0]):
            x, y, w, h, encoding = struct.unpack(">4Hi", f.read(12))
            assert encoding == 0
            picture.paste(Image.frombytes("RGB", (w, h), f.read(w * h * 4), "raw", "BGRX"), (x, y))
        return picture


def new_disk(path, size="40G"):
    path = Path(path)
    path.unlink(missing_ok=True)
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", str(path), size], check=True)
    return path


def latest_iso():
    isos = sorted(OUT.glob("saphirre-*.iso"), key=lambda p: p.stat().st_mtime)
    if not isos:
        raise SystemExit("no ISO in out/; run tools/build-iso.sh")
    return isos[-1]
