#!/usr/bin/env python3
"""Generate Aayush TV icons from source (no binary assets in git).

Draws the same mark as the site favicon: a dark rounded square with an
orange-red play triangle. Pure standard library, so it runs identically
on the Windows and Ubuntu GitHub runners.

Usage:
  make_icons.py desktop   -> desktop/icon.png (512) + desktop/build/icon.ico
  make_icons.py android   -> launcher + splash PNGs inside mobile/android/...
"""
import os
import struct
import sys
import zlib

BG = (8, 12, 19, 255)        # #080c13, site favicon background
FG = (255, 94, 74, 255)      # #ff5e4a, site favicon play triangle
TRANSPARENT = (0, 0, 0, 0)
SPLASH_BG = (5, 5, 8, 255)   # #050508, site background


def _inside_rounded(x, y, size, radius):
    """x, y in [0, size). True if inside the rounded-square icon body."""
    cx = min(max(x, radius), size - radius)
    cy = min(max(y, radius), size - radius)
    return (x - cx) ** 2 + (y - cy) ** 2 <= radius ** 2


def _inside_triangle(x, y, size):
    """Play triangle matching favicon.svg (27,20)-(49,32)-(27,44) in a 64 box."""
    s = size / 64.0
    x0, y0, x1, y1, x2, y2 = 27 * s, 20 * s, 49 * s, 32 * s, 27 * s, 44 * s
    if x < x0 or x > x1:
        return False
    t = (x - x0) / (x1 - x0)
    top = y0 + (y1 - y0) * t
    bottom = y2 + (y1 - y2) * t
    return top <= y <= bottom


def render(size, rounded=True, background=BG, triangle_scale=1.0):
    """Return rows of RGBA pixels with 4x4 supersampling for smooth edges."""
    ss = 4 if size <= 256 else 2
    radius = size * 14 / 64.0
    rows = []
    for py in range(size):
        row = bytearray()
        for px in range(size):
            r = g = b = a = 0
            for sy in range(ss):
                for sx in range(ss):
                    x = px + (sx + 0.5) / ss
                    y = py + (sy + 0.5) / ss
                    if rounded and not _inside_rounded(x, y, size, radius):
                        color = TRANSPARENT
                    elif _inside_triangle(
                        size / 2 + (x - size / 2) / triangle_scale,
                        size / 2 + (y - size / 2) / triangle_scale,
                        size,
                    ):
                        color = FG
                    else:
                        color = background
                    r += color[0] * color[3]
                    g += color[1] * color[3]
                    b += color[2] * color[3]
                    a += color[3]
            n = ss * ss
            if a == 0:
                row += bytes(TRANSPARENT)
            else:
                row += bytes((r // a, g // a, b // a, a // n))
        rows.append(bytes(row))
    return rows


def write_png(path, size, rows):
    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    raw = b"".join(b"\x00" + row for row in rows)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(png)
    return png


def write_ico(path, sizes=(16, 24, 32, 48, 64, 128, 256)):
    images = []
    for size in sizes:
        tmp = path + f".{size}.png"
        images.append((size, write_png(tmp, size, render(size))))
        os.remove(tmp)
    header = struct.pack("<HHH", 0, 1, len(images))
    offset = len(header) + 16 * len(images)
    entries = b""
    blobs = b""
    for size, png in images:
        entries += struct.pack(
            "<BBBBHHII",
            0 if size >= 256 else size,
            0 if size >= 256 else size,
            0, 0, 1, 32, len(png), offset,
        )
        blobs += png
        offset += len(png)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(header + entries + blobs)


def desktop(root):
    write_png(os.path.join(root, "desktop", "icon.png"), 512, render(512))
    write_ico(os.path.join(root, "desktop", "build", "icon.ico"))
    print("desktop icons written")


def android(root):
    res = os.path.join(root, "mobile", "android", "app", "src", "main", "res")
    if not os.path.isdir(res):
        sys.exit(f"Android project not found at {res} (run cap add android first)")
    # Legacy launcher icons (pre-adaptive) + round variant: full rounded mark.
    # Adaptive foreground: triangle only, scaled into the safe zone, on the
    # background colour set by prepare_android.py.
    densities = {"mdpi": 48, "hdpi": 72, "xhdpi": 96, "xxhdpi": 144, "xxxhdpi": 192}
    for density, size in densities.items():
        folder = os.path.join(res, f"mipmap-{density}")
        full = render(size)
        write_png(os.path.join(folder, "ic_launcher.png"), size, full)
        write_png(os.path.join(folder, "ic_launcher_round.png"), size, full)
        fg_size = size * 108 // 48  # adaptive foreground canvas is 108dp
        write_png(
            os.path.join(folder, "ic_launcher_foreground.png"),
            fg_size,
            render(fg_size, rounded=False, background=TRANSPARENT, triangle_scale=0.62),
        )
    # Splash screens: dark background with the mark centred. Capacitor's
    # template sizes are kept; each splash.png is regenerated square-ish
    # artwork is not possible (rectangular), so draw on the template canvas
    # by rendering the mark and padding rows/columns to the canvas size.
    splash_sizes = {
        "drawable": (480, 320),
        "drawable-land-mdpi": (320, 200),
        "drawable-land-hdpi": (480, 320),
        "drawable-land-xhdpi": (720, 480),
        "drawable-land-xxhdpi": (960, 720),
        "drawable-land-xxxhdpi": (1280, 960),
        "drawable-port-mdpi": (200, 320),
        "drawable-port-hdpi": (320, 480),
        "drawable-port-xhdpi": (480, 720),
        "drawable-port-xxhdpi": (720, 960),
        "drawable-port-xxxhdpi": (960, 1280),
    }
    for folder, (w, h) in splash_sizes.items():
        mark = min(w, h) // 2
        mark_rows = render(mark)
        pad_x = (w - mark) // 2
        pad_y = (h - mark) // 2
        bg_row = bytes(SPLASH_BG) * w
        rows = []
        for y in range(h):
            if pad_y <= y < pad_y + mark:
                rows.append(
                    bytes(SPLASH_BG) * pad_x
                    + mark_rows[y - pad_y]
                    + bytes(SPLASH_BG) * (w - pad_x - mark)
                )
            else:
                rows.append(bg_row)
        path = os.path.join(res, folder, "splash.png")
        # write_png assumes square; write rectangular PNG inline instead.
        _write_png_rect(path, w, h, rows)
    print("android icons + splash written")


def _write_png_rect(path, width, height, rows):
    def chunk(tag, data):
        c = struct.pack(">I", len(data)) + tag + data
        return c + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    raw = b"".join(b"\x00" + row for row in rows)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(png)


if __name__ == "__main__":
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    if len(sys.argv) != 2 or sys.argv[1] not in ("desktop", "android"):
        sys.exit(__doc__)
    {"desktop": desktop, "android": android}[sys.argv[1]](root)
