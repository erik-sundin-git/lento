# SPDX-License-Identifier: GPL-3.0-or-later
"""Count differing pixels between two PNGs (via ImageMagick raw RGBA). Usage: pixdiff.py A B"""
import subprocess, sys

def raw(p):
    size = subprocess.check_output(["magick", "identify", "-format", "%w %h", p]).split()
    data = subprocess.check_output(["magick", p, "-depth", "8", "rgba:-"])
    return tuple(map(int, size)), data

(sa, a), (sb, b) = raw(sys.argv[1]), raw(sys.argv[2])
if sa != sb:
    sys.exit(f"size differs: {sa} vs {sb}")
n = sa[0] * sa[1]
diff = sum(1 for i in range(0, len(a), 4) if a[i:i + 4] != b[i:i + 4])
maxd = max((abs(x - y) for x, y in zip(a, b)), default=0)
print(f"{diff} of {n} pixels differ ({100.0 * diff / n:.4f} %), max channel delta {maxd}")
