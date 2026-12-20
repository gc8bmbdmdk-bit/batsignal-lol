"""Génère les icônes PNG de l'app (sans dépendance : PNG écrit à la main).

Usage : python3 tools/make_icons.py
Produit src-tauri/icons/app-1024.png (source pour `npx tauri icon`)
et les icônes de la barre des menus / zone de notification.
"""
import math, os, struct, zlib

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "src-tauri", "icons")


def write_png(path, w, h, px):
    raw = b"".join(b"\x00" + bytes(px[y * w * 4:(y + 1) * w * 4]) for y in range(h))
    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n")
        f.write(chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)))
        f.write(chunk(b"IDAT", zlib.compress(raw, 9)))
        f.write(chunk(b"IEND", b""))


def clamp(v):
    return max(0.0, min(1.0, v))


def blend(dst, src, a):
    return [dst[i] * (1 - a) + src[i] * a for i in range(3)]


def render(size, fn):
    px = bytearray(size * size * 4)
    for y in range(size):
        for x in range(size):
            # coordonnées normalisées -1..1
            u = (x + 0.5) / size * 2 - 1
            v = (y + 0.5) / size * 2 - 1
            r, g, b, a = fn(u, v, 2.0 / size)
            i = (y * size + x) * 4
            px[i:i + 4] = bytes([int(clamp(r) * 255), int(clamp(g) * 255), int(clamp(b) * 255), int(clamp(a) * 255)])
    return px


def ring_dist(u, v, rx, ry):
    # distance approximative à une ellipse
    d = math.hypot(u / rx, v / ry)
    return (d - 1) * min(rx, ry)


GOLD = (0.86, 0.69, 0.36)
GOLD_LIGHT = (1.0, 0.88, 0.55)
BLUE = (0.35, 0.85, 1.0)
NAVY = (0.02, 0.06, 0.12)


def app_icon(u, v, px):
    # carré arrondi
    q = max(abs(u), abs(v))
    rr = 0.22
    dx, dy = max(abs(u) - (0.86 - rr), 0), max(abs(v) - (0.86 - rr), 0)
    box = math.hypot(dx, dy) - rr
    a = clamp(0.5 - box / px)
    col = list(NAVY)
    # halo bleu au centre
    glow = math.exp(-(u * u + v * v * 0.7) * 5)
    col = blend(col, BLUE, glow * 0.55)
    # anneau doré (ovale)
    d = abs(ring_dist(u, v, 0.48, 0.62)) - 0.06
    ring = clamp(0.5 - d / px)
    shade = 0.5 + 0.5 * (-v)
    ringcol = [GOLD[i] * (1 - shade) + GOLD_LIGHT[i] * shade for i in range(3)]
    col = blend(col, ringcol, ring)
    # traits art déco (4 rayons)
    for ang in (0, math.pi / 2, math.pi, 3 * math.pi / 2):
        cx, cy = math.cos(ang), math.sin(ang)
        t = u * cx + v * cy
        n = abs(-u * cy + v * cx)
        if 0.62 < t < 0.8:
            col = blend(col, GOLD, clamp(0.5 - (n - 0.025) / px))
    # cœur lumineux
    core = clamp(0.5 - (math.hypot(u, v * 0.8) - 0.14) / px)
    col = blend(col, (0.85, 0.97, 1.0), core)
    return (*col, a)


def tray(filled, color):
    def fn(u, v, px):
        d = abs(ring_dist(u, v, 0.55, 0.78)) - (0.13 if filled else 0.09)
        a = clamp(0.5 - d / px)
        if filled:
            a = max(a, clamp(0.5 - (math.hypot(u, v) - 0.22) / px))
        return (*color, a)
    return fn


def main():
    os.makedirs(OUT, exist_ok=True)
    write_png(os.path.join(OUT, "app-1024.png"), 1024, 1024, render(1024, app_icon))
    for name, filled, color in (
        ("tray-ready-template.png", True, (0, 0, 0)),
        ("tray-wait-template.png", False, (0, 0, 0)),
        ("tray-ready.png", True, GOLD),
        ("tray-wait.png", False, (0.55, 0.55, 0.55)),
    ):
        write_png(os.path.join(OUT, name), 44, 44, render(44, tray(filled, color)))
    print("icônes générées dans", os.path.normpath(OUT))


if __name__ == "__main__":
    main()
