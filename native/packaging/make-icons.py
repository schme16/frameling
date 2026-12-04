#!/usr/bin/env python3
"""Makes the Windows icon (frameling.ico) and the Mac icon (frameling.icns) from the PNGs in native/packaging/icons, with nothing to install.
Both formats can hold PNG pictures as they are, so this only writes the wrappers.

    python3 native/packaging/make-icons.py <icons folder, e.g. native/packaging/icons> <out folder>
"""
import struct
import sys
from pathlib import Path

src, out = Path(sys.argv[1]), Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)


def png(size):
    return (src / f"{size}x{size}.png").read_bytes()


# .ico: a directory of PNG pictures. 256 is written as 0.
sizes = [16, 32, 48, 64, 128, 256]
head = struct.pack("<HHH", 0, 1, len(sizes))
entries, blobs, offset = b"", b"", 6 + 16 * len(sizes)
for s in sizes:
    data = png(s)
    entries += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(data), offset)
    blobs += data
    offset += len(data)
(out / "frameling.ico").write_bytes(head + entries + blobs)

# .icns: 'icns', the length, then a type and a length for each PNG. The 512 picture doubles as the 256 @2x one.
kinds = [(b"icp4", 16), (b"icp5", 32), (b"icp6", 64), (b"ic07", 128), (b"ic08", 256), (b"ic09", 512)]
body = b""
for kind, s in kinds:
    data = png(s)
    body += kind + struct.pack(">I", len(data) + 8) + data
(out / "frameling.icns").write_bytes(b"icns" + struct.pack(">I", len(body) + 8) + body)
print(f"wrote {out / 'frameling.ico'} and {out / 'frameling.icns'}")
