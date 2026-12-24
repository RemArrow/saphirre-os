import QtQuick
import QtTest

// Walks through the installer the way a person would, with mouse and keyboard,
// saving a picture of every screen and checking the settings that come out.
TestCase {
    id: t
    name: "Installer"
    when: windowShown
    visible: true
    width: 100; height: 100
    property var win
    property string out: "@SHOTS@"

    function find(item, pred) {
        if (!item) return null
        if (item.visible !== false && pred(item)) return item
        const kids = item.children || []
        for (let i = 0; i < kids.length; i++) { const f = find(kids[i], pred); if (f) return f }
        return null
    }
    function byText(s) { const hit = i => (i.text === s || i.title === s) && i.clicked !== undefined
        const f = find(win.contentItem, i => hit(i) && i.kind !== undefined) ?? find(win.contentItem, hit); verify(f, "no control: " + s); return f }
    function field(s) { const f = find(win.contentItem, i => i.label === s && i.echoMode !== undefined); verify(f, "no field: " + s); return f }
    function click(s) { const b = byText(s); if (b.enabled) b.forceActiveFocus(); wait(30); mouseClick(b, b.width / 2, b.height / 2); wait(120) }
    function type(s, text) { const f = field(s); f.forceActiveFocus(); for (const c of text) keyClick(c); wait(30) }
    function shot(n) { wait(200); const img = grabImage(win.contentItem); img.save(t.out + "/" + n + ".png") }

    function test_walkthrough() {
        const c = Qt.createComponent("Saphirre.Installer", "Main")
        verify(c.status === Component.Ready, c.errorString())
        win = c.createObject(null)
        wait(500)
        shot("1-language"); click("Continue")
        verify(!byText("Continue").enabled, "no disk picked yet")
        click("KINGSTON SNV2S500G")
        verify(!byText("Install alongside what's there (needs 30 GB of unused space)").enabled)
        click("How to make room")
        verify(find(win.contentItem, i => (i.text ?? "").includes("Shrink Volume")), "no explanation")
        shot("2-disk-full")
        click("WDC WD10EZEX")
        verify(!find(win.contentItem, i => i.text === "How to make room"), "an old or empty disk has nothing to make room on")
        click("Samsung SSD 990 PRO 1TB")
        verify(!find(win.contentItem, i => i.text === "How to make room"), "there already is room")
        shot("2-disk")
        click("Encrypt the disk with a password")
        type("Disk password", "short")
        verify(!byText("Continue").enabled)
        type("Disk password", "enoughnow"); type("Repeat it", "shortenoughnow")
        shot("2-disk-encrypted")
        verify(byText("Continue").enabled); click("Continue")
        verify(!byText("Continue").enabled)
        verify(field("Your name").activeFocus, "a new page must take the keyboard")
        type("Your name", "Zoe Example"); compare(field("Username").text, "zoe")
        type("Password", "pw1"); type("Repeat the password", "pw")
        verify(!byText("Continue").enabled)
        shot("3-account-mismatch")
        type("Repeat the password", "1"); click("Continue")
        click("Gaming"); click("Claude Code and Codex")
        shot("4-software"); click("Continue")
        verify(!byText("Install").enabled, "must confirm first")
        shot("5-install")
        click("Yes, delete everything on Samsung SSD 990 PRO 1TB")
        verify(byText("Install").enabled)
        // A confirmation is for one target only.
        click("Back"); click("Back"); click("Back")
        click("Install alongside what's there, in 215 GB of unused space")
        click("Continue"); click("Continue"); click("Continue")
        verify(!byText("Install").enabled, "the old confirmation must be gone")
        click("Back"); click("Back"); click("Back"); click("Erase this disk and use all of it")
        click("Continue"); click("Continue"); click("Continue")
        verify(!byText("Install").enabled)
        click("Yes, delete everything on Samsung SSD 990 PRO 1TB")
        click("Install")
        const engine = win.engineForTests
        const got = JSON.parse(engine.started)
        compare(got.disk, "/dev/nvme0n1"); compare(got.disk_id, "a"); compare(got.mode, "erase")
        compare(got.encryption, "shortenoughnow"); compare(got.username, "zoe"); compare(got.full_name, "Zoe Example")
        compare(got.bundles.join(), "dev,coding-agents,rices"); compare(got.locale, "en_US.UTF-8"); compare(got.layout, "us")
        engine.step_title = "Copying Saphirre"; engine.step_index = 2; engine.step_total = 7; engine.progress = 0.42
        shot("6-running")
        engine.state = "failed"; engine.message = "mkfs.btrfs failed: the disk reported an error"
        shot("7-failed")
        engine.state = "done"; shot("8-done")
        win.destroy()
    }
}
