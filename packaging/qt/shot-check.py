# SPDX-License-Identifier: GPL-3.0-or-later
"""The waveform is really drawn: each GPU shot differs from the software-scenegraph shot (which
draws no QSGGeometryNode) in at least MIN_PERCENT of its pixels. Standard library only (8-bit
RGB/RGBA PNG, as QImage::save writes). Usage: shot-check.py SOFTWARE.png GPU.png [GPU.png ...]"""
import struct
import sys
import zlib

MIN_PERCENT = 1.0


def pixels(path):
    data = open(path, "rb").read()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        sys.exit(f"{path}: not a PNG")
    pos, idat, w = 8, b"", 0
    while pos < len(data):
        n, kind = struct.unpack(">I4s", data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + n]
        if kind == b"IHDR":
            w, h, depth, colour, _, _, interlace = struct.unpack(">IIBBBBB", body)
            if depth != 8 or colour not in (2, 6) or interlace:
                sys.exit(f"{path}: unsupported PNG (depth {depth}, colour {colour})")
            bpp = 3 if colour == 2 else 4
        elif kind == b"IDAT":
            idat += body
        pos += 12 + n
    raw, stride, prev, rows = zlib.decompress(idat), w * bpp, bytearray(w * bpp), []
    for y in range(h):
        f, line = raw[y * (stride + 1)], bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for i in range(stride):
            a = line[i - bpp] if i >= bpp else 0
            b, c = prev[i], prev[i - bpp] if i >= bpp else 0
            if f == 1:
                line[i] = (line[i] + a) & 255
            elif f == 2:
                line[i] = (line[i] + b) & 255
            elif f == 3:
                line[i] = (line[i] + (a + b) // 2) & 255
            elif f == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                line[i] = (line[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append([tuple(line[x:x + 3]) for x in range(0, stride, bpp)])
        prev = line
    return w, h, rows


sw = pixels(sys.argv[1])
ok = True
for gpu_path in sys.argv[2:]:
    gpu = pixels(gpu_path)
    if gpu[:2] != sw[:2]:
        sys.exit(f"{gpu_path}: size {gpu[:2]} differs from {sw[:2]}")
    diff = sum(a != b for ra, rb in zip(sw[2], gpu[2]) for a, b in zip(ra, rb))
    pct = 100.0 * diff / (sw[0] * sw[1])
    good = pct >= MIN_PERCENT
    ok &= good
    print(f"{gpu_path}: {pct:.2f} % pixels differ from the software shot "
          f"({'waveform drawn' if good else 'NO WAVEFORM'}, need >= {MIN_PERCENT} %)")
sys.exit(0 if ok else 1)
