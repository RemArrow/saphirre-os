import QtQuick
import QtQuick.Layouts
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import "Souvenirs.js" as Souv

PlasmoidItem {
    id: root

    readonly property string petName: Plasmoid.configuration.petName || "Pip"

    readonly property bool vertical: Plasmoid.formFactor === PlasmaCore.Types.Vertical
    readonly property int room: Math.max(24, config.roamWidth)
    Plasmoid.constraintHints: Plasmoid.CanFillArea
    Layout.fillWidth: vertical
    Layout.fillHeight: !vertical
    Layout.minimumWidth: vertical ? 0 : 24
    Layout.minimumHeight: vertical ? 24 : 0
    Layout.preferredWidth: vertical ? -1 : room
    Layout.preferredHeight: vertical ? room : -1
    Layout.maximumWidth: vertical ? Infinity : room
    Layout.maximumHeight: vertical ? room : Infinity

    Vitals { id: vitals }
    readonly property real temp: vitals.temp
    readonly property real fan: vitals.fan
    readonly property bool charging: vitals.charging

    signal perform(string action, string detail)
    function act(action, detail) { perform(action, detail || "") }

    // ------------------------------------------------- music, clock, hunger, levels
    readonly property var config: Plasmoid.configuration

    // Loader: Plasma's MPRIS module is private API, so if it ever changes only the music reaction dies
    Loader { id: musicLoader; active: root.config.reactToMusic; source: "Music.qml" }
    readonly property bool music: config.reactToMusic && !!musicLoader.item && musicLoader.item.playing
    readonly property string track: musicLoader.item ? musicLoader.item.label : ""
    onTrackChanged: { if (music && track) note("songs"); announce() }
    function announce() { if (music && track) say("♪ " + track) }
    onMusicChanged: if (music && track) say("♪ " + track)

    property date clock: new Date()
    readonly property bool night: clock.getHours() >= 23 || clock.getHours() < 6
    readonly property bool snowing: config.seasonal && clock.getMonth() === 11

    // fullness: 100 right after a feast, drops 10 per hour, never below 0 and nothing bad happens
    readonly property real fullness: Math.max(0, config.fullness - Math.max(0, clock.getTime() - config.fedAt) / 360000)
    readonly property bool hungry: fullness < 20
    readonly property int level: Math.floor(Math.sqrt(config.xp / 10)) + 1

    function ate() {
        clock = new Date()
        var f = Math.min(100, fullness + 35)
        config.fedAt = clock.getTime()
        config.fullness = f
        care("lazy", 2)
        note("fed")
        addXp(5)
    }
    // at most 3 an hour before it's too much
    property var candyTimes: []
    readonly property int candies: candyTimes.filter(t => clock.getTime() - t < 3600e3).length
    function ateCandy() {
        clock = new Date()
        candyTimes = candyTimes.filter(t => Date.now() - t < 3600e3).concat([Date.now()])
        care("hyper", 2)
        note("candy")
        addXp(2)
    }
    property real lastPetted: 0
    function petted() {          // xp at most every 20 s, so clicking madly doesn't farm levels
        if (Date.now() - lastPetted < 20000) return
        lastPetted = Date.now()
        care("clingy", 1)
        note("pet")
        addXp(1)
    }
    function addXp(n) {
        var before = level
        config.xp = config.xp + n
        if (level > before) { note("level", level); say("level " + level + "!"); act("levelup") }
    }
    function hatFor(asleep) {
        if (config.costume && !asleep) return config.costume
        if (config.hat && config.hat !== "auto") return config.hat
        if (asleep && night) return "nightcap"
        if (!config.seasonal) return "none"
        var m = clock.getMonth() + 1, d = clock.getDate()
        if ((m === 12 && d === 31) || (m === 1 && d === 1)) return "party"
        if (m === 12) return "santa"
        if (m === 10 && d >= 24) return "witch"
        return "none"
    }
    Timer { interval: 60000; running: true; repeat: true; onTriggered: {
        root.clock = new Date()
        root.rollDay()
        root.maybeSecret()
        root.tendGarden()
        root.strayCheck()
        if (root.temp >= 75) root.warmEgg(true)      // a hard-working CPU is a fine incubator
        root.newYear()
        if (Date.now() - root.lastCare > 3 * 3600e3) root.trait("lazy", 0.02)      // left alone: goes a bit couch potato
        if (root.personality === "clingy" && Date.now() - root.lastCare > 3600e3 && root.mood === "chill" && Math.random() < 0.05)
            root.say(["hey… hey.", "miss you", "pet me?"][Math.floor(Math.random() * 3)])
    } }
    Component.onCompleted: {
        if (!config.fedAt) { config.fullness = 60; config.fedAt = Date.now() }
        rollDay()
        tendGarden()
        Qt.callLater(newYear)
    }

    function parse(s, fallback) { try { return JSON.parse(s) || fallback } catch (e) { return fallback } }

    // ---------------------------------------------------------------- diary
    // config.today tallies the current day; at midnight it becomes a diary entry.
    readonly property var diary: parse(config.diary, [])
    readonly property string todayText: compose(parse(config.today, {}))
    function note(kind, value) {
        rollDay()
        var t = parse(config.today, {})
        if (value === undefined) t[kind] = (t[kind] || 0) + 1
        else {
            t[kind] = t[kind] || []
            if (t[kind].indexOf(value) < 0) t[kind].push(value)
        }
        config.today = JSON.stringify(t)
    }
    function rollDay() {
        var d = Qt.formatDate(new Date(), "yyyy-MM-dd")
        var t = parse(config.today, {})
        if (t.d === d) return
        if (t.d) config.diary = JSON.stringify([{ d: t.d, text: compose(t) }].concat(diary).slice(0, 120))
        config.today = JSON.stringify({ d: d })
    }
    function compose(t) {
        function times(n) { return n === 1 ? "once" : n === 2 ? "twice" : n + " times" }
        var seed = 0
        for (var i = 0; i < (t.d || "").length; i++) seed = seed * 31 + t.d.charCodeAt(i)
        seed = Math.abs(seed)
        function one(a) { return a[seed % a.length] }
        var s = []
        if (t.pet) s.push("Got petted " + times(t.pet) + (t.pet >= 5 ? one([". Excellent service.", "!! Best day."]) : "."))
        if (t.fed) s.push("Ate " + (t.fed === 1 ? "a cookie" : t.fed + " cookies") + (t.fed >= 3 ? ". Regret nothing." : "."))
        if (t.candy) s.push(t.candy >= 3 ? "Ate SO much candy. My tummy regrets it. I don't." : "Had candy and ran at the speed of LIGHT.")
        if (t.ball) s.push("Chased the ball " + times(t.ball) + ".")
        if (t.songs) s.push("Danced to " + (t.songs === 1 ? "a song" : t.songs + " songs") + ".")
        if (t.found) s.push("Found: " + t.found.map(k => Souv.list[k] ? Souv.list[k].name.toLowerCase() : k).join(", ") + ".")
        if (t.box) s.push(one(["Sat in a box. It was a good box.", "Found a box. I live there now."]))
        if (t.zoomies) s.push("Ran very fast for no reason.")
        if (t.knocked) s.push(one(["Knocked something off a shelf. No regrets.", "Something fell off the shelf. I was nowhere near it."]))
        if (t.newyear) s.push("HAPPY NEW YEAR! There were fireworks and I stayed up!")
        if (t.hatched) s.push("THE EGG HATCHED. I'm a big sibling now.")
        if (t.fished) s.push("Went fishing and caught " + (t.fished === 1 ? "one thing" : t.fished + " things") + ".")
        if (t.stray) s.push(t.stray.indexOf("moved in") >= 0 ? "The shy one from outside LIVES HERE NOW!!" : "Somebody small ate the cookie in the dark.")
        if (t.focused) s.push("Studied hard with my human.")
        if (t.planted) s.push("Planted a seed!")
        if (t.watered) s.push("Watered the garden.")
        if (t.panic) s.push("The computer got really hot and I panicked.")
        if (t.level) s.push("I'm level " + t.level[t.level.length - 1] + " now!")
        for (var e of t.secret || []) s.push(({
            ufo: "I don't remember part of the afternoon. My ears smell like space.",
            specter: "Saw something see-through at 3 AM. We don't talk about it.",
            goldbug: "There was a GOLDEN butterfly!!",
            star: "Saw a shooting star. My wish is a secret.",
            ducks: "Ducks came by. Several. No further questions."
        })[e] || "")
        if (!s.length) s.push(one(["Quiet day. Looked at the taskbar.", "Nothing happened. I practiced sitting.", "Walked left. Walked right. Solid day."]))
        if (t.who) s.push(({ clingy: "I hope they come back soon.", hyper: "I'm NOT EVEN TIRED.", lazy: "Anyway, nap time." })[t.who] || "")
        return s.filter(x => x).join(" ")
    }
    onMoodChanged: if (mood === "panic") note("panic")
    onPersonalityChanged: { var t = parse(config.today, {}); t.who = personality; config.today = JSON.stringify(t) }

    // ------------------------------------------------- collection
    readonly property var collection: parse(config.collection, {})
    function collect(kind) {
        var c = parse(config.collection, {})
        c[kind] = (c[kind] || 0) + 1
        config.collection = JSON.stringify(c)
        config.souvenirs = config.souvenirs + 1
        note("found", kind)
    }
    Loader {
        id: bookLoader
        property int tab: 0
        active: false
        sourceComponent: Component { Book { brain: root; startTab: bookLoader.tab; visible: true; onClosing: Qt.callLater(() => bookLoader.active = false) } }
    }
    function openBook(tab) {
        bookLoader.tab = tab || 0
        if (bookLoader.item) { bookLoader.item.showTab(tab || 0); bookLoader.item.raise(); bookLoader.item.requestActivate() } else bookLoader.active = true
    }

    // -------------------------------------------------------------- garden
    readonly property var garden: parse(config.garden, [])      // [{ kind, g: 0..100, w: last watered }]
    function plantSeed() {
        if (config.seeds < 1 || garden.length >= 3) return
        config.seeds = config.seeds - 1
        tendGarden(true)
        var kind = Math.random() < 0.1 ? "moonbloom" : Souv.any(Souv.garden)
        config.garden = JSON.stringify(garden.concat([{ kind: kind, g: 0, w: Date.now() }]))
        if (garden.length === 1) config.gardenAt = Date.now()
        say("grow, little guy!")
        note("planted")
    }
    function thirsty(pl) { return pl.g < 100 && clock.getTime() - pl.w > 24 * 3600e3 }
    function tendGarden(force) {
        var now = Date.now(), since = now - config.gardenAt
        if (!garden.length || (!force && since < 10 * 60000)) return
        var m = clock.getMonth()
        var cold = config.seasonal && (m === 11 || m <= 1)
        var rate = 100 / (72 * 3600e3) * (cold && level < 5 ? 0.2 : 1)
        config.garden = JSON.stringify(garden.map(pl => {
            // only the time it had water for counts
            var ms = Math.max(0, Math.min(now, pl.w + 24 * 3600e3) - config.gardenAt)
            var g = Math.min(100, pl.g + ms * rate)
            if (g >= 100 && pl.g < 100) say("something bloomed!")
            return { kind: pl.kind, g: g, w: pl.w }
        }))
        config.gardenAt = now
    }
    function touchPlant(i) {
        tendGarden(true)
        var list = garden.slice(), pl = list[i]
        if (!pl) return ""
        if (pl.g >= 100) {
            list.splice(i, 1)
            config.garden = JSON.stringify(list)
            collect(pl.kind)
            addXp(5)
            config.seeds += Math.random() < 0.3 ? 2 : 1
            if (findEgg(0.25)) return "pick"
            say("picked a " + Souv.list[pl.kind].name.toLowerCase() + "!")
            return "pick"
        }
        list[i] = { kind: list[i].kind, g: list[i].g, w: Date.now() }
        config.garden = JSON.stringify(list)
        note("watered")
        say(Math.round(list[i].g) + "% grown")
        return "water"
    }

    // A focus session keeps its own deadline even when the panel is hidden.
    property real focusUntil: 0
    property bool focusing: false
    readonly property int focusLeft: focusing ? Math.max(1, Math.ceil((focusUntil - clock.getTime()) / 60000)) : 0
    function setFocus(on) {
        clock = new Date()
        focusing = on
        if (on) {
            focusUntil = Date.now() + 25 * 60000
            focusTimer.restart()
            act("study")
            say("25 minutes. let's go!")
        } else focusTimer.stop()
    }
    Timer {
        id: focusTimer
        interval: 25 * 60000
        onTriggered: {
            root.focusing = false
            root.addXp(10)
            root.note("focused")
            root.act("levelup")
            root.say("we did it! take five")
        }
    }

    function changeHat() {
        const hats = ["auto", "none", "crown", "tophat", "witch", "santa", "party", "nightcap"]
        config.costume = ""
        config.hat = hats[(hats.indexOf(config.hat) + 1) % hats.length]
        say("hat: " + config.hat)
    }

    // ------------------------------------------------------------ costumes
    readonly property var costumes: ["", "pirate", "wizard", "astronaut", "dino"]
    function dressUp() {
        config.costume = costumes[(costumes.indexOf(config.costume) + 1) % costumes.length]
        say(({ pirate: "ARRR!", wizard: "abracadabra!", astronaut: "one small step…", dino: "RAWR!" })[config.costume] || "just me again")
    }
    property string dugOn: ""
    function dug() {                // pirates turn up one coin a day
        var today = Qt.formatDate(new Date(), "yyyy-MM-dd")
        if (dugOn === today || Math.random() > 0.15) return
        dugOn = today
        collect("coin")
        say("buried treasure!")
    }

    // -------------------------------------------------------------- dragon
    readonly property string dragonName: "Ember"
    function findEgg(chance) {
        if (collection.egg || config.eggAt || config.dragon || Math.random() >= chance) return false
        collect("egg")
        say("a dragon egg! keep it warm!")
        return true
    }
    readonly property bool eggWarm: config.eggDay === Qt.formatDate(clock, "yyyy-MM-dd")
    function startEgg() { config.eggAt = Date.now(); config.eggDays = 0; config.eggDay = ""; say("keep it warm!") }
    function warmEgg(quiet) {
        if (!config.eggAt) return
        var today = Qt.formatDate(new Date(), "yyyy-MM-dd")
        if (config.eggDay === today) { if (!quiet) say("already toasty!"); return }
        config.eggDay = today
        config.eggDays = config.eggDays + 1
        if (config.eggDays < 7) { say("egg: day " + config.eggDays + " of 7"); return }
        config.eggAt = 0
        config.dragon = true
        note("hatched")
        addXp(50)
        act("levelup")
        say(dragonName + " hatched!!!")
    }

    // ------------------------------------------------------------- fishing
    function caught(kind) {
        collect(kind)
        addXp(kind === "koi" ? 25 : kind === "boot" ? 1 : 2)
        note("fished")
        if (findEgg(0.08)) return
        if (kind === "koi") say("THE LEGENDARY KOI!!!")
        else say(kind === "boot" ? "a soggy boot." : "a " + Souv.list[kind].name.toLowerCase() + "!" + (isCat && Math.random() < 0.4 ? " …i ate it." : ""))
    }

    // ------------------------------------------------------------ new year
    readonly property bool partyNight: config.seasonal && ((clock.getMonth() === 11 && clock.getDate() === 31 && clock.getHours() >= 20)
                                       || (clock.getMonth() === 0 && clock.getDate() === 1 && clock.getHours() < 1))
    Timer {
        interval: 1000; repeat: true; running: root.partyNight
        onTriggered: {
            var d = new Date()
            if (d.getMonth() === 11 && d.getHours() === 23 && d.getMinutes() === 59 && d.getSeconds() >= 50) root.say(String(60 - d.getSeconds()) + "!")
            if (d.getMonth() === 0 && d.getDate() === 1) root.newYear()
        }
    }
    function newYear() {            // at midnight, or whenever it's first seen on January 1st
        var d = new Date()
        if (!config.seasonal || d.getMonth() !== 0 || d.getDate() !== 1 || config.nyYear === d.getFullYear()) return
        config.nyYear = d.getFullYear()
        clock = d
        collect("sparkler")
        note("newyear")
        act("fireworks")
        say("HAPPY NEW YEAR " + d.getFullYear() + "!!!")
    }

    // ------------------------------------------------------- night visitor
    readonly property bool dark: clock.getHours() >= 20 || clock.getHours() < 5
    readonly property string strayName: "Smudge"
    readonly property bool strayLives: config.strayTrust >= 5
    function strayCheck() {
        var today = Qt.formatDate(new Date(clock.getTime() - 6 * 3600e3), "yyyy-MM-dd")     // one night = one date
        if (!dark || strayLives || focusing || config.strayDay === today) return
        if (Math.random() < (config.cookieOut ? 1 / 12 : 1 / 60)) act("stray")
    }
    function strayAte() {
        config.cookieOut = false
        config.strayDay = Qt.formatDate(new Date(Date.now() - 6 * 3600e3), "yyyy-MM-dd")
        config.strayTrust = config.strayTrust + 1
        note("stray", strayLives ? "moved in" : "visited")
        if (strayLives) { say(strayName + " moved in!!"); addXp(25); act("levelup") }
    }

    // ------------------------------------------------------------ holidays
    readonly property bool isCat: config.look === "cat"
    readonly property bool treeUp: config.seasonal && (clock.getMonth() === 11 || (clock.getMonth() === 0 && clock.getDate() <= 6))
    readonly property int daysToGo: 25 - clock.getDate()

    function trimTree() {
        const missing = Souv.holiday.filter(kind => !collection[kind])
        if (!missing.length) { say("happy holidays!"); return }
        const kind = Souv.any(missing)
        collect(kind)
        say(Souv.list[kind].name + "!")
    }

    // rolled once a minute
    function maybeSecret() {
        if (focusing) return
        var h = clock.getHours(), r = Math.random(), kind = ""
        if (h === 3 && r < 1 / 40) kind = "specter"
        else if ((h >= 20 || h < 5) && r < 1 / 150) kind = "star"
        else if (!night && r < 1 / 400) kind = "goldbug"
        else if (r > 1 - 1 / 600) kind = "ufo"
        else if (!night && r > 1 - 1 / 300) kind = "ducks"
        if (!kind && isCat && Math.random() < (h === 3 ? 1 / 12 : night ? 0 : 1 / 400)) { act("zoomies"); return }
        if (kind) act("secret", kind)
    }

    // --------------------------------------------------------- personality
    // Three scores fed by how Pip is treated, halving every 3 days. The clear leader is its personality.
    property real lastCare: Date.now()
    readonly property string personality: {
        var s = [["clingy", config.clingy], ["hyper", config.hyper], ["lazy", config.lazy]]
        s.sort((a, b) => b[1] - a[1])
        return s[0][1] >= 8 && s[0][1] >= s[1][1] * 1.25 ? s[0][0] : ""
    }
    function trait(name, n) {
        var before = personality
        var now = Date.now()
        var k = config.traitAt ? Math.pow(0.5, Math.max(0, now - config.traitAt) / (3 * 86400e3)) : 1
        var v = { clingy: config.clingy * k, hyper: config.hyper * k, lazy: config.lazy * k }
        v[name] += n
        config.clingy = v.clingy; config.hyper = v.hyper; config.lazy = v.lazy
        config.traitAt = now
        if (personality && personality !== before)
            say(({ clingy: "you're my favorite ♥", hyper: "I'm SO FULL OF ENERGY", lazy: "effort is overrated…" })[personality])
    }
    function care(name, n) { lastCare = Date.now(); trait(name, n) }

    // sensors need a moment after login; don't announce the charger until they've settled
    property bool settled: false
    Timer { interval: 15000; running: true; onTriggered: root.settled = true }
    property real lastZap: 0
    onChargingChanged: if (settled && charging && Date.now() - lastZap > 300000) { lastZap = Date.now(); say("mmm, electricity ⚡") }

    Plasmoid.contextualActions: [
        PlasmaCore.Action { text: root.petName + "'s House"; icon.name: "go-home"; onTriggered: root.openHouse() },
        PlasmaCore.Action { text: root.petName + "'s Book"; icon.name: "view-calendar-journal"; onTriggered: root.openBook() },
        PlasmaCore.Action { text: "Feed " + root.petName; icon.name: "food"; onTriggered: root.act("feed") },
        PlasmaCore.Action { text: "Give Candy"; icon.name: "face-smile-big"; onTriggered: root.act("candy") },
        PlasmaCore.Action { text: "Give " + root.dragonName + " Candy"; icon.name: "games-config-theme"; visible: root.config.dragon; onTriggered: root.act("fire") },
        PlasmaCore.Action { text: "Leave a Cookie Out Tonight"; icon.name: "food"; visible: !root.strayLives && !root.config.cookieOut; onTriggered: root.config.cookieOut = true },
        PlasmaCore.Action { text: "Throw Ball"; icon.name: "media-playback-start"; onTriggered: root.act("ball") },
        PlasmaCore.Action { text: "Do a Flip"; icon.name: "object-rotate-right"; onTriggered: root.act("flip") },
        PlasmaCore.Action { text: "Dance"; icon.name: "music-note-16th"; onTriggered: root.act("dance") },
        PlasmaCore.Action { text: "Go Fishing"; icon.name: "im-aim"; onTriggered: root.goFishing() },
        PlasmaCore.Action { text: "Change Costume"; icon.name: "preferences-desktop-theme"; onTriggered: root.dressUp() },
        PlasmaCore.Action { text: "Change Hat"; icon.name: "preferences-desktop-theme"; onTriggered: root.changeHat() },
        PlasmaCore.Action { text: "Plant a Seed (" + root.config.seeds + ")"; icon.name: "plant"; visible: root.config.seeds > 0 && root.garden.length < 3; onTriggered: root.plantSeed() },
        PlasmaCore.Action { text: "Hatch the Dragon Egg"; icon.name: "draw-circle"; visible: !!root.collection.egg && !root.config.eggAt && !root.config.dragon; onTriggered: root.startEgg() },
        PlasmaCore.Action { text: root.focusing ? "Stop Focusing (" + root.focusLeft + " min left)" : "Focus for 25 Minutes"; icon.name: "chronometer"; onTriggered: root.setFocus(!root.focusing) }
    ]
    function goFishing() {          // the pond is outside
        if (houseLoader.item) houseLoader.item.close()
        act("fish")
    }

    // --------------------------------------------------------------- house
    property bool indoors: false        // the house is open and Pip is in it
    property Item lane: null            // the panel's Pet
    Loader {
        id: houseLoader
        active: false
        source: "House.qml"
        onLoaded: { item.brain = root; item.start() }
    }
    function openHouse() {
        if (houseLoader.item) { houseLoader.item.raise(); houseLoader.item.requestActivate() }
        else houseLoader.active = true
    }
    function closeHouse(pet) {
        if (indoors && lane && pet) { indoors = false; lane.takeFrom(pet) }
        indoors = false
        Qt.callLater(() => houseLoader.active = false)
    }

    // ------------------------------------------------------------------ mood
    property real cpuSmooth: 0
    property real calmSeconds: 0
    property string mood: "chill"

    readonly property var moodLines: ({
        chill: "just vibing",
        busy: "working hard!",
        panic: "EVERYTHING IS ON FIRE",
        tired: "battery low… so sleepy",
        sleepy: "zzz…"
    })

    function updateMood() {
        cpuSmooth = cpuSmooth * 0.6 + vitals.cpu * 0.4
        if (cpuSmooth < 10 && !music && !partyNight) calmSeconds += 1; else calmSeconds = 0
        var m
        if (cpuSmooth >= 88 || temp >= 92) m = "panic"
        else if (cpuSmooth >= 50 || temp >= 80) m = "busy"
        else if (vitals.batteryLow) m = "tired"
        else if (calmSeconds >= (night ? 15 : 45) * (personality === "lazy" ? 0.5 : personality === "hyper" ? 3 : 1)) m = "sleepy"
        else m = "chill"
        mood = m
    }

    Timer { interval: 1000; running: true; repeat: true; onTriggered: root.updateMood() }

    toolTipMainText: petName
    toolTipSubText: (focusing ? "focusing, " + focusLeft + " min left" : music && mood === "chill" ? "jamming" : hungry && mood === "chill" ? "could eat…" : moodLines[mood])
                    + "\nLevel " + level + (personality ? "  ·  " + personality : "") + "  ·  tummy " + Math.round(fullness) + "%"
                    + (config.souvenirs > 0 ? "  ·  souvenirs: " + config.souvenirs : "")
                    + (treeUp && clock.getMonth() === 11 && daysToGo > 0 ? "\n" + daysToGo + (daysToGo === 1 ? " day" : " days") + " to Christmas" : "")
                    + (vitals.summary ? "\n" + vitals.summary : "")

    property string bubbleText: ""

    function say(text) {
        bubbleText = String(text).slice(0, 80)
        bubbleTimer.interval = Math.min(9000, 2500 + 70 * bubbleText.length)
        bubbleTimer.restart()
    }
    Timer { id: bubbleTimer; onTriggered: root.bubbleText = "" }

    preferredRepresentation: fullRepresentation
    Plasmoid.backgroundHints: PlasmaCore.Types.NoBackground

    // ----------------------------------------------------------------- stage
    fullRepresentation: Item {
        id: slot
        clip: true
        implicitWidth: root.vertical ? 48 : root.room
        implicitHeight: root.vertical ? root.room : 48

        // Rotate the whole lane, including its input coordinates, along a side panel.
        Pet {
            brain: root
            anchors.centerIn: parent
            width: root.vertical ? slot.height : slot.width
            height: root.vertical ? slot.width : slot.height
            rotation: !root.vertical ? 0 : Plasmoid.location === PlasmaCore.Types.RightEdge ? -90 : 90
        }
    }
}
