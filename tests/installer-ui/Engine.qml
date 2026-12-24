import QtQuick
// Stand-in for the Rust engine. Same names, no disks.
QtObject {
    property string probe
    property string probe_error
    property string state: "idle"
    property string step_title
    property int step_index
    property int step_total
    property real progress: -1
    property string message
    property string warnings
    property string started
    function load() { probe = fake }
    function start(c) { started = c; state = "running" }
    function username_problem(n) { return /^[a-z][a-z0-9_-]*$/.test(n) ? "" : "The username must start with a small letter and use only small letters, numbers, - and _." }
    function hostname_problem(n) { return "" }
    function config_problem(c) { return "" }
    function restart() {}
    readonly property string fake: JSON.stringify({
        uefi: true, locales: ["de_DE.UTF-8", "en_GB.UTF-8", "en_US.UTF-8", "fr_FR.UTF-8", "ja_JP.UTF-8", "pt_BR.UTF-8"],
        layouts: [{ id: "us", name: "English (US)", variants: [{ id: "dvorak", name: "English (Dvorak)" }] }, { id: "de", name: "German", variants: [] }],
        timezones: ["America/New_York", "Europe/Berlin", "UTC"],
        bundles: [{ id: "gaming", name: "Gaming", detail: "Steam, Lutris, controller support and performance tools", default: true, parent: null },
                  { id: "dev", name: "Development", detail: "Compilers, Python, Node, Rust, containers and Git tools", default: true, parent: null },
                  { id: "coding-agents", name: "Claude Code and Codex", detail: "AI coding tools for the terminal; you sign in with your own account", default: false, parent: "dev" }],
        disks: [
            { path: "/dev/nvme0n1", id: "a", model: "Samsung SSD 990 PRO 1TB", size: 1000204886016, table: "gpt", removable: false, blocked: "",
              largest_free: { start: 1, size: 214748364800 },
              partitions: [{ path: "/dev/nvme0n1p1", size: 104857600, fstype: "vfat", label: "", about: "Boot partition" },
                           { path: "/dev/nvme0n1p3", size: 780000000000, fstype: "ntfs", label: "Games", about: "Windows (NTFS)" }] },
            { path: "/dev/sda", id: "b", model: "WDC WD10EZEX", size: 1000204886016, table: "dos", removable: false, blocked: "", largest_free: null, partitions: [] },
            { path: "/dev/sdb", id: "c", model: "USB Flash Drive", size: 16008609792, table: "dos", removable: true, blocked: "This disk is too small (30 GB needed)", largest_free: null, partitions: [] }]
    })
}
