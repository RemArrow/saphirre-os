#!/usr/bin/env python3
"""Rebuild Ruby, Emerald and Onyx with NumPy and the branding polygon renderer."""
from math import cos, pi, sin
from pathlib import Path
import runpy

import numpy as np

here = Path(__file__).resolve().parent
branding = here.parent / "design/wallpapers"
renderer = runpy.run_path(str(branding / "generate.py"))
Print, rgb = renderer["Print"], renderer["rgb"]


def glow(p, center, radius, color):
    """Add a soft pool of light on the 1152 x 648 design grid."""
    x, y = center
    rx, ry = radius
    falloff = np.exp(-((np.arange(p.w) / p.scale - x) / rx)**2)
    ramp = falloff[:, None].astype(np.float32) * rgb(color)
    for i, row in enumerate(p.data):
        row[:] = np.minimum(255, row + ramp * np.exp(-((i / p.scale - y) / ry)**2))


def ruby():
    p = Print("10060e", "210913")
    glow(p, (790, 278), (314, 230), "640e11")
    p.face([(0, 530), (1152, 400), (1152, 648), (0, 648)], "100811", "470e1a")
    glow(p, (732, 523), (220, 20), "b91604")
    glow(p, (732, 514), (320, 74), "460700")

    # A brilliant seen from the side. The shallow crown and pavilion
    # share a thin polished girdle, tipped towards the light.
    def project(u, v):
        return (698 + u * 0.97 + v * 0.24, 285 - u * 0.24 + v * 0.97)

    table = [(-152,-128), (-91,-144), (64,-144), (156,-128), (77,-100), (-74,-100)]
    rim = [(-264,0), (-202,21), (-93,38), (48,40), (185,24), (264,0)]
    inner = [(-126,96), (-50,76), (21,129), (99,83)]
    tip = (0,244)

    def cut(points, a, b):
        p.face([project(*q) for q in points], a, b)

    cut(table, "ffba8a", "bf0734")
    for i, (a, b) in enumerate([("ffdfab","ff4324"), ("ff693b","870320"),
                                ("760424","ff4536"), ("ffba72","fa0c24")]):
        cut([table[i], table[i+1], (15,-116)], a, b)
    crown = [table[0], (-139,-56), table[5], (0,-32), table[4], table[3]]
    cut([table[0], table[5], crown[1]], "ff492d", "7a0316")
    cut([table[5], table[4], crown[3]], "f80628", "58001b")
    for i, (a, b, c) in enumerate([
        ("ffce98","d10b18","ff5635"), ("83112b","ff4b22","ff9983"),
        ("e90b27","50001b","ff482e"), ("ff1632","7c001e","ff9565"),
        ("950018","400319","f90722")]):
        cut([crown[i], rim[i], crown[i+1]], a, b)
        cut([rim[i+1], crown[i+1], rim[i]], c, b)

    for i, (a, b) in enumerate([("650217","fb0d19"), ("ff4132","6b0015"),
                                ("ff0d28","350218"), ("610119","e10628"),
                                ("d90922","360016")]):
        cut([rim[i], tip, rim[i+1]], a, b)
    for i, (a, b, c) in enumerate([("ffb377","a2011c","fd2518"),
                                   ("cc001a","ff583c","9a001b"),
                                   ("fe3827","490015","d20627"),
                                   ("710014","ff1724","41061a")]):
        cut([inner[i], rim[i], rim[i+1]], a, b)
        cut([inner[i], tip, rim[i+1]], c, a)
    for i, (a, b) in enumerate([("ff1f23","88011c"), ("8b0017","ff7342"),
                                ("ed0126","480217")]):
        cut([inner[i], inner[i+1], rim[i+1]], a, b)
        cut([inner[i+1], tip, inner[i]], b, a)
    for a, b in zip(rim, rim[1:]):
        cut([a, b, (a[0], a[1]+3)], "fff1af", "ff3923")
    cut([table[0], rim[0], (-147,-126)], "fff8cc", "ff6743")
    cut([tip, inner[2], (4,230)], "ffc265", "ff1333")
    return p


def emerald():
    p = Print("031d24", "128061")
    glow(p, (754, 340), (338, 240), "4f9c56")
    # The sun disappears behind successive folded contours.
    disk = [(754 + 80*cos(i*pi/180), 323 + 80*sin(i*pi/180)) for i in range(360)]
    p.face(disk, "fffcd7", "5feabb", [(754,243), (754,403)])
    for n, (top, bottom) in enumerate([
        ("61e5aa","0d7367"), ("39c895","094d49"), ("1ca587","083537"),
        ("098775","062a30"), ("086157","021c23"), ("03493e","031920"),
        ("023531","01171c"), ("052923","03151c")]):
        def height(x):
            return (262 + n*48 + 88*sin(x/186 - 2.1 + n*0.39)
                    + 39*cos(x/117 + 0.42*n) - 0.00034*(x-560)**2)
        points = [(x, height(x)) for x in range(1153)]
        axis = [(754, height(754)-36), (740, height(754)+103)]
        p.face(points + [(1152,648), (0,648)], top, bottom, axis)
        edge = [(x,y+1.5) for x,y in reversed(points)]
        p.face(points + edge, bottom, "85ffca" if n < 4 else top, [(223,0),(762,0)])
    return p


def onyx():
    p = Print("030303", "111111")
    # Offset, bevelled sheets of volcanic glass.
    for i in reversed(range(9)):
        x = 736 + 62*sin(i*0.68)
        y = 160 + i*58
        left, front, right = (x-472,y-220), (x,y), (x+472,y-220)
        lower = (x,y+63)
        p.face([left,front,lower,(x-472,y-157)], "050505","252525")
        p.face([front,right,(x+472,y-157),lower], "080808","010101")
        p.face([front,left,(x,y-440),right], "343434","050505", [(x+60,y+50),(x-92,y-120)])
        p.face([front,left,(x,y-440)], "191919","080808")
        p.face([front,left,(x,y+2)], "afafaf","0e0e0e")
        p.face([front,right,(x,y+2)], "f4f4f4","252525")
        p.face([front,lower,(x+1.5,y)], "888888","080808")
    return p


if __name__ == "__main__":
    for draw in (ruby, emerald, onyx):
        draw().save(here / draw.__name__ / "wallpaper.png")
