#!/usr/bin/env python3
"""Author our own furniture art and pack it into `.hab` bundles.

A furniture bundle is a JSON manifest plus a sprite sheet. The manifest carries the
registration points (`assets`) and the atlas rectangles (`spritesheet.frames`); the
sheet carries the pixels. This keeps the manifest exactly as it was and redraws the
pixels, so the client places our art with the same geometry and nothing else has to
change.

The drawing is ours: an isometric palette of warm, desaturated wood, leaf and cloth
tones with a dark outline, drawn without antialiasing so it stays pixel art.
"""

import json
import os
import struct
import subprocess
import sys
import urllib.request
import zlib
from PIL import Image, ImageDraw

MIRROR = "https://rust-isometric-game-production.up.railway.app"
WORK = os.environ.get("OWN_ASSETS_WORK", "/tmp/own-assets")
REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
ENV = dict(
    os.environ,
    PATH="/data/.hermes/cargo/bin:" + os.environ.get("PATH", ""),
    RUSTUP_HOME="/data/.hermes/rustup",
    CARGO_HOME="/data/.hermes/cargo",
)

OUTLINE = (43, 31, 26, 255)
SHADOW = (0, 0, 0, 56)
WOOD_DARK, WOOD_MID, WOOD_LIGHT = (138, 90, 59, 255), (176, 122, 79, 255), (216, 168, 114, 255)
LEAF_DARK, LEAF_MID, LEAF_LIGHT = (74, 107, 58, 255), (111, 145, 82, 255), (150, 178, 110, 255)
CLOTH_DARK, CLOTH_MID = (122, 79, 84, 255), (162, 110, 112, 255)
POT_DARK, POT_MID = (150, 92, 66, 255), (188, 124, 88, 255)
CREAM = (232, 216, 176, 255)

# Which painter draws a class, and where its bundle lives upstream.
CLASSES = {
    "chair_norja": ("chair", "61856"),
    "table_norja_med": ("table", "61856"),
    "plant_big_cactus": ("plant", "48082"),
    "bottle": ("bottle", "48082"),
}


def read_hab(data):
    assert data[:4] == b"HAB\0"
    packed_len, _, payload_len = (int.from_bytes(data[8 + 4 * i:12 + 4 * i], "little") for i in range(3))
    start = 20
    index = json.loads(zlib.decompress(data[start:start + packed_len]))
    payload = data[start + packed_len:start + packed_len + payload_len]
    out = {}
    for entry in index["entries"]:
        blob = payload[entry["offset"]:entry["offset"] + entry["storedLength"]]
        if entry.get("compression") == "deflate":
            blob = zlib.decompress(blob)
        out[entry["name"]] = blob
    return index.get("name"), out


def fetch(url):
    with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "Mozilla/5.0"}), timeout=90) as r:
        return r.read()


# --- drawing ---------------------------------------------------------------

def iso_box(draw, box, height_ratio, top, left, right, outline=OUTLINE):
    """An isometric cuboid filling the middle of `box`, sized from its width."""
    x, y, w, h = box
    half_w = w * 0.46
    half_d = half_w * 0.5
    cx = x + w / 2
    bottom = y + h - 1
    body = min(h * height_ratio, h - 2)
    top_y = bottom - body

    # top face
    draw.polygon([(cx, top_y - half_d), (cx + half_w, top_y), (cx, top_y + half_d), (cx - half_w, top_y)],
                 fill=top, outline=outline)
    # left face
    draw.polygon([(cx - half_w, top_y), (cx, top_y + half_d), (cx, bottom), (cx - half_w, bottom - half_d)],
                 fill=left, outline=outline)
    # right face
    draw.polygon([(cx + half_w, top_y), (cx, top_y + half_d), (cx, bottom), (cx + half_w, bottom - half_d)],
                 fill=right, outline=outline)
    return top_y, half_w, half_d


def layer_of(sprite):
    """The layer letter in `<class>_64_<layer>_<dir>_<frame>`, or None for a whole object."""
    parts = sprite.split("_")
    for index, part in enumerate(parts):
        if part in ("32", "64") and index + 1 < len(parts) and len(parts[index + 1]) == 1:
            return parts[index + 1]
    return None


def paint_chair(sheet, box, layer):
    draw = ImageDraw.Draw(sheet)
    x, y, w, h = box
    if layer == "c":
        # the backrest sits behind the seat
        draw.polygon([(x + w * 0.44, y + h * 0.02), (x + w * 0.82, y + h * 0.14),
                      (x + w * 0.82, y + h * 0.74), (x + w * 0.44, y + h * 0.62)],
                     fill=WOOD_MID, outline=OUTLINE)
        draw.line([(x + w * 0.50, y + h * 0.20), (x + w * 0.76, y + h * 0.30)], fill=WOOD_LIGHT, width=1)
    elif layer == "b" or layer is None:
        # the seat
        iso_box(draw, (x, y + h * 0.40, w, h * 0.60), 0.72, WOOD_LIGHT, WOOD_MID, WOOD_DARK)
    else:
        # the legs: two visible in isometric, drawn as slim wedges under the seat
        for foot in (0.34, 0.66):
            draw.polygon([(x + w * foot, y + h * 0.52), (x + w * (foot + 0.07), y + h * 0.60),
                          (x + w * (foot + 0.07), y + h * 0.96), (x + w * foot, y + h * 0.88)],
                         fill=WOOD_DARK, outline=OUTLINE)


