.pragma library

var colors = {
    r: "#e0483e", w: "#ffffff", k: "#2a2438", p: "#ff9ec4", y: "#ffcf3f", g: "#5fbf6a",
    c: "#5cc8ff", s: "#c9ccd6", u: "#ffb347"
}
var common = ["shell", "flower", "star", "gem", "mushroom"]
var rare = ["moon", "clover", "robot"]
// secret ones only turn up in special ways
var list = {
    shell:    { name: "Seashell",         rows: [".pwp.", "pwpwp", "pwpwp", ".ppp."] },
    flower:   { name: "Flower",           rows: [".p.p.", "ppypp", ".p.p.", "..g..", "..g.."] },
    star:     { name: "Star",             rows: ["..y..", "yyyyy", ".yyy.", ".y.y."] },
    gem:      { name: "Gem",              rows: [".ccc.", "cwccc", ".ccc.", "..c.."] },
    mushroom: { name: "Mushroom",         rows: [".rrr.", "rwrwr", "rrrrr", "..w..", "..w.."] },
    moon:     { name: "Piece of moon",    rare: true, rows: ["..ss.", ".ss..", ".ss..", ".sss.", "..sss"] },
    clover:   { name: "Four-leaf clover", rare: true, rows: ["gg.gg", "gg.gg", "..g..", "gg.gg", "gg.gg"] },
    robot:    { name: "Tiny robot",       rare: true, rows: ["..r..", "sssss", "scscs", "sssss", "s.s.s"] },
    goldbug:  { name: "Golden butterfly", secret: true, rows: ["yy.yy", "yywyy", ".ywy.", "yy.yy"] },
    ufo:      { name: "Tiny UFO",         secret: true, rows: [".ccc.", "sssss", "yskys"] },
    coin:     { name: "Old coin",         hint: "fishing", rows: [".yyy.", "yyuyy", "yuuyy", "yyuyy", ".yyy."] },
    key:      { name: "Mystery key",      hint: "fishing", rows: [".yy..", "y..y.", ".yy..", ".y...", ".yy.."] },
    potion:   { name: "Fizzy potion",     hint: "fishing", rows: ["..w..", "..w..", ".ppp.", "pwppp", ".ppp."] },
    egg:      { name: "Dragon egg",       hint: "garden or fishing", rows: [".gg..", "gygg.", "gggy.", "gygg.", ".gg.."] },
    cane:     { name: "Candy cane",       hint: "holiday", rows: [".wr..", "r..w.", "...r.", "...w.", "...r."] },
    bell:     { name: "Jingle bell",      hint: "holiday", rows: ["..r..", ".yyy.", ".yyy.", "yyyyy", "..u.."] },
    globe:    { name: "Snow globe",       hint: "holiday", rows: [".ccc.", "cwgwc", "cgggc", "wwwww", "rrrrr"] },
    tulip:     { name: "Tulip",      hint: "garden", rows: ["r.r.r", "rrrrr", ".rrr.", "..g..", ".gg.."] },
    sunflower: { name: "Sunflower",  hint: "garden", rows: [".yyy.", "yukuy", "yuuuy", ".yyy.", "..g.."] },
    bluebell:  { name: "Bluebell",   hint: "garden", rows: ["..g..", ".ccc.", ".ccc.", "ccccc", "c.c.c"] },
    moonbloom: { name: "Moonflower", hint: "rare garden", rows: ["w.s.w", ".sws.", "swyws", ".sws.", "w.s.w"] },
    minnow:   { name: "Minnow",        hint: "fishing", rows: [".....", "s.ss.", "ssskc", "s.ss."] },
    trout:    { name: "Trout",         hint: "fishing", rows: ["g..gg", "gggkg", "ggppp", "g..gg"] },
    boot:     { name: "Soggy boot",    hint: "fishing", rows: [".uu..", ".uu..", ".uu..", ".uuuu", ".kkkk"] },
    puffer:   { name: "Pufferfish",    hint: "fishing", rows: ["y.y.y", ".yyy.", "yykyy", ".www.", "y.y.y"] },
    koi:      { name: "Legendary koi", hint: "legendary fish", rows: ["y..yy", "yyyky", "ywywy", "y..yy"] },
    sparkler: { name: "Sparkler",      hint: "new year", rows: ["y.r.y", ".yyy.", "r.y.r", "..s..", "..s.."] }
}
function fish() {
    var r = Math.random()
    return r < 0.4 ? "minnow" : r < 0.65 ? "trout" : r < 0.83 ? "boot" : r < 0.97 ? "puffer" : "koi"
}
var garden = ["tulip", "sunflower", "bluebell"]
var holiday = ["cane", "bell", "globe"]
function any(a) { return a[Math.floor(Math.random() * a.length)] }
function pick() {
    var from = Math.random() < 0.15 ? rare : common
    return from[Math.floor(Math.random() * from.length)]
}
