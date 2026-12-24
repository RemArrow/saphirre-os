#!/usr/bin/env python3
"""Draw the three desktop prints and Limine background. Only dependency is NumPy."""
import json
from math import ceil, cos, radians, sin
from pathlib import Path
from struct import pack
import zlib

import numpy as np

here = Path(__file__).resolve().parent
tokens = json.loads((here.parent / 'tokens.json').read_text())
colors = tokens['gem'] | {'accent': tokens['dark']['accent']}


def rgb(color):
    return np.array(list(bytes.fromhex(colors.get(color, color).strip('#'))), np.float32)


class Print:
    """Scan-convert polygons on a 1152 by 648 drawing grid at double resolution."""
    def __init__(self, top, bottom, width=3840):
        self.w, self.h = width * 2, width * 9 // 8
        self.scale = self.w / 1152
        self.data = np.empty((self.h, self.w, 3), np.uint8)
        self.data[:] = np.linspace(rgb(top), rgb(bottom), self.h)[:, None]

    def face(self, points, start, end=None, axis=None):
        # Interpolate along a chosen crystal edge, clipping at either end.
        xy = np.array(points) * self.scale
        lo, hi = max(0, ceil(min(xy[:, 1]))), min(self.h, ceil(max(xy[:, 1])))
        if lo >= hi:
            return
        spans = [[] for _ in range(hi - lo)]
        for (x, y), (u, v) in zip(xy, np.roll(xy, 1, axis=0)):
            if y == v:
                continue
            slope = (u - x) / (v - y)
            for row in range(max(lo, ceil(min(v, y))), min(hi, ceil(max(v, y)))):
                spans[row-lo].append(max(0, min(self.w, ceil(x + (row-y)*slope))))
        a = rgb(start)
        if end:
            delta = rgb(end) - a
            origin, dest = np.array(axis or (points[0], points[1])) * self.scale
            d = dest - origin
            dx, dy = d / np.dot(d, d)
            ramp = (np.arange(self.w, dtype=np.float32) - origin[0]) * dx
        for row, edges in enumerate(spans, lo):
            edges.sort()
            for left, right in zip(edges[::2], edges[1::2]):
                if right <= left:
                    continue
                value = a
                if end:
                    t = np.clip(ramp[left:right] + (row - origin[1]) * dy, 0, 1)
                    value = a + t[:, None] * delta
                self.data[row, left:right] = value

    def save(self, path):
        def chunk(tag, data):
            return pack('>I', len(data)) + tag + data + pack('>I', zlib.crc32(tag + data))
        stream = zlib.compressobj(7)
        pixels = bytearray()
        previous = np.zeros((self.w // 2, 3), np.uint8)
        for band in self.data.reshape(-1, 2, self.w//2, 2, 3):
            row = ((band.sum(axis=(0, 2), dtype=np.uint16) + 2) // 4).astype(np.uint8)
            pixels.extend(stream.compress(b'\x02' + (row - previous).tobytes()))
            previous = row
        pixels.extend(stream.flush())
        header = pack('>IIBBBBB', self.w//2, self.h//2, 8, 2, 0, 0, 0)
        png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', header) + chunk(b'IDAT', pixels) + chunk(b'IEND', b'')
        assert len(png) < 6_000_000
        path.write_bytes(png)
        print(path.name, len(png), flush=True)


def crystal(sheet, x, y, scale, angle):
    c, s = cos(radians(angle))*scale, sin(radians(angle))*scale

    def world(p):
        u, v = p
        return (x + u*c - v*s, y + u*s + v*c)

    def cut(points, a, b=None):
        sheet.face(list(map(world, points)), a, b)

    outer = [(-90,-255), (68,-255), (176,-154), (176,128),
             (57,255), (-88,255), (-176,159), (-176,-151)]
    crown = [(-71,-218), (61,-219), (141,-118), (146,111),
             (42,226), (-56,219), (-148,115), (-143,-135)]
    table = [(-47,-163), (33,-157), (101,-92), (88,84),
             (18,162), (-40,170), (-98,88), (-97,-75)]
    rim = [
        ('ice','sky','blue'), ('sky','accent','ink'), ('103eed','061564','blue'),
        ('092065','blue','sky'), ('0643dd','0e228c','blue'), ('sky','accent','deep'),
        ('123dbe','081650','accent'), ('ice','blue','1642ca')]
    bevel = [
        ('blue','deep','081443'), ('081759','accent','sky'), ('175dff','081776','0a3196'),
        ('sky','105bfc','081857'), ('ice','blue','0f4aed'), ('0a27a1','1a62ff','ice'),
        ('0642e8','sky','1023ad'), ('124eff','ice','blue')]
    cut(outer, 'deep')
    for outside, inside, shades in [(outer,crown,rim), (crown,table,bevel)]:
        for i, (a,b,d) in enumerate(shades):
            j = (i+1) % 8
            cut([outside[i], inside[i], outside[j]], a, b)
            cut([inside[j], outside[j], inside[i]], d, b)
    # A dark central window with reflected cuts spanning multiple facets.
    a,b,d,e,f,g,h,i = table
    cut(table, '051146', '0c4aff')
    cut([a,h,i], '0731b8', '0b54f8')
    cut([a,b,h], '040f49', '0928a6')
    cut([b,d,h], '0d38bf', '061563')
    cut([h,d,g], '1028a9', '051240')
    cut([g,d,e], '0b3bf2', '041248')
    cut([g,e,f], '237bff', '0a3ec7')
    cut([h,(-54,-20),d], '104aff', '081b71')
    cut([d,(-54,-20),(66,-46)], '051556', '0a2082')
    for p,q,r,col in [(outer[7],outer[0],(-87,-255),'efffff'),
                      (outer[0],outer[1],(67,-254),'ice'),
                      (crown[6],crown[7],(-142,-133),'ice'),
                      (crown[3],crown[4],(43,223),'sky'),
                      (table[0],table[7],(-97,-72),'sky'),
                      (outer[3],outer[4],(57,253),'ice')]:
        cut([p,q,r], col)


def solitaire(light):
    t = tokens['light' if light else 'dark']
    p = Print(t['base'], 'c6dcfa' if light else '030814')
    def layer(points, dark, pale):
        p.face(points, *(pale if light else dark))
    layer([(308,648),(836,0),(1152,0),(1152,648)],
          ('0a1429','162e56'), ('f8fbff','d2e3fc'))
    layer([(0,648),(676,303),(308,648)],
          ('080e1d','101f3d'), ('dfeaf9','f6fcff'))
    layer([(196,648),(1152,66),(1152,648)],
          ('13284d','030a1c'), ('a7c4ef','faffff'))
    layer([(468,648),(1038,0),(1152,0),(1152,648)],
          ('020619','0e245d'), ('678bcc','dbeaff'))
    layer([(687,648),(1152,120),(1152,648)],
          ('0d276a','1b4ab4'), ('afcffc','7099df'))
    layer([(687,648),(1152,226),(1152,648)],
          ('071332','0a1940'), ('e2edff','c4dbfb'))
    layer([(558,648),(787,422),(700,648)],
          ('143a9a','030719'), ('a3c4ff','315aa8'))
    crystal(p, 780, 320, 1, 36)
    p.save(here / ('light.png' if light else 'dark.png'))


def strata(boot=False):
    p = Print(tokens['dark']['base'], '040916', 1920 if boot else 3840)
    for points, a,b in [
        ([(0,0),(742,0),(0,466)],'030815','132b4e'),
        ([(0,0),(510,0),(0,432)],'0c1b37','040918'),
        ([(0,648),(706,183),(344,648)],'0f2041','1f4291'),
        ([(0,648),(706,183),(142,648)],'070e1c','0e2464'),
        ([(142,648),(706,183),(829,0),(877,0),(448,648)],'06226c','sky'),
        ([(248,648),(877,0),(1152,0),(1152,648)],'0c1e57','061233'),
        ([(301,648),(877,0),(640,382)],'accent','091851'),
        ([(301,648),(640,382),(540,648)],'sky','104de5'),
        ([(347,648),(1152,0),(1152,648)],'051856','accent'),
        ([(347,648),(1152,0),(979,267)],'0d3fd6','sky'),
        ([(347,648),(979,267),(678,648)],'081863','blue'),
        ([(605,648),(1152,160),(1152,648)],'020716','183d83'),
        ([(740,648),(1152,384),(1152,648)],'102957','070c1a')]:
        p.face(points, a,b)
    if boot:
        p.data //= 4
        p.data += rgb(tokens['dark']['base']).astype(np.uint8)
    p.save(here.parent / 'limine/background.png' if boot else here / 'strata.png')


if __name__ == '__main__':
    solitaire(False)
    solitaire(True)
    strata()
    strata(True)
