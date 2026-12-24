#!/usr/bin/env python3
"""The Development set on an installed system: the first thing people try with each tool has to work, without sudo and without setup.

Uses the disk left by "install_test.py uefi", without changing it. Downloads about 1 GB.
"""
import subprocess, sys, time
from vm import ROOT, VM
from install_test import DISKS, USER, boot_installed, say, vm_args

NAME = "dev"
FIRST_STEPS = {
    "PATH": "case $PATH in $HOME/.cargo/bin:*|$HOME/.local/bin:*) ;; *) echo $PATH; false;; esac",
    "Rust": "cargo new -q hello && cd hello && cargo run -q | grep 'Hello, world!'",
    "Rust tool": "cd hello && cargo clippy -q && cargo fmt --check",
    "Go": "printf 'package main\\nimport \"fmt\"\\nfunc main() { fmt.Println(\"go ok\") }\\n' > a.go && go run a.go | grep 'go ok'",
    "Java": "printf 'class A { public static void main(String[] a) { System.out.println(\"java ok\"); } }\\n' > A.java && java A.java | grep 'java ok'",
    "C++, CMake, Ninja": "mkdir -p c && cd c && printf '#include <print>\\nint main() { std::println(\"cpp ok\"); }\\n' > m.cpp && printf 'cmake_minimum_required(VERSION 3.30)\\nproject(m CXX)\\nset(CMAKE_CXX_STANDARD 23)\\nadd_executable(m m.cpp)\\n' > CMakeLists.txt && cmake -G Ninja -B b >/dev/null && ninja -C b >/dev/null && b/m | grep 'cpp ok'",
    "Clang and gdb": "cd c && clang++ -std=c++23 -g -fuse-ld=lld -o n m.cpp && gdb -batch -ex run ./n 2>&1 | grep 'cpp ok'",
    "npm install -g": "npm install -g --silent cowsay && command -v cowsay | grep \"$HOME/.local/bin\" && cowsay npm ok | grep 'npm ok'",
    "Python": "python -m venv v && v/bin/pip -q install requests && v/bin/python -c 'import requests; print(\"python ok\")'",
    "pipx": "pipx install --quiet pycowsay >/dev/null 2>&1; command -v pycowsay | grep .local/bin",
    "uv": "uv init -q u && cd u && uv run -q python -c 'print(\"uv ok\")'",
    "podman": "podman run --quiet --rm alpine echo podman ok | grep 'podman ok'",
    "podman, short name nobody knows": "podman pull --quiet library/busybox >/dev/null && podman images | grep docker.io/library/busybox",
    "podman-compose": "mkdir -p pc && cd pc && printf 'services:\\n  a:\\n    image: alpine\\n    command: echo compose ok\\n' > compose.yaml && podman-compose up 2>&1 | grep 'compose ok'",
    "distrobox": "distrobox create --yes --name box --image alpine >/dev/null 2>&1; distrobox enter box -- grep -c Alpine /etc/os-release",
    "makepkg": "mkdir -p mp && cd mp && printf 'pkgname=t\\npkgver=1\\npkgrel=1\\narch=(any)\\npackage() { :; }\\n' > PKGBUILD && makepkg -f >/dev/null 2>&1 && ls t-1-1-any.pkg.tar.zst",
    "git, gh, rg, fd, jq, nvim": "for i in git gh rg fd jq nvim; do $i --version >/dev/null || exit 1; done; echo all here",
    "Codex": "codex --version",
    "Claude Code asks first": "claude --version </dev/null 2>&1 | grep 'in a terminal once'",
    "Claude Code needs an answer": "script -qec 'claude --version' /dev/null </dev/null 2>&1 | tail -3; ! test -e ~/.local/bin/claude",
    "Claude Code": "printf 'y\\n' | script -qec 'claude --version' /dev/null | tail -1 | grep 'Claude Code' && claude --version </dev/null",
}


def main():
    args = vm_args("uefi") | {"name": NAME}
    disk, efi_vars = DISKS / f"{NAME}.qcow2", DISKS / f"{NAME}-vars.fd"
    disk.unlink(missing_ok=True)
    subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", str(args["disks"][0]), "-F", "qcow2", str(disk)], check=True)
    efi_vars.write_bytes(args["vars_file"].read_bytes())
    bad = []
    with VM(**(args | {"disks": [disk], "vars_file": efi_vars}), memory=3072) as vm:
        boot_installed(vm, "uefi")
        vm.run(f"sed -i '1i CacheServer = {vm.serve(ROOT / '.build/cache/pkg')}' /etc/pacman.d/saphirre-mirrorlist")
        vm.run("saphirre-bundle add --noconfirm dev coding-agents 2>&1", 900)
        say(NAME, "installed")
        for what, command in FIRST_STEPS.items():
            started = time.time()
            file = vm.run(f"f=$(mktemp); cat > $f <<'SCRIPT'\n{command}\nSCRIPT\nchmod 644 $f; echo $f")
            # A login shell, like the one the desktop starts from.
            out = vm.run(f"timeout 280 runuser -l {USER} -c 'mkdir -p try && cd try && . {file}' </dev/null", 300, check=False)
            ok = vm.last == 0
            print(f"{'ok   ' if ok else 'FAIL '} {what:<34} {time.time() - started:4.0f}s  {out.splitlines()[-1][:90] if out else ''}", flush=True)
            if not ok:
                bad.append(what)
                print("      " + "\n      ".join(out.splitlines()[-12:]), flush=True)
    disk.unlink()
    say(NAME, "PASS" if not bad else f"FAIL {', '.join(bad)}")
    return bool(bad)


if __name__ == "__main__":
    sys.exit(main())
