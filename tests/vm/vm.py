"""Run Saphirre in a QEMU virtual machine and drive it: serial console, keyboard, mouse, screenshots."""
import json, os, re, shutil, socket, subprocess, tempfile, time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "out"
OVMF = Path("/usr/share/edk2/x64")


class Timeout(Exception):
    pass


class VM:
    def __init__(self, name, disks, iso=None, uefi=True, memory=3072, cpus=4, vars_file=None, net=True):
        self.name, self.dir = name, Path(tempfile.mkdtemp(prefix=f"saphirre-{name}-"))
        self.log = open(OUT / f"vm-{name}.log", "ab")
        self.buffer = ""
        args = ["qemu-system-x86_64", "-name", name, "-enable-kvm", "-cpu", "host", "-smp", str(cpus), "-m", str(memory),
                "-machine", "q35", "-display", "none", "-device", "virtio-vga,xres=1280,yres=800", "-audio", "none",
                "-device", "qemu-xhci", "-device", "usb-tablet", "-device", "usb-kbd", "-device", "virtio-rng-pci",
                "-serial", f"unix:{self.dir}/serial,server=on,wait=off", "-qmp", f"unix:{self.dir}/qmp,server=on,wait=off"]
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
            # As a USB stick, the way people will really boot it.
            args += ["-drive", f"if=none,id=stick,file={iso},format=raw,readonly=on",
                     "-device", "usb-storage,drive=stick,removable=on,bootindex=0"]
        self.proc = subprocess.Popen(args, stdout=self.log, stderr=self.log)
        self.serial = self._connect("serial")
        self.qmp_file = self._connect("qmp").makefile("rw")
        json.loads(self.qmp_file.readline())
        self.qmp("qmp_capabilities")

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

    # --- serial console
    def wait(self, pattern, timeout):
        """Wait for text on the serial console. Returns the match and drops everything up to it."""
        end, rx = time.time() + timeout, re.compile(pattern)
        while True:
            if m := rx.search(self.buffer):
                self.buffer = self.buffer[m.end():]
                return m
            if "job control turned off" in self.buffer or "Kernel panic" in self.buffer:
                raise RuntimeError(f"{self.name}: boot stopped early:\n{self.buffer[-2500:]}")
            left = end - time.time()
            if left <= 0:
                raise Timeout(f"{self.name}: no {pattern!r} within {timeout}s. Last output:\n{self.buffer[-1500:]}")
            self.serial.settimeout(min(left, 1))
            try:
                data = self.serial.recv(65536)
            except socket.timeout:
                if self.proc.poll() is not None:
                    raise RuntimeError(f"{self.name}: the VM stopped")
                continue
            if not data:
                raise RuntimeError(f"{self.name}: the serial console closed")
            self.log.write(data)
            self.log.flush()
            self.buffer = re.sub(r"\x1b(\[[0-9;?]*[ -/]*[@-~]|\][^\x07\x1b]*(\x07|\x1b\\)|[()][A-Z0-9]|[=>])", "",
                                 self.buffer + data.decode(errors="replace").replace("\r", ""))

    def send(self, text):
        self.serial.sendall(text.encode())

    def shell_ready(self, timeout=20):
        """Quiet the shell so that command output can be read back exactly."""
        self.send("stty -echo; PROMPT_COMMAND=; PS0=; PS1=; PS2=; bind 'set enable-bracketed-paste off'; TERM=dumb; echo sh''ell-ready\n")
        self.wait("shell-ready\n", timeout)

    def run(self, command, timeout=30, check=True):
        """Run a command in the serial shell; returns its output."""
        self.buffer = ""
        self.send(f"{{ {command}\n}} 2>&1; printf '@@%s@@\\n' $?\n")
        m = self.wait(r"(?s)(.*?)@@(\d+)@@\n", timeout)
        if check and m[2] != "0":
            raise RuntimeError(f"{self.name}: {command!r} failed ({m[2]}):\n{m[1]}")
        return m[1].strip()

    # --- screen, keyboard, mouse
    def shot(self, path):
        path = Path(path)
        path.parent.mkdir(parents=True, exist_ok=True)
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

    def click(self, x, y, width=1280, height=800):
        pos = [{"type": "abs", "data": {"axis": a, "value": int(v * 32767 / m)}} for a, v, m in (("x", x, width), ("y", y, height))]
        self.qmp("input-send-event", events=pos)
        time.sleep(0.1)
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
