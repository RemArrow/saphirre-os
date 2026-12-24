import QtQuick
import Saphirre.Desktop
import "Art.js" as Art
import "Souvenirs.js" as Souv

// Pip itself: simulation + drawing. Everything about the machine comes from `brain` (main.qml).
Item {
    id: stage

    required property var brain
    property bool house: false                              // this is the one inside House.qml
    readonly property bool active: house === brain.indoors  // only one of the two runs at a time
    readonly property bool showing: visible && width > 0 && height > 0 && !!Window.window
        && Window.window.visible && Window.window.visibility !== Window.Minimized
    clip: true

    // Keep the 16-pixel sprite and its headwear inside even the shortest slot.
    readonly property int cell: Math.max(1, Math.floor(house
        ? Math.min(width / 160, height / 76) : Math.min(width / 20, height / 20)))
    readonly property int cols: Math.floor(width / cell)
    readonly property int rows: Math.floor(height / cell)
    readonly property bool homey: cols >= 48
    readonly property bool full: cols >= 100

    // pet state (plain JS object: mutated every tick, no bindings)
    property var p: ({ x: 20, dir: 1, action: "walk", t: 60, step: 0, frame: 0,
                       blink: 40, hopY: 0, hopV: 0, hops: 0, look: 0 })
    property var parts: []
    property string lastMood: "chill"
    property var item: null      // ball or cookie in the lane
    property var knocked: null   // souvenir a cat pushed off the shelf
    property real knockWait: 0
    property bool laser: false   // a cat is after the cursor
    readonly property int gardenX: 46
    readonly property bool hasGarden: full && homey && cols >= 120
    readonly property int treeX: cols - 28
    readonly property bool tree: homey && brain.treeUp
    property var stray: null     // the night visitor, or housemate once it trusts us
    property var fishing: null   // {phase: go|wait|bite, t, idle}
    property var dragon: null
    property int fireworks: 0    // ticks left
    readonly property int pondX: Math.min(cols - 13, full ? 70 : Math.floor(cols / 2))
    property var scene: null     // rare secret event: {kind, t, x}
    property var bug: null       // visiting butterfly
    property real rub: 0         // cursor distance rubbed over Pip
    property bool sleeping: false
    property int skipped: 0
    property bool hovered: false
    property real hoverX: 0
    property real targetX: -1
    property real petX: 20

    readonly property var partColors: ({
        z: "#cfd8ff", heart: "#ff5c8a", bang: "#ffd34d",
        sweat: "#6ec6ff", steam: "#e0e0e0", wind: "#e8f4ff",
        note: Rice.accent,
        crumb: "#c98a4b", drop: "#7fb8ff", snow: "#ffffff",
        flame: "#ff7b2e", c1: "#ff5c8a", c2: "#ffd34d", c3: "#6ee7a8"
    })
    readonly property var hatColors: ({
        w: "#ffffff", r: "#d93a3a", y: "#ffcf3f", p: "#ff6fb1", c: Rice.accent,
        v: "#4a4360", u: "#7a4fb5", g: "#6ee77a", b: Rice.accent, n: "#1f1b2b", d: "#4c9a4a"
    })
    readonly property var thingColors: ({
        r: "#ff5a4f", w: "#ffffff", d: "#d39a55", k: "#4b2f1c", u: "#ffb347",
        p: Rice.accent, y: "#ffcf3f", g: "#5fbf6a", c: Rice.accent, b: "#8a5a3c", s: "#9aa0b0", o: "#2a2438"
    })

    readonly property color bodyColor: brain.config.bodyColor || Rice.text
    readonly property color ink: bodyColor.hslLightness < 0.45 ? "white" : "#201e29"

    Connections {
        target: stage.brain
        enabled: stage.active
        function onPerform(action, detail) { stage.perform(action, detail) }
    }
    onActiveChanged: if (showing) compose()
    onShowingChanged: if (showing) { frame = []; compose() }

    function goToBed() {
        if (homey) setAction("tobed", 1e9); else setAction("sleep", 1e9)
    }

    // moves anything with x/dir/step/frame toward tx; true once there
    function glide(o, tx, v) {
        var d = tx - o.x
        if (Math.abs(d) <= v) { o.x = tx; o.walk = false; return true }
        o.dir = d > 0 ? 1 : -1
        o.x += o.dir * v
        o.step += v
        o.frame = Math.floor(o.step / 2.5) % 2
        o.walk = true
        return false
    }

    // -------------------------------------------------------- secret events
    function startSecret(kind) {
        if (house && (kind === "ufo" || kind === "star")) return
        if (scene || special(p.action)) return
        targetX = -1; item = null; bug = null
        brain.note("secret", kind)
        if (kind === "goldbug") {
            bug = { x: p.x > cols / 2 ? -5 : cols, t: 0, dir: p.x > cols / 2 ? 1 : -1, gold: true }
            setAction("stalk", 1e9)
            return
        }
        scene = { kind: kind, t: 0, x: kind === "ducks" ? -6 : cols }
        if (kind === "ufo") { scene.from = p.x; setAction("abducted", 1e9) }
        if (kind === "star") { if (p.action !== "sleep") setAction("look", 60); brain.say("make a wish!"); brain.addXp(2) }
        if (kind === "ducks") { setAction("look", 90); brain.say("ducks!!") }
    }
    function stepScene() {
        var sc = scene
        if (!sc) return
        sc.t++
        if (sc.kind === "ufo") {
            if (p.action !== "abducted") { p.hidden = false; scene = null; return }
            var t = sc.t
            sc.beam = (t > 45 && t < 80) || (t > 175 && t < 205)
            if (t <= 40) sc.x = cols + (sc.from + 2 - cols) * t / 40
            else if (t > 50 && t <= 80) p.hopY = (t - 50) * 0.6
            if (t === 80) p.hidden = true
            if (t > 80 && t <= 170) sc.x -= 2.5
            if (t === 130) {
                p.x = rnd(Math.max(1, cols - 16))
                sc.to = p.x
            }
            if (t > 135 && t <= 170) sc.x = -14 + (sc.to + 16) * (t - 135) / 35
            if (t === 180) p.hidden = false
            if (t >= 180 && t < 205) p.hopY = (205 - t) * 0.7
            if (t === 205) { p.hopY = 0; p.hopV = 0 }
            if (t > 210) sc.x += 3
            if (t > 225) {
                scene = null
                setAction("sit", 50)
                if (Math.random() < 0.35) { brain.collect("ufo"); brain.say("what's this in my pocket?") }
                else brain.say("…what just happened?")
            }
        } else if (sc.kind === "specter") {
            sc.x -= 0.5
            if (sc.t === 8) {
                spawn("bang", p.x + 7, topY() - 7, 0, 0, 14)
                setAction("cower", 200)
            }
            if (sc.x < -12) scene = null
        } else if (sc.kind === "star") {
            if (sc.t > 22) scene = null
        } else {
            sc.x += 0.55
            if (sc.x > cols + 36) scene = null
        }
    }
    function drawScene(ctx, sprite) {
        var sc = scene, s = cell
        if (!sc) return
        if (sc.kind === "ufo") {
            if (sc.beam) {
                ctx.globalAlpha = 0.3; ctx.fillStyle = "#d8ff8a"
                ctx.fillRect(Math.round(sc.x) * s, 5 * s, 12 * s, (rows - 5) * s)
                ctx.globalAlpha = 1
            }
            sprite(Art.things.saucer, Math.round(sc.x), 0, thingColors)
        } else if (sc.kind === "specter") {
            ctx.globalAlpha = 0.5
            sprite(Art.things.specter, Math.round(sc.x), Math.round(rows - 16 + Math.sin(sc.t / 8) * 3), thingColors)
            ctx.globalAlpha = 1
        } else if (sc.kind === "star") {
            for (var n = 0; n < 9; n++) {
                ctx.globalAlpha = 1 - n / 9; ctx.fillStyle = "#fff6c0"
                ctx.fillRect(Math.round(cols * 0.9 - sc.t * 4 + n) * s, Math.round(sc.t * 0.5 - n * 0.3) * s, s, s)
            }
            ctx.globalAlpha = 1
        } else {
            sprite(Art.things.duck, Math.round(sc.x), rows - 6, thingColors)
            for (var d = 1; d <= 4; d++)
                sprite(Art.things.duckling, Math.round(sc.x - 1 - d * 6), rows - 4 - (Math.floor(sc.t / 4 + d) % 2), thingColors)
        }
    }

    // the stray: a shy visitor after dark; after five cookies it moves in (naps by day, trails Pip at night)
    function stepStray() {
        var z = stray
        if (brain.strayLives) {
            if (!z || !z.home) z = stray = { home: true, x: cols - 12, dir: -1, step: 0, frame: 0, walk: false, hop: 0 }
            var goal = brain.dark ? Math.max(0, Math.min(cols - 10, p.x + (p.x > cols / 2 ? -13 : 18))) : cols - 12
            z.asleep = !brain.dark && Math.abs(z.x - goal) < 2
            if (Math.abs(goal - z.x) > (z.walk ? 1 : 10)) glide(z, goal, 0.4); else z.walk = false
            if (!brain.dark && !z.asleep) glide(z, goal, 0.4)
            return
        }
        if (!z) return
        z.t++
        var spooked = hovered && Math.abs(hoverX / cell - z.x) < 34 - brain.config.strayTrust * 6
        if (spooked && !z.leaving) { z.leaving = true; spawn("bang", z.x + 4, rows - 14, 0, 0, 12) }
        if (z.leaving) {
            if (glide(z, cols + 3, 1.6)) stray = null
        } else if (z.t < 900) {
            var spot = cols - 14
            if (glide(z, spot, 0.35) && brain.config.cookieOut && ++z.eating > 60) {
                brain.strayAte()
                spawn("heart", z.x + 3, rows - 14, 0, -0.25, 24)
                z.t = 800
                z.eating = -9999
            }
        } else z.leaving = true
    }

    // ------------------------------------------------------------- fishing
    function startFishing() {
        if (house) return
        if (fishing) { endFishing(); return }
        if (p.action === "sleep") poke()
        targetX = -1; item = null; bug = null
        fishing = { phase: "go", t: 0, idle: 0, show: 0, kind: "" }
        setAction("fish", 1e9)
        brain.say("click when it dips!")
    }
    function endFishing() {
        fishing = null
        if (p.action === "fish") setAction("sit", 40)
    }
    function stepFish() {
        var f = fishing
        if (!f) return
        if (p.action !== "fish") { fishing = null; return }
        if (f.show > 0) f.show--
        if (f.phase === "go") {
            if (glide(p, Math.max(0, pondX - 17), 1)) { f.phase = "wait"; f.t = 40 + rnd(140); p.dir = 1 }
        } else if (f.phase === "wait") {
            if (--f.t <= 0) { f.phase = "bite"; f.t = 24; spawn("bang", pondX + 10, rows - 11, 0, 0, 20) }
        } else if (--f.t <= 0) {
            f.phase = "wait"; f.t = 40 + rnd(140)
            if (++f.idle >= 5) { brain.say("they're not biting."); endFishing() }
            else brain.say("it got away…")
        }
    }
    function hook() {
        var f = fishing
        if (f.phase === "go") return
        if (f.phase === "wait") brain.say("too soon!")
        else {
            f.idle = 0
            f.kind = Souv.fish()
            f.show = 45
            for (var n = 0; n < 6; n++) spawn("sweat", pondX + 8 + rnd(6), rows - 3, (Math.random() - 0.5), -1, 12, 0.12)
            hop(1, 2)
            brain.caught(f.kind)
        }
        f.phase = "wait"; f.t = 40 + rnd(140)
    }

    // -------------------------------------------------------------- dragon
    function stepDragon() {
        if (!brain.config.dragon) { dragon = null; return }
        var d = dragon
        if (!d) d = dragon = { x: p.x, dir: 1, t: 0, fire: 0, step: 0, frame: 0, walk: false }
        d.t++
        d.asleep = p.action === "sleep"
        var goal = d.asleep ? p.x + 17 : p.x + (p.dir > 0 ? -13 : 18)
        goal = Math.max(0, Math.min(cols - 11, goal))
        if (Math.abs(goal - d.x) > (d.walk ? 1 : 6)) glide(d, goal, 0.9); else d.walk = false
        if (!d.asleep && d.fire <= 0 && Math.random() < 0.002) d.fire = 5      // sneeze
        if (d.fire > 0) {
            d.fire--
            for (var n = 0; n < 2; n++)
                spawn(Math.random() < 0.5 ? "c2" : "flame", d.x + (d.dir > 0 ? 11 : -1), dragonY() + 3, d.dir * (1 + Math.random()), (Math.random() - 0.5) * 0.4, 14)
        }
    }
    function dragonY() { return dragon.asleep ? rows - 8 : Math.round(rows - 15 + Math.sin(dragon.t / 9) * 2) }
    function drawDragon(sprite) {
        if (!dragon) return
        var art = !dragon.asleep && Math.floor(dragon.t / 4) % 2 ? Art.things.dragonA : Art.things.dragonB
        if (dragon.dir < 0) art = art.map(r => r.split("").reverse().join(""))
        sprite(art, Math.round(dragon.x), dragonY(), thingColors)
    }

    function stepFireworks() {
        if (fireworks <= 0) return
        fireworks--
        if (Math.random() > 0.09) return
        var fx = rnd(cols), fy = 4 + rnd(7), col = "c" + (1 + rnd(3))
        for (var n = 0; n < 14; n++) {
            var an = n / 14 * Math.PI * 2, sp = 0.5 + (n % 2) * 0.25
            spawn(col, fx, fy, Math.cos(an) * sp, Math.sin(an) * sp, 18, 0.02)
        }
    }

    function shelfItems() { return house ? Object.keys(Souv.list).filter(k => brain.collection[k]) : Object.keys(Souv.list).reverse().filter(k => brain.collection[k]).slice(0, 4) }

    // where a souvenir sits: {x, y of the plank under it}
    readonly property int shelfX: 62
    function shelfPos(kind, slot) {
        if (!house) return { x: 21 + slot * 6, y: 6 }
        var n = Object.keys(Souv.list).indexOf(kind)
        return { x: shelfX + 2 + n % 10 * 8, y: rows - 62 + Math.floor(n / 10) * 12 }
    }

    // take over from the other stage when Pip goes in or out of the house
    function takeFrom(o) {
        var k = o.cols > 0 ? cols / o.cols : 1
        stray = o.stray && !o.stray.home ? o.stray : null
        if (stray) stray.x += cols - o.cols
        o.stray = null
        for (var t of [stage, o]) {
            t.fishing = null; t.dragon = null; t.scene = null
            t.item = null; t.bug = null; t.knocked = null; t.targetX = -1; t.parts = []
        }
        var a = o.p.action
        p.hidden = false; p.hopY = 0; p.hopV = 0; p.hops = 0
        p.dir = o.p.dir
        p.x = a === "sleep" && o.homey && o.p.x === 2 ? 2 : Math.max(0, Math.min(Math.max(0, cols - 16), o.p.x * k))
        p.action = ["sleep", "study"].indexOf(a) >= 0 ? a : "look"
        p.t = p.action === "look" ? 30 : o.p.t
    }
    Component.onCompleted: if (!house) brain.lane = stage

    function drawRoom(ctx, sprite) {
        var s = cell, w = Math.ceil(width / s), floor = rows - 9
        function box(x, y, bw, bh, col) { ctx.fillStyle = col; ctx.fillRect(x * s, y * s, bw * s, bh * s) }
        box(0, 0, w, rows + 1, Rice.base)
        for (var i = 4; i < w; i += 12) box(i, 0, 2, floor, Rice.surface)
        box(0, floor - 2, w, 2, Rice.line)
        box(0, floor, w, 12, "#8a6548")
        for (i = 0; i < 3; i++) box(0, floor + 2 + i * 3, w, 0.3, "#75533a")
        box(84, rows - 5, 40, 4, Rice.accent); box(86, rows - 4, 36, 2, Rice.selected)

        var wy = Math.max(2, rows - 72)
        box(22, wy, 34, 28, "#8a5a3c")
        box(24, wy + 2, 30, 24, brain.dark ? "#141a3a" : "#8fd0ff")
        var t = Date.now() / 1000
        if (brain.dark) for (i = 0; i < 9; i++) box(26 + i * 37 % 27, wy + 4 + i * 23 % 18, 1, 1, Math.floor(t + i) % 4 ? "#ffffff" : "#8890b8")
        box(45, wy + 5, 5, 5, brain.dark ? "#f4f0d0" : "#ffe14d")
        if (brain.snowing) for (i = 0; i < 16; i++) box(24 + i * 13 % 30, wy + 2 + (t * 4 + i * 7) % 23, 1, 1, "#ffffff")
        box(38, wy + 2, 2, 24, "#8a5a3c"); box(24, wy + 13, 30, 2, "#8a5a3c")

        // door, where everybody comes and goes
        box(cols - 11, rows - 38, 11, 34, "#5d3d28"); box(cols - 10, rows - 37, 10, 33, "#8a5a3c"); box(cols - 8, rows - 21, 2, 2, "#ffcf3f")

        // the whole collection
        for (i = 0; i < 3; i++) { box(shelfX, rows - 62 + i * 12, 82, 1.5, "#8a5a3c"); box(shelfX, rows - 60.5 + i * 12, 82, 0.5, "#4a4d68") }
        for (var kind of shelfItems()) {
            if (knocked && knocked.kind === kind) continue
            var at = shelfPos(kind, 0), art = Souv.list[kind].rows
            sprite(art, at.x, at.y - art.length, Souv.colors)
        }
    }

    // cats and shelves
    function stepKnock() {
        if (knocked) {
            var kn = knocked
            var floor = rows - Souv.list[kn.kind].rows.length
            kn.x += kn.vx; kn.y += kn.vy; kn.vy += 0.25
            if (kn.y >= floor) { kn.y = floor; kn.vy = 0; kn.vx = 0 }
            if (++kn.t > 450) knocked = null       // somebody tidied up
            return
        }
        if (!brain.isCat || !full || Date.now() < knockWait) return
        var mine = shelfItems()
        if (!mine.length) return
        function near(o) { return house ? o.x > shelfX - 8 && o.x < shelfX + 74 : o.x > 8 && o.x < 20 + mine.length * 6 }
        var byMe = ["walk", "sit", "look"].indexOf(p.action) >= 0 && near(p) && Math.random() < 0.0015
        if (byMe) knockOff()
    }
    function knockOff() {
        var mine = shelfItems(), slot = rnd(mine.length)
        knockWait = Date.now() + 4 * 60000
        var at = shelfPos(mine[slot], slot)
        knocked = { kind: mine[slot], x: at.x, y: at.y - Souv.list[mine[slot]].rows.length, vx: 0.3, vy: 0, t: 0 }
        hop(1, 2.4)
        brain.note("knocked")
    }

    // bed, shelf and whatever has been unlocked by leveling up (behind everyone)
    function drawHome(ctx, sprite) {
        if (house) drawRoom(ctx, sprite)
        if (brain.config.cookieOut) sprite(Art.things.cookie, cols - 17, rows - 4, thingColors)
        if (stray) sprite(stray.asleep ? Art.things.curl : Art.things.stray, Math.round(stray.x),
                          rows - (stray.asleep ? 5 : 8 + (stray.walk && stray.frame ? 1 : 0)), thingColors)
        if (!homey) return
        var lv = full ? brain.level : 0
        sprite(Art.things.bed, 0, rows - 8, thingColors)
        if (full && brain.config.eggAt) {
            if (brain.eggWarm) {
                ctx.globalAlpha = 0.25; ctx.fillStyle = "#ff9a3d"
                ctx.fillRect(40 * cell, (rows - 7) * cell, 7 * cell, 7 * cell)
                ctx.globalAlpha = 1
            }
            sprite(Souv.list.egg.rows, 41 + (Math.floor(Date.now() / 150) % 40 === 0 ? 1 : 0), rows - 5, Souv.colors)
        }
        if (lv >= 2) sprite(Art.things.plant, 20, rows - 7, thingColors)
        if (lv >= 3) sprite(brain.hungry ? Art.things.bowl : Art.things.bowlFull, 28, rows - (brain.hungry ? 2 : 3), thingColors)
        if (lv >= 4) {
            if (brain.night) {
                ctx.globalAlpha = 0.15; ctx.fillStyle = "#ffcf3f"
                ctx.fillRect(33 * cell, (rows - 12) * cell, 11 * cell, 12 * cell)
                ctx.globalAlpha = 1
            }
            sprite(Art.things.lamp, 36, rows - 10, thingColors)
        }
        // shelf: the rarest finds first
        if (hasGarden) {
            for (var gp = 0; gp < brain.garden.length; gp++) {
                var pl = brain.garden[gp], gx = gardenX + gp * 7
                sprite(Art.things.pot, gx, rows - 2, thingColors)
                var top = pl.g >= 100 ? Souv.list[pl.kind].rows : pl.g >= 70 ? Art.things.sprout3 : pl.g >= 35 ? Art.things.sprout2 : pl.g >= 8 ? Art.things.sprout1 : Art.things.dirt
                sprite(top, gx, rows - 2 - top.length, pl.g >= 100 ? Souv.colors : thingColors)
                if (brain.thirsty(pl) && Math.floor(Date.now() / 700) % 2) {
                    ctx.fillStyle = "#6ec6ff"
                    ctx.fillRect((gx + 2) * cell, (rows - 11) * cell, cell, 2 * cell)
                }
            }
            if (brain.level >= 5 && brain.garden.length) {      // greenhouse
                var gw = brain.garden.length * 7 + 1
                ctx.globalAlpha = 0.16; ctx.fillStyle = "#bfefff"
                ctx.fillRect((gardenX - 1) * cell, (rows - 10) * cell, gw * cell, 10 * cell)
                ctx.globalAlpha = 0.6
                ctx.fillRect((gardenX - 1) * cell, (rows - 10) * cell, gw * cell, cell)
                ctx.globalAlpha = 1
            }
        }
        if (tree) {
            sprite(Art.things.tree, treeX, rows - 14, thingColors)
            var bulbs = [[5, 4], [4, 6], [7, 7], [3, 9], [6, 10], [8, 11], [2, 11]]
            for (var b = 0; b < bulbs.length; b++) {
                ctx.fillStyle = ["#ff5a4f", "#ffe14d", "#5cc8ff"][(b + Math.floor(Date.now() / 900)) % 3]
                ctx.fillRect((treeX + bulbs[b][0]) * cell, (rows - 14 + bulbs[b][1]) * cell, cell, cell)
            }
        }
        if (house || !full) return
        var mine = shelfItems()
        if (!mine.length) return
        ctx.fillStyle = thingColors.b
        ctx.fillRect(20 * cell, 6 * cell, (mine.length * 6 + 1) * cell, cell)
        for (var i = 0; i < mine.length; i++) {
            if (knocked && knocked.kind === mine[i]) continue
            var rowsArr = Souv.list[mine[i]].rows
            sprite(rowsArr, 21 + i * 6, 6 - rowsArr.length, Souv.colors)
        }
    }

    function stepParts() {
        for (var i = parts.length - 1; i >= 0; i--) {
            var q = parts[i]
            q.x += q.vx; q.y += q.vy; q.vy += q.g
            if (--q.life <= 0) parts.splice(i, 1)
        }
    }

    function rnd(n) { return Math.floor(Math.random() * n) }
    function special(a) { return ["happy", "dance", "chase", "carry", "eat", "flip", "purr", "sugar", "fish", "abducted"].indexOf(a) >= 0 }

    function throwBall(x) {
        if (p.action === "sleep") poke()
        brain.care("hyper", 2)
        brain.note("ball")
        targetX = -1
        if (x < 0) x = p.x < cols / 2 ? cols - 12 : 8
        item = { kind: "ball", x: p.x + 6, y: rows - 12, vx: (x - p.x - 6) / 28, vy: -2.2, home: p.x, held: false, age: 0 }
        setAction("chase", 400)
    }
    // sugar rush now, sugar crash later
    function giveCandy() {
        if (brain.candies >= 3) { brain.say("ugh… tummy hurts"); return }
        if (p.action === "sleep") poke()
        targetX = -1
        var x = p.x + (p.x < cols / 2 ? 1 : -1) * (20 + rnd(20))
        item = { kind: "candy", x: Math.max(2, Math.min(cols - 6, x)), y: 0, vx: 0, vy: 0, home: 0, held: false, age: 0 }
        setAction("chase", 400)
    }
    function feed() {
        if (brain.fullness > 85) { brain.say("too full…"); return }
        if (p.action === "sleep") poke()
        targetX = -1
        var x = p.x + (p.x < cols / 2 ? 1 : -1) * (20 + rnd(20))
        item = { kind: "cookie", x: Math.max(2, Math.min(cols - 6, x)), y: 0, vx: 0, vy: 0, home: 0, held: false, age: 0 }
        setAction("chase", 400)
    }
    function flip() {
        if (p.hopY > 0 && p.action !== "happy" && p.action !== "look") return
        if (p.action === "sleep") poke()
        p.hopY = 0; p.hopV = 2.4; p.hops = 0
        setAction("flip", 9)
    }
    function confetti() {
        for (var n = 0; n < 18; n++)
            spawn("c" + (1 + rnd(3)), p.x + 8, topY(), (Math.random() - 0.5) * 2, -0.4 - Math.random(), 28, 0.07)
    }

    // moves the toy/cookie and returns how fast Pip should run at it (0 = not involved)
    function stepItem() {
        if (!item) return 0
        var it = item
        if (++it.age > 900) { item = null; return 0 }
        if (!it.held) {
            it.x += it.vx; it.y += it.vy; it.vy += 0.35
            if (it.y >= rows - 4) { it.y = rows - 4; it.vy = it.vy > 1 ? -it.vy * 0.55 : 0; it.vx *= 0.8 }
            if (it.x < 0) { it.x = 0; it.vx = -it.vx }
            if (it.x > cols - 4) { it.x = cols - 4; it.vx = -it.vx }
        }
        if (p.action === "chase") {
            var d = it.x + 2 - (p.x + 8)
            if (Math.abs(d) > 1) p.dir = d > 0 ? 1 : -1
            if (Math.abs(d) <= 7) {
                if (it.y < rows - 8 || it.age < 12) return 0
                if (it.kind === "candy") {
                    item = null
                    brain.ateCandy()
                    if (brain.candies >= 3) { brain.say("i feel sick…"); setAction("sit", 90) }
                    else { brain.say("SUGARRRRR"); setAction("sugar", 220) }
                }
                else if (it.kind === "cookie") { item = null; setAction("eat", 34); brain.ate() }
                else if (brain.isCat && Math.random() < 0.6) {      // cats bat it around, then may lose interest
                    it.bats = (it.bats || 0) + 1
                    if (it.bats > 3) { item = null; brain.say("bored now."); setAction("sit", 60) }
                    else { it.vx = p.dir * (1.2 + Math.random()); it.vy = -2.2; it.y = rows - 9; hop(1, 1.5) }
                }
                else { it.held = true; setAction("carry", 400) }
                return 0
            }
            return 1.7
        }
        if (p.action === "carry") {
            var h = it.home - p.x
            if (Math.abs(h) < 2) {
                item = null
                setAction("happy", 30); hop(2, 3)
                brain.addXp(3)
                return 0
            }
            p.dir = h > 0 ? 1 : -1
            return 1.1
        }
        return 0
    }

    function perform(action, detail) {
        switch (action) {
        case "study":
            if (p.action === "sleep") poke()
            targetX = -1; item = null
            setAction("study", 120)
            break
        case "stray":
            if (!stray) stray = { x: cols + 2, dir: -1, t: 0, eating: 0, step: 0, frame: 0, walk: false }
            break
        case "feed":  feed(); break
        case "candy": giveCandy(); break
        case "fish":  startFishing(); break
        case "fire":  if (dragon) { dragon.fire = 50; spawn("heart", dragon.x + 4, 2, 0, -0.1, 20) } break
        case "fireworks": if (p.action === "sleep") poke(); fireworks = 2700; setAction("dance", 200); break
        case "ball":  throwBall(-1); break
        case "flip":  brain.care("hyper", 1); flip(); break
        case "levelup": confetti(); hop(3, 3); break
        case "dance": setAction("dance", 90); break
        case "secret": startSecret(detail); break
        case "zoomies": if (p.action === "sleep") poke(); brain.note("zoomies"); setAction("zoom", 110); break
        }
    }

    function setAction(a, ticks) {
        p.action = a; p.t = ticks
        sleeping = a === "sleep"
    }

    function pickAction() {
        var m = brain.mood
        bug = null
        if (item) return setAction(item.held ? "carry" : "chase", 400)
        if (m === "panic") return setAction("panic", 20 + rnd(30))
        if (brain.focusing && m !== "tired") return setAction("study", 120)
        if (m === "busy") return setAction("run", 30 + rnd(60))
        if (m === "sleepy") return goToBed()
        if (m === "tired")
            return Math.random() < 0.6 ? setAction("sit", 60 + rnd(90)) : setAction("trudge", 40 + rnd(60))
        if (brain.music && Math.random() < 0.75) return setAction("groove", 60 + rnd(90))
        var who = brain.personality
        var r = Math.random()
        if (r > (who === "hyper" ? 0.9 : 0.985)) return flip()
        if (who === "hyper" && r > 0.7) { if (Math.random() < 0.5) p.dir = -p.dir; return setAction("zoom", 20 + rnd(30)) }
        if (brain.config.costume === "pirate" && Math.random() < 0.08) return setAction("bury", 60)
        if (brain.isCat && Math.random() < 0.08) { brain.note("box"); return setAction("box", 160) }
        if (who === "lazy" && r < 0.3) return setAction("sit", 80 + rnd(120))
        if (r > 0.94 && !brain.night) {
            bug = { x: p.dir > 0 ? cols : -5, t: rnd(100), dir: -p.dir }
            return setAction("stalk", 200)
        }
        if (r < 0.5) {
            if (Math.random() < 0.4) p.dir = -p.dir
            setAction("walk", 30 + rnd(75))
        } else if (r < 0.75) {
            setAction("sit", 30 + rnd(60))
        } else {
            setAction("look", 30 + rnd(45))
        }
    }

    function spawn(type, x, y, vx, vy, life, g) {
        parts.push({ type: type, x: x, y: y, vx: vx, vy: vy, life: life, max: life, g: g || 0 })
    }

    function hop(n, v) {
        if (p.hopY === 0 && p.hopV === 0) { p.hopV = v; p.hops = n - 1 }
    }

    function poke() {
        if (brain.config.costume === "dino" && p.action !== "sleep" && Math.random() < 0.5) brain.say("RAWR!")
        if (p.action === "sleep") {
            brain.calmSeconds = 0
            brain.mood = "chill"
            lastMood = "chill"
            spawn("bang", p.x + 7, topY() - 7, 0, 0, 14)
            hop(1, 3)
            setAction("look", 40)
        } else {
            setAction("happy", 30)
            hop(2, 3)
            brain.petted()
            spawn("heart", p.x + 2, topY() - 5, -0.1, -0.3, 22)
            spawn("heart", p.x + 9, topY() - 6, 0.1, -0.35, 22)
        }
    }

    function topY() {
        var lowered = (p.action === "sit" || p.action === "sleep" || p.action === "cower" || p.action === "box" || p.action === "study") ? 1 : 0
        return rows - 14 + lowered - Math.round(Math.min(p.hopY, rows - 16))
    }

    function step() {
        var maxX = Math.max(0, cols - 16)
        stepKnock()
        stepStray()
        stepFish()
        stepDragon()
        stepFireworks()
        stepScene()

        p.x = Math.min(maxX, p.x)
        targetX = Math.min(maxX, targetX)

        // mood changes interrupt whatever we were doing (except being petted)
        if (brain.mood !== lastMood) {
            lastMood = brain.mood
            if (!special(p.action)) pickAction()
        }

        // clingy pets trot after the cursor
        if (hovered && (brain.personality === "clingy" || brain.isCat) && targetX < 0 && ["walk", "sit", "look"].indexOf(p.action) >= 0
                && Math.abs(hoverX / cell - (p.x + 8)) > 14) {
            laser = brain.isCat
            targetX = Math.max(0, Math.min(maxX, hoverX / cell - 8))
        }
        // the "laser dot": keep up with the cursor while it moves, give up when it vanishes
        if (laser) {
            if (!hovered) { laser = false; targetX = -1 }
            else if (targetX < 0) laser = false
            else targetX = Math.max(0, Math.min(maxX, hoverX / cell - 8))
        }

        var watching = hovered && !special(p.action)
                       && ["walk", "sit", "look", "trudge"].indexOf(p.action) >= 0
        var speed = 0

        // music starting/stopping is noticed right away
        if (brain.music && ["walk", "sit", "look"].indexOf(p.action) >= 0 && targetX < 0 && !hovered) setAction("groove", 90)
        else if (!brain.music && p.action === "groove") pickAction()

        var itemSpeed = stepItem()

        if (itemSpeed > 0) {
            speed = itemSpeed
        } else if (p.action === "stalk" && bug) {
            bug.t++
            bug.x += bug.dir * 0.45 + Math.sin(bug.t / 9) * 0.6
            if (bug.x < -6 || bug.x > cols + 6) pickAction()
            else {
                var bd = bug.x + 2 - (p.x + 8)
                if (Math.abs(bd) > 5) { p.dir = bd > 0 ? 1 : -1; speed = 0.6 }
                else if (Math.random() < 0.08) hop(1, 2)
            }
        } else if (targetX >= 0 && ["walk", "sit", "look", "trudge"].indexOf(p.action) >= 0) {
            var d = targetX - p.x
            if (Math.abs(d) < 1) {
                targetX = -1
                setAction("sit", 45)
                spawn("heart", p.x + 6, topY() - 5, 0, -0.3, 20)
            } else {
                p.dir = d > 0 ? 1 : -1
                speed = laser ? 1.7 : 0.9
                if (laser && Math.abs(d) < 10 && Math.abs(d) > 6) hop(1, 2)
                p.action = "walk"
                p.t = Math.max(p.t, 10)
            }
        } else if (!watching) {
            switch (p.action) {
            case "walk":   speed = brain.personality === "hyper" ? 0.75 : brain.personality === "lazy" ? 0.35 : 0.5; break
            case "tobed":
                if (Math.abs(p.x - 2) < 1) { p.x = 2; p.dir = 1; setAction("sleep", 1e9) }
                else { p.dir = p.x > 2 ? -1 : 1; speed = 0.7 }
                break
            case "zoom":   speed = 1.9; break
            case "sugar":
                speed = 2.6
                if (Math.random() < 0.03) p.dir = -p.dir
                if (Math.random() < 0.08) hop(1, 2.4)
                spawn("c" + (1 + rnd(3)), p.x + (p.dir > 0 ? 0 : 15), rows - 3 - rnd(9), -p.dir * 0.3, 0, 12)
                break
            case "trudge": speed = 0.22; break
            case "run":    speed = 1.3; break
            case "dance":
                speed = 0.3
                if (p.t % 8 === 0) { p.dir = -p.dir; hop(1, 2.4) }
                if (p.t % 10 === 0) spawn("note", p.x + (p.dir > 0 ? 15 : -2), topY() + 1, p.dir * 0.2, -0.3, 20)
                break
            case "groove":
                if (p.t % 14 === 0) { p.dir = -p.dir; hop(1, 1.3) }
                if (p.t % 24 === 0) spawn("note", p.x + (p.dir > 0 ? 17 : -5), topY() + 1, p.dir * 0.15, -0.25, 24)
                break
            case "bury":
                if (p.t % 4 === 0) spawn("crumb", p.x + 3 + rnd(10), rows - 2, (Math.random() - 0.5), -0.9, 12, 0.12)
                if (p.t === 4) brain.dug()
                break
            case "eat":
                if (p.t % 4 === 0) spawn("crumb", p.x + 7 + rnd(3), topY() + 9, (Math.random() - 0.5) * 0.8, -0.5, 10, 0.12)
                if (p.t === 4) spawn("heart", p.x + 6, topY() - 5, 0, -0.3, 22)
                break
            case "purr":
                if (p.t % 9 === 0) spawn("heart", p.x + 2 + rnd(9), topY() - 4, (Math.random() - 0.5) * 0.2, -0.25, 22)
                break
            case "panic":
                speed = 2.2
                if (Math.random() < 0.04) p.dir = -p.dir
                if (Math.random() < 0.05) hop(1, 2)
                break
            }
        }

        if (speed > 0) {
            p.x += speed * p.dir
            if (p.x <= 0) { p.x = 0; p.dir = 1 }
            if (p.x >= maxX) { p.x = maxX; p.dir = -1 }
            p.step += speed
            p.frame = Math.floor(p.step / 2.5) % 2
        }

        // where the eyes point
        if (watching) {
            var c = hoverX / cell - (p.x + 8)
            p.look = c > 3 ? 1 : (c < -3 ? -1 : 0)
        } else if (speed > 0) {
            p.look = p.dir
        } else if (p.action === "groove" || p.action === "chase") {
            p.look = p.dir
        } else if (p.action === "look") {
            p.look = [-1, 0, 1, 0][Math.floor(p.t / 12) % 4]
        } else {
            p.look = 0
        }

        if (item && item.held) { item.x = p.x + (p.dir > 0 ? 14 : -2); item.y = rows - 7 - Math.round(Math.min(p.hopY, rows - 16)) }

        // hopping physics
        if (p.action !== "abducted" && (p.hopV !== 0 || p.hopY > 0)) {
            p.hopY += p.hopV
            p.hopV -= brain.config.costume === "astronaut" ? 0.32 : 0.6
            if (p.hopY <= 0) {
                p.hopY = 0
                if (p.hops > 0) { p.hops--; p.hopV = 3 } else p.hopV = 0
            }
        }
        if (p.action === "happy" && p.t % 10 === 0)
            spawn("heart", p.x + 5 + rnd(4), topY() - 4, (Math.random() - 0.5) * 0.3, -0.3, 20)

        // blinking
        if (--p.blink < -2) p.blink = 30 + rnd(70)

        // ambient particles
        var ty = topY()
        if (p.action === "sleep" && Math.random() < 0.25)
            spawn("z", p.x + 12, ty + 1, 0.15, -0.2, 30)
        if ((p.action === "run" && Math.random() < 0.05) || (p.action === "panic" && Math.random() < 0.15)) {
            var side = Math.random() < 0.5 ? -1 : 1
            spawn("sweat", p.x + (side < 0 ? 1 : 14), ty + 3, side * 0.35, -0.5, 10, 0.12)
        }
        if (brain.temp >= 80 && Math.random() < (brain.temp >= 90 ? 0.2 : 0.06))
            spawn("steam", p.x + 4 + rnd(8), ty - 1, (Math.random() - 0.5) * 0.2, -0.35, 18)
        if (brain.fan >= 3800 && Math.random() < 0.15)
            spawn("wind", cols, rnd(Math.max(1, rows - 2)), -2.5, 0, Math.ceil(cols / 2.5) + 4)

        if (!house && brain.snowing && Math.random() < 0.06)
            spawn("snow", rnd(cols), -1, (Math.random() - 0.5) * 0.15, 0.22, Math.ceil(rows / 0.22))
        if (brain.hungry && p.action === "sit" && p.t % 60 === 30) brain.say(["snack?", "cookie…?", "*tummy rumble*"][rnd(3)])

        // particles
        stepParts()

        if (--p.t <= 0) {
            if (p.action === "sugar") {             // the crash
                setAction("sleep", 110)
                brain.say("so… sleepy…")
            } else {
                if (p.action === "flip" && brain.config.costume === "wizard") confetti()
                pickAction()
            }
        }
        sleeping = p.action === "sleep"
        petX = p.x
        // Sitting still, only things like snow move, one pixel in about four ticks. A blink is short, so it always counts.
        var calm = speed === 0 && p.hopY === 0 && !hovered && ["sit", "sleep", "look", "study", "box"].indexOf(p.action) >= 0
        if (!calm || ++skipped >= 4 || p.blink === -1) {
            skipped = 0
            compose()
        }
    }

    // ------------------------------------------------------------- drawing
    function rgb(c) { return [c.r, c.g, c.b] }
    function mix(a, b, t) { return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t] }
    function css(c) { return "rgb(" + Math.round(c[0] * 255) + "," + Math.round(c[1] * 255) + "," + Math.round(c[2] * 255) + ")" }

    // A sprite as horizontal strips of one colour: [x, y, length, letter]. Worked out once per sprite.
    readonly property var known: new WeakMap()
    function strips(rowsArr) {
        var out = known.get(rowsArr)
        if (out) return out
        out = []
        for (var r = 0; r < rowsArr.length; r++)
            for (var k = 0; k < rowsArr[r].length; k++) {
                var from = k, letter = rowsArr[r][k]
                while (rowsArr[r][k + 1] === letter) k++
                if (letter !== "." && letter !== " ") out.push([from, r, k - from + 1, letter])
            }
        known.set(rowsArr, out)
        return out
    }

    // Most ticks change nothing that can be seen, so a frame is noted down first and only painted when it differs from the last.
    // Neighbouring pixels of one colour become one rectangle.
    property var frame: []
    function same(a, b) {
        if (a.length !== b.length) return false
        for (var i = 0; i < a.length; i++)
            for (var k = 0; k < a[i].length; k++)
                if (a[i][k] !== b[i][k]) return false
        return true
    }
    readonly property var recorder: ({
        ops: [], fillStyle: "", globalAlpha: 1,
        fillRect: function (x, y, w, h) {
            var last = this.ops[this.ops.length - 1], color = String(this.fillStyle)
            if (last && last[0] === color && last[1] === this.globalAlpha && last[3] === y && last[5] === h && last[2] + last[4] === x) last[4] += w
            else this.ops.push([color, this.globalAlpha, x, y, w, h])
        },
        clearRect: function () {},
        save: function () { this.ops.push(["save"]) },
        restore: function () { this.ops.push(["restore"]) },
        translate: function (x, y) { this.ops.push(["translate", x, y]) },
        rotate: function (a) { this.ops.push(["rotate", a]) }
    })
    function compose() {
        recorder.ops = []
        recorder.globalAlpha = 1
        draw(recorder)
        if (same(recorder.ops, frame)) return
        frame = recorder.ops
        canvas.requestPaint()
    }
    function paint(ctx) {
        ctx.clearRect(0, 0, width, height)
        var color = "", alpha = -1
        for (var i = 0; i < frame.length; i++) {
            var op = frame[i]
            if (op.length === 6) {
                if (op[0] !== color) ctx.fillStyle = color = op[0]
                if (op[1] !== alpha) ctx.globalAlpha = alpha = op[1]
                ctx.fillRect(op[2], op[3], op[4], op[5])
            } else {
                if (op.length === 1) ctx[op[0]](); else if (op.length === 2) ctx[op[0]](op[1]); else ctx[op[0]](op[1], op[2])
                color = ""; alpha = -1
            }
        }
        ctx.globalAlpha = 1
    }

    function draw(ctx) {
        ctx.clearRect(0, 0, width, height)
        var s = cell

        function px(x, y, col) { ctx.fillStyle = col; ctx.fillRect(Math.round(x) * s, Math.round(y) * s, s, s) }
        function shape(rowsArr, x, y, col) {
            var all = stage.strips(rowsArr), left = Math.round(x), top = Math.round(y)
            for (var i = 0; i < all.length; i++)
                if (all[i][3] === "o") { ctx.fillStyle = col; ctx.fillRect((left + all[i][0]) * s, (top + all[i][1]) * s, all[i][2] * s, s) }
        }

        function drawParts() {
            for (var i = 0; i < parts.length; i++) {
                var q = parts[i]
                ctx.globalAlpha = q.type === "wind" ? 0.55 : Math.min(1, q.life / Math.max(4, q.max * 0.4))
                shape(Art.shapes[q.type], q.x, q.y, partColors[q.type])
            }
            ctx.globalAlpha = 1
        }
        drawHome(ctx, sprite)
        if (!active) { sprite(Art.things.cottage, 2, rows - 14, thingColors); return }
        if (fishing) {
            for (var wx = 0; wx < 24; wx++) {
                px(pondX + wx, rows - 1, "#2f6fb5")
                if (wx > 1 && wx < 22) px(pondX + wx, rows - 2, (wx + Math.floor(Date.now() / 400)) % 6 ? "#3f8fd8" : "#8fc8ff")
            }
        }
        drawDragon(sprite)
        if (knocked) sprite(Souv.list[knocked.kind].rows, Math.round(knocked.x), Math.round(knocked.y), Souv.colors)
        if (p.hidden) {
            drawScene(ctx, sprite)
            drawParts()
            return
        }

        // colors: tint toward red as the CPU heats up
        var base = brain.config.costume === "dino" ? [0.44, 0.74, 0.4] : rgb(bodyColor)
        var heat = Math.max(0, Math.min(1, (brain.temp - 65) / 25))
        var bodyC = mix(base, [1, 0.42, 0.33], heat * 0.85)
        var pal = { o: ink, k: ink, b: css(bodyC), l: css(mix(bodyC, [1, 1, 1], 0.6)), d: css(mix(bodyC, [0.35, 0.15, 0.05], 0.4)), p: "#f59ab0" }
        var body = Art.bodyFor(brain.config.look)
        var dark = ink, white = bodyColor, pink = "#f59ab0"

        var ox = Math.round(p.x)
        var oy = topY()
        var a = p.action
        var seated = a === "sit" || a === "sleep" || a === "cower" || a === "box" || a === "study"

        function sprite(rowsArr, x, y, colors) {
            var all = stage.strips(rowsArr), left = Math.round(x), top = Math.round(y)
            for (var i = 0; i < all.length; i++) {
                ctx.fillStyle = colors[all[i][3]]
                ctx.fillRect((left + all[i][0]) * s, (top + all[i][1]) * s, all[i][2] * s, s)
            }
        }

        ctx.save()
        if (a === "flip") {                         // spin around the middle of the body; quarter turns keep the pixels crisp
            var turn = Math.round((9 - p.t) / 9 * 4) * Math.PI / 2 * p.dir
            ctx.translate((ox + 8) * s, (oy + 7) * s)
            ctx.rotate(turn)
            ctx.translate(-(ox + 8) * s, -(oy + 7) * s)
        }

        var k
        sprite(body, ox, oy, pal)
        if (!seated) {
            var f = (a === "walk" || a === "run" || a === "panic" || a === "trudge" || a === "chase" || a === "carry" || a === "stalk" || a === "zoom" || a === "sugar" || a === "tobed" || (a === "fish" && p.walk)) && !(hovered && (a === "walk" || a === "trudge"))
                    ? (p.frame ? Art.feet.a : Art.feet.b) : Art.feet.stand
            if (p.hopY > 0) f = Art.feet.b
            for (k = 0; k < 16; k++) if (f[k] === "o") px(ox + k, oy + 13, dark)
        }

        // face
        var lk = p.look
        var eyes = "open", mouth = "smile"
        if (a === "sleep") { eyes = "closed"; mouth = "snore" }
        else if (a === "panic") { eyes = "wide"; mouth = "open" }
        else if (a === "run") { mouth = "tongue" }
        else if (a === "happy" || a === "dance") { eyes = "happy"; mouth = "tongue" }
        else if (a === "cower") { eyes = "closed"; mouth = "flat" }
        else if (a === "fish") { mouth = "flat" }
        else if (a === "bury") { eyes = "half"; mouth = "tongue" }
        else if (a === "study") { mouth = "flat" }
        else if (a === "abducted") { eyes = "wide"; mouth = "open" }
        else if (a === "tobed") { eyes = "half"; mouth = "flat" }
        else if (a === "sugar") { eyes = "wide"; mouth = "tongue" }
        else if (a === "zoom") { mouth = "tongue" }
        else if (a === "purr") { eyes = "happy"; mouth = "smile" }
        else if (a === "groove") { eyes = "closed"; mouth = "smile" }
        else if (a === "flip" || a === "carry") { eyes = "happy"; mouth = "open" }
        else if (a === "chase") { mouth = "tongue" }
        else if (a === "stalk") { eyes = "up"; mouth = "flat" }
        else if (a === "eat") { mouth = Math.floor(p.t / 3) % 2 ? "open" : "flat" }
        else if (a === "trudge" || (a === "sit" && brain.mood === "tired")) { eyes = "half"; mouth = "flat" }
        else if (a === "look") { mouth = "flat" }
        if (eyes === "open" && p.blink < 0) eyes = "closed"

        var exs = [4 + lk, 10 + lk]
        for (var e = 0; e < 2; e++) {
            var ex = ox + exs[e], ey = oy + 6
            switch (eyes) {
            case "open":
                px(ex, ey, dark); px(ex + 1, ey, dark); px(ex, ey + 1, dark); px(ex + 1, ey + 1, dark)
                px(ex + (lk < 0 ? 0 : 1), ey, white)
                break
            case "closed":
                px(ex, ey + 1, dark); px(ex + 1, ey + 1, dark)
                break
            case "half":
                px(ex, ey + 1, dark); px(ex + 1, ey + 1, dark); px(ex, ey, pal.l)
                break
            case "wide":
                px(ex, ey, white); px(ex + 1, ey, white); px(ex, ey + 1, white); px(ex + 1, ey + 1, white)
                px(ex + (p.dir > 0 ? 1 : 0), ey + 1, dark)
                break
            case "happy":
                px(ex, ey, dark); px(ex + 1, ey, dark); px(ex - 1, ey + 1, dark); px(ex + 2, ey + 1, dark)
                break
            case "up":
                px(ex, ey, dark); px(ex + 1, ey, dark); px(ex, ey + 1, white); px(ex + 1, ey + 1, white)
                break
            }
        }
        px(ox + 2, oy + 8, pink); px(ox + 13, oy + 8, pink)

        var mx = ox + 7 + lk, my = oy + 8
        switch (mouth) {
        case "smile":
            px(mx - 1, my, dark); px(mx + 2, my, dark); px(mx, my + 1, dark); px(mx + 1, my + 1, dark)
            break
        case "flat":
            px(mx, my + 1, dark); px(mx + 1, my + 1, dark)
            break
        case "open":
            px(mx, my, dark); px(mx + 1, my, dark); px(mx, my + 1, dark); px(mx + 1, my + 1, dark)
            break
        case "tongue":
            px(mx, my, dark); px(mx + 1, my, dark); px(mx, my + 1, pink); px(mx + 1, my + 1, pink)
            break
        case "snore":
            if (Math.floor(Date.now() / 1600) % 2) px(mx + 1, my + 1, dark)
            break
        }

        if (a === "study") {                        // reading glasses
            var gl = Rice.accent
            for (k = 3; k <= 12; k++) if (k < 7 || k > 8) { px(ox + k, oy + 5, gl); px(ox + k, oy + 8, gl) }
            for (k = 6; k <= 7; k++) { px(ox + 3, oy + k, gl); px(ox + 6, oy + k, gl); px(ox + 9, oy + k, gl); px(ox + 12, oy + k, gl) }
            px(ox + 7, oy + 6, gl); px(ox + 8, oy + 6, gl)
        }

        // headwear
        if (brain.music && a !== "sleep") {
            var hp = Rice.accent, hd = Rice.muted
            for (k = 5; k <= 10; k++) px(ox + k, oy + 2, hd)
            px(ox + 4, oy + 3, hd); px(ox + 11, oy + 3, hd)
            px(ox + 2, oy + 4, hd); px(ox + 3, oy + 4, hd); px(ox + 12, oy + 4, hd); px(ox + 13, oy + 4, hd)
            for (k = 5; k <= 8; k++) {
                px(ox - 1, oy + k, hp); px(ox, oy + k, hp); px(ox + 15, oy + k, hp); px(ox + 16, oy + k, hp)
            }
        } else {
            var hat = Art.hats[brain.hatFor(a === "sleep")]
            if (hat) sprite(hat, ox + 4, oy + 4 - hat.length, hatColors)
        }
        ctx.restore()

        if (a === "study") {
            sprite(Art.things.book, ox + 3, rows - 3, thingColors)
            sprite(Art.things.pile, ox > cols - 28 ? ox - 9 : ox + 17, rows - 3, thingColors)
        }
        if (a === "box") sprite(Art.things.box, ox - 1, rows - 5, thingColors)
        if (brain.isCat && hovered && a !== "sleep" && Math.abs(hoverX / s - (ox + 8)) > 8) {
            px(Math.floor(hoverX / s), rows - 3, "#ff2b2b"); px(Math.floor(hoverX / s) + 1, rows - 3, "#ff2b2b")
            px(Math.floor(hoverX / s), rows - 2, "#ff2b2b"); px(Math.floor(hoverX / s) + 1, rows - 2, "#ff2b2b")
        }

        if (a === "sleep" && homey && Math.abs(p.x - 2) < 2) sprite(Art.things.bedFront, 0, rows - 2, thingColors)
        drawScene(ctx, sprite)
        if (item) sprite(Art.things[item.kind], Math.round(item.x), Math.round(item.y), thingColors)
        if (bug && a === "stalk")
            sprite(Math.floor(bug.t / 4) % 2 ? Art.things.bugA : Art.things.bugB, Math.round(bug.x),
                   Math.max(0, Math.round(rows - 20 + Math.sin(bug.t / 7) * 2)), bug.gold ? ({ u: "#ffe14d", w: "#fffbe0" }) : thingColors)

        if (brain.config.costume === "pirate" && a !== "sleep") {       // eyepatch
            for (k = 9; k <= 12; k++) { px(ox + k, oy + 6, "#1f1b2b"); px(ox + k, oy + 7, "#1f1b2b") }
            for (k = 2; k <= 13; k++) px(ox + k, oy + 5, "#1f1b2b")
        }
        if (brain.config.costume === "dino")
            for (k = 1; k <= 15; k += 3) px(ox + k, oy + 9, "#4c9a4a")
        if (brain.config.costume === "astronaut") {                     // helmet
            ctx.globalAlpha = 0.22
            for (var hy = 2; hy <= 10; hy++) for (k = -1; k <= 16; k++) px(ox + k, oy + hy, "#bfe8ff")
            ctx.globalAlpha = 0.8
            for (k = 0; k <= 15; k++) px(ox + k, oy + 11, "#c9ccd6")
            for (hy = 3; hy <= 6; hy++) px(ox + 14, oy + hy, "#ffffff")
            ctx.globalAlpha = 1
        }
        if (fishing && fishing.phase !== "go") {
            for (k = 0; k < 7; k++) px(ox + 14 + k, oy + 9 - k, "#8a5a3c")
            var dip = fishing.phase === "bite" ? 1 + Math.floor(Date.now() / 120) % 2 : 0
            var lx0 = ox + 20, ly0 = oy + 3, lx1 = pondX + 10, ly1 = rows - 4 + dip
            ctx.globalAlpha = 0.5
            for (k = 0; k <= 12; k++) px(lx0 + (lx1 - lx0) * k / 12, ly0 + (ly1 - ly0) * k / 12, "#ffffff")
            ctx.globalAlpha = 1
            px(lx1, ly1, "#ff4b4b"); px(lx1 + 1, ly1, "#ff4b4b"); px(lx1, ly1 + 1, "#ffffff"); px(lx1 + 1, ly1 + 1, "#ffffff")
            if (fishing.show > 0) sprite(Souv.list[fishing.kind].rows, ox + 6, Math.max(0, oy - 8), Souv.colors)
        }

        // particles
        drawParts()
    }

    Canvas {
        id: canvas
        anchors.fill: parent
        onPaint: if (stage.showing) stage.paint(getContext("2d"))
    }

    Rectangle {
        id: bubble
        visible: stage.brain.bubbleText !== "" && stage.active && width >= 32
        height: stage.house ? 30 : Math.min(stage.height - 4, Math.max(16, stage.height * 0.5))
        width: Math.min(bubbleLabel.implicitWidth + 12, Math.max(0, stage.width - 18 * stage.cell))
        radius: 4
        color: Rice.raised
        border.color: Rice.accent
        border.width: 1
        readonly property real rightEdge: (stage.petX + 17) * stage.cell
        readonly property bool onRight: rightEdge + 4 + width <= stage.width
        x: onRight ? rightEdge + 4 : Math.max(0, stage.petX * stage.cell - width - 4)
        y: Math.max(0, (stage.rows - 14) * stage.cell + 2)
        Rectangle {   // tail pointing at Pip
            width: 6; height: 6; rotation: 45
            color: Rice.raised; border.color: Rice.accent; border.width: 1
            x: bubble.onRight ? -3 : bubble.width - 3
            y: bubble.height / 2 - 3
            z: -1
        }
        Text {
            id: bubbleLabel
            anchors.fill: parent
            anchors.leftMargin: 6; anchors.rightMargin: 6
            verticalAlignment: Text.AlignVCenter
            textFormat: Text.PlainText
            text: stage.brain.bubbleText
            color: Rice.text
            font.pixelSize: Math.max(9, Math.round(bubble.height * 0.55))
            elide: Text.ElideRight
        }
    }

    Timer {
        // No continuous animation while asleep. One occasional frame moves the Zs.
        interval: stage.sleeping && stage.brain.mood === "sleepy" && !stage.scene
                  && !stage.fireworks && (!stage.stray || stage.stray.home) ? 2000 : 66
        running: stage.showing && stage.active
        repeat: true
        onTriggered: stage.step()
    }

    MouseArea {
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton | Qt.MiddleButton
        onEntered: stage.hovered = true
        onExited: stage.hovered = false
        onPositionChanged: mouse => {
            var over = mouse.x / stage.cell >= stage.p.x && mouse.x / stage.cell <= stage.p.x + 16
            stage.rub = over ? stage.rub + Math.abs(mouse.x - stage.hoverX) : 0
            stage.hoverX = mouse.x
            if (stage.active && stage.rub > 140) {          // rubbed back and forth: purr (a sleeping pet stays asleep)
                stage.rub = 0
                stage.brain.petted()
                if (stage.p.action === "sleep") stage.spawn("heart", stage.p.x + 6, stage.topY() - 4, 0, -0.25, 22)
                else if (!stage.special(stage.p.action)) stage.setAction("purr", 45)
            }
        }
        onDoubleClicked: mouse => {
            var vx = mouse.x / stage.cell
            if (stage.active && mouse.button === Qt.LeftButton && vx >= stage.p.x - 1 && vx <= stage.p.x + 17 && !stage.fishing) {
                stage.brain.care("hyper", 1)
                stage.flip()
            }
        }
        onClicked: mouse => {
            var vx = mouse.x / stage.cell
            if (!stage.active) { stage.brain.openHouse(); return }
            if (stage.house && mouse.y / stage.cell < stage.rows - 26) {
                var vy = mouse.y / stage.cell
                if (vx >= 22 && vx <= 56) stage.brain.say(stage.brain.dark ? "look at the stars!" : "nice view")
                else for (var kind of stage.shelfItems()) {
                    var at = stage.shelfPos(kind, 0)
                    if (Math.abs(vx - at.x - 2.5) < 4 && vy <= at.y && vy > at.y - 8) stage.brain.say(Souv.list[kind].name + " ×" + stage.brain.collection[kind])
                }
                return
            }
            if (stage.fishing) { stage.hook(); return }
            if (stage.knocked && Math.abs(vx - stage.knocked.x - 2) < 4) { stage.knocked = null; return }   // put it back
            var onPip = vx >= stage.p.x - 1 && vx <= stage.p.x + 17
            if (stage.full && stage.homey && stage.brain.config.eggAt && !onPip && vx >= 40 && vx < 46) {
                stage.brain.warmEgg(false)
                stage.spawn("heart", 41, stage.rows - 12, 0, -0.25, 20)
                return
            }
            if (stage.tree && !onPip && mouse.button === Qt.LeftButton && vx >= stage.treeX && vx <= stage.treeX + 11) { stage.brain.trimTree(); return }
            if (stage.hasGarden && !onPip && mouse.button === Qt.LeftButton && vx >= stage.gardenX) {
                var plot = Math.floor((vx - stage.gardenX) / 7)
                if (plot < stage.brain.garden.length) {
                    var did = stage.brain.touchPlant(plot)
                    for (var dr = 0; dr < 5; dr++)
                        stage.spawn(did === "pick" ? "heart" : "drop", stage.gardenX + plot * 7 + stage.rnd(5), stage.rows - 12, 0, did === "pick" ? -0.3 : 0.6, 12)
                    return
                }
            }
            if (!stage.house && stage.homey && !onPip && mouse.button === Qt.LeftButton && vx < 18) { stage.brain.openHouse(); return }
            if (stage.bug && stage.bug.gold && Math.abs(vx - stage.bug.x - 2) < 7) {   // caught it!
                stage.bug = null
                stage.brain.collect("goldbug")
                stage.brain.say("caught it!")
                stage.confetti()
                stage.brain.addXp(15)
                stage.setAction("happy", 40)
                return
            }
            if (mouse.button === Qt.MiddleButton) stage.throwBall(vx)
            else if (vx >= stage.p.x - 1 && vx <= stage.p.x + 17) stage.poke()
            else if (stage.p.action !== "sleep")
                stage.targetX = Math.max(0, Math.min(stage.cols - 16, vx - 8))
        }
    }
}
