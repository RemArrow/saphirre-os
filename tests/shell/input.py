#!/usr/bin/env python3
"""Mouse and keyboard for the preview: speaks KWin's fake-input protocol directly.

  input.py move X Y | click X Y [left|right|middle] [COUNT] | drag X1 Y1 X2 Y2 | down X Y | up X Y | wheel X Y STEPS
  input.py key ctrl+a [KEY...] | hold KEY... | type TEXT | wait SECONDS
Several commands can be chained with "--".
"""
import os, socket, struct, sys, time

BUTTONS = {"left": 0x110, "right": 0x111, "middle": 0x112}
KEYS = {"esc": 1, "backspace": 14, "tab": 15, "enter": 28, "ctrl": 29, "shift": 42, "alt": 56, "space": 57, "f10": 68, "home": 102,
        "up": 103, "pageup": 104, "left": 105, "right": 106, "end": 107, "down": 108, "pagedown": 109, "delete": 111, "mute": 113, "volumedown": 114, "volumeup": 115, "meta": 125, "menu": 127}
for row, first in (("1234567890-=", 2), ("qwertyuiop[]", 16), ("asdfghjkl;'`", 30), ("\\zxcvbnm,./", 43)):
    KEYS.update({c: first + i for i, c in enumerate(row)})
SHIFTED = dict(zip('!@#$%^&*()_+{}:"~|<>?', "1234567890-=[];'`\\,./"))


class Input:
    def __init__(self):
        path = os.environ.get("WAYLAND_DISPLAY", "wayland-0")
        self.s = socket.socket(socket.AF_UNIX)
        self.s.connect(path if path.startswith("/") else os.path.join(os.environ["XDG_RUNTIME_DIR"], path))
        self.send(1, 1, struct.pack("<I", 2))  # wl_display.get_registry -> 2
        self.send(1, 0, struct.pack("<I", 3))  # wl_display.sync -> 3
        found, data = None, b""
        while True:
            data += self.s.recv(65536)
            done = False
            while len(data) >= 8:
                who, what = struct.unpack_from("<II", data)
                size, op = what >> 16, what & 0xFFFF
                if len(data) < size:
                    break
                body, data = data[8:size], data[size:]
                if who == 2 and op == 0:
                    name, n = struct.unpack_from("<II", body)
                    if body[8:8 + n - 1] == b"org_kde_kwin_fake_input":
                        found = name, struct.unpack_from("<I", body, 8 + (n + 3) // 4 * 4)[0]
                done |= who == 3
            if done:
                break
        if not found:
            sys.exit("this compositor has no fake input")
        self.send(2, 0, struct.pack("<I", found[0]) + self.text("org_kde_kwin_fake_input") + struct.pack("<II", min(4, found[1]), 4))
        self.send(4, 0, self.text("test") + self.text("test"))

    @staticmethod
    def text(t):
        b = t.encode() + b"\0"
        return struct.pack("<I", len(b)) + b + b"\0" * (-len(b) % 4)

    def send(self, who, op, body):
        self.s.sendall(struct.pack("<II", who, (8 + len(body)) << 16 | op) + body)

    def move(self, x, y):
        self.send(4, 9, struct.pack("<ii", int(float(x) * 256), int(float(y) * 256)))
        time.sleep(0.03)

    def button(self, name, down):
        self.send(4, 2, struct.pack("<II", BUTTONS[name], down))
        time.sleep(0.04)

    def click(self, x, y, name="left", count=1):
        self.move(float(x) - 1, y)
        self.move(x, y)
        for _ in range(int(count)):
            self.button(name, 1)
            self.button(name, 0)

    def drag(self, x1, y1, x2, y2):
        x1, y1, x2, y2 = map(float, (x1, y1, x2, y2))
        self.move(x1, y1)
        self.button("left", 1)
        for i in range(1, 26):
            self.move(x1 + (x2 - x1) * i / 25, y1 + (y2 - y1) * i / 25)
        self.button("left", 0)

    def down(self, x, y):
        self.move(x, y)
        self.button("left", 1)

    def up(self, x, y):
        self.move(x, y)
        self.button("left", 0)

    def wheel(self, x, y, steps):
        self.move(x, y)
        for _ in range(abs(int(steps))):
            self.send(4, 3, struct.pack("<Ii", 0, (15 if int(steps) > 0 else -15) * 256))
            time.sleep(0.03)

    def press(self, codes):
        for c in codes:
            self.send(4, 10, struct.pack("<II", c, 1))
        time.sleep(0.02)
        for c in reversed(codes):
            self.send(4, 10, struct.pack("<II", c, 0))
        time.sleep(0.02)

    def hold(self, *names):
        """Press keys and leave them down until this program ends."""
        for n in names:
            self.send(4, 10, struct.pack("<II", KEYS[n], 1))
            time.sleep(0.05)

    def key(self, *chords):
        for chord in chords:
            self.press([KEYS[k] for k in chord.split("+")])

    def type(self, text):
        for c in text:
            shift = c.isupper() or c in SHIFTED
            self.press(([KEYS["shift"]] if shift else []) + [KEYS["space" if c == " " else SHIFTED.get(c, c.lower())]])

    def wait(self, seconds):
        time.sleep(float(seconds))


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    one, args = Input(), sys.argv[1:] + ["--"]
    while args:
        end = args.index("--")
        if end:
            getattr(one, args[0])(*args[1:end])
        args = args[end + 1:]
    time.sleep(0.1)
