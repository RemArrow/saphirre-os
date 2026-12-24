# Develop

If you left out Development in the installer: `sudo saphirre-bundle add dev`.

| For | Ready | Downloaded when you first use it |
|---|---|---|
| C and C++ | GCC, Clang, CMake, Ninja, Meson, GDB | |
| Rust | | the current stable version, when you first run `cargo` |
| Python | Python, pip, pipx, uv | |
| JavaScript | Node.js, npm | |
| Go, Java | Go, OpenJDK | |
| Containers | Podman, podman-compose, Distrobox | images |
| Around it | Git, GitHub CLI, ripgrep, fd, jq, Neovim, Kate | |

Things that are already set up:

- `npm install -g`, `pipx`, `uv` and `cargo install` put programs into your own folder, without `sudo`, and the terminal finds them.
- Python packages belong in an environment: `python -m venv .venv` or `uv init`. `pip install` without one is refused, so that it can't break the system.
- `podman` works without `sudo`. Short names like `alpine` come from Docker Hub.
- For a project that wants Ubuntu or Fedora: `distrobox create --image ubuntu:26.04 --name work`, then `distrobox enter work`.

Another editor: `sudo pacman -S code`, or Microsoft's own build with `paru -S visual-studio-code-bin`.

Claude Code and Codex are not installed unless you want them: `sudo saphirre-bundle add coding-agents`, then `claude` or `codex` in
a project folder. Both need an account with their makers and send them what they work on.