def paint_table(sheet, box, layer):
    draw = ImageDraw.Draw(sheet)
    x, y, w, h = box
    if layer == "b":
        # a pedestal under the top
        iso_box(draw, (x + w * 0.16, y + h * 0.30, w * 0.68, h * 0.70), 0.86, WOOD_MID, WOOD_DARK, WOOD_DARK)
    else:
        iso_box(draw, (x, y + h * 0.04, w, h * 0.52), 0.42, WOOD_LIGHT, WOOD_MID, WOOD_DARK)


def paint_plant(sheet, box, layer):
    draw = ImageDraw.Draw(sheet)
    x, y, w, h = box
    cx = x + w / 2
    # fronds first so the pot overlaps them
    for lean, tone in ((-0.55, LEAF_DARK), (0.55, LEAF_DARK), (0.0, LEAF_MID)):
        tip_x = cx + w * lean
        top = y + h * (0.02 + 0.10 * abs(lean))
        draw.polygon([(cx, y + h * 0.78), (tip_x - w * 0.20, top), (tip_x, top + h * 0.06),
                      (tip_x + w * 0.20, top + h * 0.02)], fill=tone, outline=OUTLINE)
    draw.polygon([(cx - w * 0.06, y + h * 0.72), (cx, y + h * 0.06), (cx + w * 0.06, y + h * 0.72)],
                 fill=LEAF_LIGHT, outline=OUTLINE)
    # pot
    draw.polygon([(x + w * 0.26, y + h * 0.62), (x + w * 0.74, y + h * 0.62),
                  (x + w * 0.66, y + h * 0.98), (x + w * 0.34, y + h * 0.98)], fill=POT_MID, outline=OUTLINE)
    draw.line([(x + w * 0.26, y + h * 0.62), (x + w * 0.74, y + h * 0.62)], fill=CREAM, width=1)


def paint_bottle(sheet, box, layer):
    draw = ImageDraw.Draw(sheet)
    x, y, w, h = box
    cx = x + w / 2
    draw.polygon([(cx - w * 0.16, y + h * 0.30), (cx + w * 0.16, y + h * 0.30),
                  (cx + w * 0.26, y + h * 0.98), (cx - w * 0.26, y + h * 0.98)], fill=LEAF_DARK, outline=OUTLINE)
    draw.rectangle([cx - w * 0.09, y + h * 0.04, cx + w * 0.09, y + h * 0.32], fill=LEAF_MID, outline=OUTLINE)
    draw.line([(cx - w * 0.06, y + h * 0.20), (cx - w * 0.06, y + h * 0.90)], fill=LEAF_LIGHT, width=1)


def paint_crate(sheet, box, layer):
    iso_box(ImageDraw.Draw(sheet), box, 0.9, WOOD_LIGHT, WOOD_MID, WOOD_DARK)


PAINTERS = {"chair": paint_chair, "table": paint_table, "plant": paint_plant,
            "bottle": paint_bottle, "crate": paint_crate}


def paint_shadow(sheet, box):
    draw = ImageDraw.Draw(sheet)
    x, y, w, h = box
    draw.ellipse([x, y + h * 0.55, x + w - 1, y + h - 1], fill=SHADOW)


def build_sprite(sheet, box, sprite, painter):
    if "_sd_" in sprite:
        paint_shadow(sheet, box)
    elif "_icon_" in sprite:
        painter(sheet, box, None)  # an icon shows the whole object, not one layer
    else:
        painter(sheet, box, layer_of(sprite))


def make_class(name, painter, revision):
    url = f"{MIRROR}/dcr/hof_furni/{revision}/{name}.hab"
    archive_name, files = read_hab(fetch(url))
    manifest = json.loads(files[f"{name}.json"])
    original = Image.open(__import__("io").BytesIO(files[f"{name}.png"])).convert("RGBA")

    sheet = Image.new("RGBA", original.size, (0, 0, 0, 0))
    frames = manifest["spritesheet"]["frames"]
    for key, meta in frames.items():
        sprite = key[len(name) + 1:] if key.startswith(f"{name}_") else key
        rect = meta["frame"]
        box = (rect["x"], rect["y"], rect["w"], rect["h"])
        build_sprite(sheet, box, sprite, painter)

    directory = os.path.join(WORK, name)
    os.makedirs(directory, exist_ok=True)
    png_path = os.path.join(directory, f"{name}.png")
    json_path = os.path.join(directory, f"{name}.json")
    sheet.save(png_path)
    with open(json_path, "w") as handle:
        json.dump(manifest, handle)
    # a 4x preview of the whole sheet, for looking at before anything is deployed
    sheet.resize((sheet.width * 4, sheet.height * 4), Image.NEAREST).save(os.path.join(WORK, f"preview_{name}.png"))

    out_dir = os.path.join(REPO, "content", "dcr", "hof_furni", revision)
    os.makedirs(out_dir, exist_ok=True)
    target = os.path.join(out_dir, f"{name}.hab")
    result = subprocess.run(
        ["cargo", "run", "--quiet", "-p", "assets", "--example", "habpack", "--", directory, target, name],
        cwd=REPO, env=ENV, capture_output=True, text=True)
    print(f"{name}: {result.stdout.strip() or result.stderr.strip()}")
    return f"{name}: {len(frames)} sprites, sheet {sheet.width}x{sheet.height}"


def main():
    os.makedirs(WORK, exist_ok=True)
    for name, (painter, revision) in CLASSES.items():
        try:
            print(main_one(name, painter, revision))
        except Exception as error:
            print(f"{name}: FAILED {error}", file=sys.stderr)


def main_one(name, painter, revision):
    return make_class(name, PAINTERS[painter], revision)


if __name__ == "__main__":
    main()
