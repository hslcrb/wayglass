"""Renders the Wayglass mark (monochrome glass hourglass) into PNG/ICO/ICNS.

Pure standard library: writes PNG, ICO (32 bit DIB entries) and ICNS containers
by hand so the build has no extra tooling requirements.
"""

import math
import os
import struct
import zlib

SS = 3  # supersampling factor


def rounded_rect_cov(x, y, size, radius):
    # returns coverage 0..1 for a point in normalized 0..1 space
    r = radius
    cx = min(max(x, r), 1 - r)
    cy = min(max(y, r), 1 - r)
    dx = x - cx
    dy = y - cy
    return 1.0 if (dx * dx + dy * dy) <= r * r else 0.0


def point_in_tri(px, py, ax, ay, bx, by, cx, cy):
    d1 = (px - bx) * (ay - by) - (ax - bx) * (py - by)
    d2 = (px - cx) * (by - cy) - (bx - cx) * (py - cy)
    d3 = (px - ax) * (cy - ay) - (cx - ax) * (py - ay)
    has_neg = d1 < 0 or d2 < 0 or d3 < 0
    has_pos = d1 > 0 or d2 > 0 or d3 > 0
    return not (has_neg and has_pos)


def in_rect(px, py, x0, y0, x1, y1):
    return x0 <= px <= x1 and y0 <= py <= y1


def mark_alpha(x, y):
    """Coverage of the white hourglass mark at a normalized point."""
    top = point_in_tri(x, y, 0.305, 0.225, 0.695, 0.225, 0.5, 0.505)
    bottom = point_in_tri(x, y, 0.5, 0.505, 0.305, 0.775, 0.695, 0.775)
    frame_top = in_rect(x, y, 0.275, 0.175, 0.725, 0.222)
    frame_bottom = in_rect(x, y, 0.275, 0.778, 0.725, 0.825)
    return 1.0 if (top or bottom or frame_top or frame_bottom) else 0.0


def render(size):
    """Returns RGBA bytes for one square icon."""
    out = bytearray(size * size * 4)
    inv = 1.0 / size
    for py in range(size):
        for px in range(size):
            bg = 0.0
            fg = 0.0
            for sy in range(SS):
                for sx in range(SS):
                    x = (px + (sx + 0.5) / SS) * inv
                    y = (py + (sy + 0.5) / SS) * inv
                    bg += rounded_rect_cov(x, y, size, 0.235)
                    fg += mark_alpha(x, y)
            samples = SS * SS
            bg /= samples
            fg /= samples
            # background: near black with a faint vertical lift, mark: white to grey
            if bg <= 0.0 and fg <= 0.0:
                idx = (py * size + px) * 4
                out[idx:idx + 4] = b"\x00\x00\x00\x00"
                continue
            y_norm = py * inv
            bg_shade = int(12 + 10 * y_norm)
            fg_shade = int(255 - 40 * (1 - y_norm))
            r = int(bg_shade * (1 - fg) + fg_shade * fg)
            g = r
            b = r
            alpha = int(255 * max(bg, fg))
            idx = (py * size + px) * 4
            out[idx:idx + 3] = bytes((r, g, b))
            out[idx + 3] = alpha
    return bytes(out)


def png_bytes(size, rgba):
    raw = bytearray()
    stride = size * 4
    for y in range(size):
        raw.append(0)
        raw.extend(rgba[y * stride:(y + 1) * stride])

    def chunk(tag, data):
        return (struct.pack(">I", len(data)) + tag + data +
                struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF))

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) +
            chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b""))


def ico_bytes(images):
    """images: list of (size, rgba). Written as 32 bit BMP entries."""
    count = len(images)
    header = struct.pack("<HHH", 0, 1, count)
    entries = b""
    payload = b""
    offset = 6 + 16 * count
    for size, rgba in images:
        dib = bytearray()
        dib.extend(struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, size * size * 4, 0, 0, 0, 0))
        for y in range(size - 1, -1, -1):
            row = bytearray()
            for x in range(size):
                idx = (y * size + x) * 4
                r, g, b, a = rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]
                row.extend((b, g, r, a))
            dib.extend(row)
        mask_row = ((size + 31) // 32) * 4
        dib.extend(b"\x00" * (mask_row * size))
        entries += struct.pack("<BBBBHHII", size if size < 256 else 0, size if size < 256 else 0,
                               0, 0, 1, 32, len(dib), offset)
        offset += len(dib)
        payload += bytes(dib)
    return header + entries + payload


def icns_bytes(images):
    chunks = b""
    mapping = {128: b"ic07", 256: b"ic08", 512: b"ic09", 1024: b"ic10"}
    for size, rgba in images:
        tag = mapping.get(size)
        if not tag:
            continue
        data = png_bytes(size, rgba)
        chunks += tag + struct.pack(">I", len(data) + 8) + data
    return b"icns" + struct.pack(">I", len(chunks) + 8) + chunks


def main():
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    assets = os.path.join(root, "assets", "logo")
    icons = os.path.join(root, "src-tauri", "icons")
    os.makedirs(assets, exist_ok=True)
    os.makedirs(icons, exist_ok=True)

    base = render(1024)
    scaled = {}

    def downscale(rgba, src, dst):
        out = bytearray(dst * dst * 4)
        ratio = src / dst
        for y in range(dst):
            y0 = int(y * ratio)
            y1 = max(y0 + 1, int((y + 1) * ratio))
            for x in range(dst):
                x0 = int(x * ratio)
                x1 = max(x0 + 1, int((x + 1) * ratio))
                r = g = b = a = 0
                n = 0
                for sy in range(y0, y1):
                    for sx in range(x0, x1):
                        idx = (sy * src + sx) * 4
                        r += rgba[idx]
                        g += rgba[idx + 1]
                        b += rgba[idx + 2]
                        a += rgba[idx + 3]
                        n += 1
                out[(y * dst + x) * 4:(y * dst + x) * 4 + 4] = bytes((r // n, g // n, b // n, a // n))
        return bytes(out)

    scaled[1024] = base
    for size in (512, 256, 128, 64, 48, 32, 16):
        scaled[size] = downscale(base, 1024, size)

    for size, rgba in scaled.items():
        path = os.path.join(icons, f"{size}x{size}.png")
        with open(path, "wb") as fh:
            fh.write(png_bytes(size, rgba))
        if size in (128, 256, 512, 1024):
            with open(os.path.join(assets, f"wayglass-{size}.png"), "wb") as fh:
                fh.write(png_bytes(size, rgba))

    with open(os.path.join(icons, "icon.ico"), "wb") as fh:
        fh.write(ico_bytes([(s, scaled[s]) for s in (16, 32, 48, 64, 128, 256)]))
    with open(os.path.join(icons, "icon.icns"), "wb") as fh:
        fh.write(icns_bytes([(s, scaled[s]) for s in (128, 256, 512, 1024)]))

    svg = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" role="img" aria-label="Wayglass">
  <rect x="0" y="0" width="1024" height="1024" rx="240" ry="240" fill="#0c0c0c"/>
  <rect x="282" y="179" width="460" height="48" fill="#ffffff"/>
  <rect x="282" y="797" width="460" height="48" fill="#ffffff"/>
  <path d="M312 230 L712 230 L512 517 Z" fill="#ffffff"/>
  <path d="M512 507 L712 794 L312 794 Z" fill="#f2f2f2"/>
</svg>
"""
    with open(os.path.join(assets, "wayglass-mark.svg"), "w", encoding="utf-8") as fh:
        fh.write(svg)
    print("icons written:", sorted(os.listdir(icons)))


if __name__ == "__main__":
    main()
