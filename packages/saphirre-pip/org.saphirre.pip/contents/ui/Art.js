.pragma library

var catRows = [
    "..o..........o..",
    ".obo........obo.",
    ".obpo......opbo.",
    ".obbboooooobbbo.",
    "obbbbddbbddbbbbo",
    "obbbbbbddbbbbbbo",
    "obbbbbbbbbbbbbbo",
    "obbbbbbbbbbbbbbo",
    "oddbbbbbbbbbbddo",
    "obbbbllllllbbbbo",
    "oddbllllllllbddo",
    ".obbllllllllbbo.",
    "..oooooooooooo.."
]
function bodyFor(look) { return look === "cat" ? catRows : bodyRows }
var bodyRows = [
    "..oo........oo..",
    ".okko......obbo.",
    ".okkko....obbbo.",
    ".okkkboooobbbbo.",
    "obkkbbbbbbbbkkbo",
    "obbbbbbbbbbbkkko",
    "obbbbbbbbbbbbbbo",
    "obbbbbbbbbbbbbbo",
    "obbbbbbbbbbbbbbo",
    "obbbbbbbbbbbbbbo",
    "obbbllllllllbbbo",
    ".obbllllllllbbo.",
    "..oooooooooooo.."
]
var feet = ({
    stand: "...oo......oo...",
    a:     "..oo........oo..",
    b:     "....oo....oo...."
})
var shapes = ({
    z:     ["ooo", ".o.", "ooo"],
    heart: [".o.o.", "ooooo", ".ooo.", "..o.."],
    bang:  ["o", "o", "o", ".", "o"],
    sweat: ["o", "o"],
    steam: ["oo", "oo"],
    wind:  ["oooo"],
    note:  ["..oo", "..o.", "..o.", "ooo.", "oo.."],
    crumb: ["o"],
    drop:  ["o", "o"],
    snow:  ["o"],
    flame: ["o"], c1: ["o"], c2: ["o"], c3: ["o"]
})

// 8 px wide, sitting between the ears with the bottom row at body row 3
var hats = ({
    santa:    ["......ww", "...rrrww", "..rrrr..", ".rrrrrr.", "wwwwwwww", "wwwwwwww"],
    party:    ["...yy...", "...pp...", "...cc...", "..pppp..", "..cccc..", ".pppppp."],
    crown:    ["y..yy..y", "yy.yy.yy", "yyyyyyyy", "yyryycyy"],
    tophat:   [".vvvvvv.", ".vvvvvv.", ".vvvvvv.", ".rrrrrr.", "vvvvvvvv"],
    witch:    ["....uu..", "...uuu..", "..uuuu..", "..gggg..", "uuuuuuuu"],
    pirate:    ["..nnnn..", ".nnwwnn.", "nnnwwnnn", "nnnnnnnn"],
    wizard:    ["....b...", "...bb...", "...yb...", "..bbbb..", ".bbbyb..", "bbbbbbbb"],
    astronaut: ["...r....", "...w....", "..wwww.."],
    dino:      ["...d....", "..dd..d.", ".dddddd.", "dddddddd"],
    nightcap: ["......ww", "..bbbbww", ".bbbbbb.", "bbbbbbbb", "wwwwwwww"]
})
var things = ({
    ball:   [".rr.", "rrwr", "rrrr", ".rr."],
    cookie: [".dd.", "dkdd", "dddk", ".dd."],
    bed:      ["b.................", "bb................", "bb................", "bb................", "bbwwwwppppppppppp.", "bbwwwwpppppppppppb", "bbbbbbbbbbbbbbbbbb", "bb..............bb"],
    bedFront: ["bbpppppppppppppppb", "bbbbbbbbbbbbbbbbbb"],
    plant:    ["..g..", "g.g.g", "ggggg", ".ggg.", "..g..", ".rrr.", ".rrr."],
    bowl:     ["cccccc", ".cccc."],
    bowlFull: [".dkdd.", "cccccc", ".cccc."],
    lamp:     [".yyy.", "yyyyy", "yyyyy", "..b..", "..b..", "..b..", "..b..", "..b..", "..b..", ".bbb."],
    saucer:   ["....ccc....", "...ccwcc...", ".sssssssss.", "sysssyssysy", "..sssssss.."],
    specter:    ["...wwww...", "..wwwwww..", ".wwwwwwww.", ".wwkwwkww.", ".wwkwwkww.", ".wwwwwwww.", ".wwwkkwww.", ".wwwwwwww.", ".wwwwwwww.", ".ww.ww.ww."],
    duck:     [".yyy..", ".ykyuu", "yyyy..", "yyyyy.", ".yyy..", "..u..."],
    duckling: [".yy.", "ykuu", "yyy.", ".u.."],
    box:      ["bddddddddddddddddb", "bddddddddddddddddb", "bdddddddbbdddddddb", "bddddddddddddddddb", "bbbbbbbbbbbbbbbbbb"],
    book:     ["cwwwwbwwwwc", "cwkkwbwkkwc", "ccccccccccc"],
    pile:     ["rrrrrrw.", ".ggggggw", "ccccccw."],
    stray:    [".oo....oo.", ".oso..oso.", "osssoossso", "oskkkkkkso", "oskwkkwkso", "osssppssso", ".osssssso.", "..oo..oo.."],
    curl:     [".oooooo...", "osssssso..", "osksskssoo", "osssssskso", ".ooooooooo"],
    candy:    ["p.rr.p", "pprwpp", "pprrpp", "p.rr.p"],
    dragonA:  ["u..u...g.g.", "uu.uu.ggggg", ".uuuu.gkgkg", "..uuugggggg", "g..gggyyyy.", "gg.gggyyyg.", ".ggggggggg.", "...gg..gg.."],
    dragonB:  [".......g.g.", "......ggggg", "......gkgkg", "..uuugggggg", "guuugggyyy.", "ggu.gggyyg.", ".ggggggggg.", "...gg..gg.."],
    cottage:  [".......rr.......", ".....rrrrrr.....", "...rrrrrrrrrr...", ".rrrrrrrrrrrrrr.", "rrrrrrrrrrrrrrrr", ".wwwwwwwwwwwwww.", ".wyywwwbbbwyyww.",
               ".wyywwwbbbwyyww.", ".wwwwwwbbbwwwww.", ".wwwwwwbybwwwww.", ".wwwwwwbbbwwwww.", ".wwwwwwbbbwwwww.", ".gggwwwbbbwwggg.", "gggggwwbbbwggggg"],
    pot:      [".rrr.", ".rrr."],
    dirt:     [".kkk."],
    sprout1:  ["..g..", "..g.."],
    sprout2:  [".g.g.", "..g..", "..g.."],
    sprout3:  ["..p..", ".gpg.", "g.g.g", "..g.."],
    tree:     [".....y.....", "....yyy....", ".....g.....", "....ggg....", "...ggggg...", "....ggg....", "...ggggg...",
               "..ggggggg..", "...ggggg...", "..ggggggg..", ".ggggggggg.", "ggggggggggg", ".....b.....", ".....b....."],
    bugA:   ["uu.uu", "uuwuu", ".uwu.", "uu.uu"],
    bugB:   [".u.u.", ".uwu.", "..w..", ".u.u."]
})
