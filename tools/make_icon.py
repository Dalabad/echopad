#!/usr/bin/env python3
"""Generate assets/icon.ico (violet rounded square with white sound bars). Stdlib only."""
import struct, zlib, sys

SIZES = [16, 32, 48, 256]
BG = (124, 92, 255)      # accent violet
BARS = [0.30, 0.55, 0.82, 0.50, 0.34]


def in_round_rect(x, y, x0, y0, x1, y1, r):
    if x < x0 or x > x1 or y < y0 or y > y1:
        return False
    cx = min(max(x, x0 + r), x1 - r)
    cy = min(max(y, y0 + r), y1 - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r


def render(size):
    ss = 4 if size <= 48 else 2
    n = size * ss
    s = float(n)
    bar_w, gap = 0.09 * s, 0.045 * s
    total = len(BARS) * bar_w + (len(BARS) - 1) * gap
    start = (s - total) / 2
    px = []
    for j in range(size):
        row = []
        for i in range(size):
            r = g = b = a = 0
            for dj in range(ss):
                for di in range(ss):
                    x, y = i * ss + di + 0.5, j * ss + dj + 0.5
                    if not in_round_rect(x, y, 0, 0, s, s, 0.22 * s):
                        continue
                    col = BG
                    for k, h in enumerate(BARS):
                        bx = start + k * (bar_w + gap)
                        bh = h * s
                        if in_round_rect(x, y, bx, (s - bh) / 2, bx + bar_w, (s + bh) / 2, bar_w / 2):
                            col = (255, 255, 255)
                            break
                    r += col[0]; g += col[1]; b += col[2]; a += 255
            cnt = ss * ss
            if a == 0:
                row.append((0, 0, 0, 0))
            else:
                covered = a // 255
                row.append((r // covered, g // covered, b // covered, a // cnt))
        px.append(row)
    return px


def png(px, size):
    raw = b"".join(b"\x00" + b"".join(bytes(p) for p in row) for row in px)
    def chunk(t, d):
        c = struct.pack(">I", len(d)) + t + d
        return c + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return (b"\x89PNG\r\n\x1a\n"
            + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9))
            + chunk(b"IEND", b""))


def main(out):
    images = [(s, png(render(s), s)) for s in SIZES]
    header = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    entries, blobs = b"", b""
    for s, data in images:
        entries += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(data), offset)
        blobs += data
        offset += len(data)
    with open(out, "wb") as f:
        f.write(header + entries + blobs)


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "assets/icon.ico")
