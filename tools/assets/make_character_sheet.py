#!/usr/bin/env python3
"""Generate a character sprite-sheet template in the format the client loads.

A figure library is a `.hab` bundle of two entries, exactly like furniture: a JSON
manifest and a PNG sheet. The manifest holds the registration offsets (`assets`) and
the atlas rectangles (`spritesheet.frames`); the sheet holds the pixels.

What this produces is a *template*: the correct grid, cell sizes, sprite names,
directions and frame counts for a standard human figure, filled with our own
placeholder mannequin so the poses and proportions are readable. Replace the
placeholder art cell by cell, keep the names, and pack with `habpack`.

Naming, read from a real library: `<h>_<action>_<part>_<set>_<direction>_<frame>`
  h_      the figure prefix (human)
  action  std idle, wlk walk, sit, spk speak, sig sign, wav wave, blw blow, crr carry,
          drk drink, lay, lsp, respect
  part    bd body, hd head, lh left hand, rh right hand, sd shadow
  set     the clothing/hair set id
  dir     0-7, of which 0,1,2,3,7 are drawn and 4,5,6 are the mirrored pair
  frame   the animation frame within the action

The cells are made uniform and larger than the source sprites so art can be drawn
into them freely; each part's registration offset is adjusted by the padding its
sprite gained, which keeps the composite identical.
"""

import io
import json
import os
import re
import subprocess
import urllib.request
import zlib
from PIL import Image, ImageDraw, ImageFont

MIRROR = "https://rust-isometric-game-production.up.railway.app"
LIBRARY = "hh_human_body"
SOURCE = f"{MIRROR}/gordon/flash-assets-PRODUCTION-202612171713-18176249/{LIBRARY}.hab"
REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
OUT = os.path.join(REPO, "tools", "assets", "character-sheet")
ENV = dict(os.environ, PATH="/data/.hermes/cargo/bin:" + os.environ.get("PATH", ""),
           RUSTUP_HOME="/data/.hermes/rustup", CARGO_HOME="/data/.hermes/cargo")

NAME = re.compile(r"^h_([a-z]+)_([a-z]+)_(\d+)_(\d+)_(\d+)$")

# The core figure: idle and walk, every drawn direction.
ACTIONS = [("std", 1), ("wlk", 4)]
DIRECTIONS = [0, 1, 2, 3, 7]

# Uniform cells per part, generous enough to draw into. `pad` is where the source
# sprite's own box sits inside the cell.
PARTS = {
    "bd": {"cell": (48, 64), "label": "body"},
    "hd": {"cell": (32, 40), "label": "head"},
    "lh": {"cell": (16, 40), "label": "left hand"},
    "rh": {"cell": (24, 40), "label": "right hand"},
    "sd": {"cell": (40, 24), "label": "shadow"},
}

OUTLINE = (43, 31, 26, 255)
CLOTH = (122, 79, 84, 255)
CLOTH_LIGHT = (162, 110, 112, 255)
SKIN = (216, 168, 114, 255)
SKIN_DARK = (176, 122, 79, 255)
HAIR = (74, 107, 58, 255)
SHADOW = (0, 0, 0, 56)


def read_hab(data):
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
    return out


def source_lattice():
    with urllib.request.urlopen(urllib.request.Request(SOURCE, headers={"User-Agent": "Mozilla/5.0"}), timeout=90) as r:
        files = read_hab(r.read())
    manifest = json.loads(files[f"{LIBRARY}.json"])
    return manifest["assets"], manifest["spritesheet"]["frames"]


def draw_placeholder(sheet, box, part, direction, frame):
    """Our own mannequin, so the cell's pose and orientation are readable."""
    draw = ImageDraw.Draw(sheet)
    x, y, w, h = box
    cx = x + w / 2
    facing = {0: 0, 1: 1, 2: 2, 3: 3, 7: 4}[direction]      # back, side-back, side, front-side, front
    swing = (frame - 1.5) * 0.10 if frame else 0.0
    # the figure turns: it leans the way it faces, and the shaded side moves with it
    lean = (facing - 2) * 0.09 * w
    turn = (facing - 2) * 0.08 * w

    if part == "sd":
        draw.ellipse([x + 2, y + h * 0.35, x + w - 2, y + h - 1], fill=SHADOW)
        return
    if part in ("lh", "rh"):
        draw.rounded_rectangle([x + w * 0.25, y + h * (0.30 + swing), x + w * 0.75, y + h * (0.95 - swing)],
                               radius=w * 0.3, fill=SKIN, outline=OUTLINE)
        return
    if part == "hd":
        # clamped to the cell, like the seam: an overhanging shape is drawn shifted
        edge = max(w * 0.10 - 1, 0)
        hlean = min(max(lean * 0.5, -edge), edge)
        draw.ellipse([x + w * 0.10 + hlean, y + h * 0.10, x + w * 0.90 + hlean, y + h * 0.78],
                     fill=SKIN, outline=OUTLINE)
        draw.pieslice([x + w * 0.08 + hlean, y + h * 0.06, x + w * 0.92 + hlean, y + h * 0.70],
                      180, 360, fill=HAIR, outline=OUTLINE)
        if facing >= 2:      # eyes only once the face has turned towards the viewer
            off = w * (0.06 * (2 - min(facing, 2)))
            eye = w * 0.09
            for side in (-1, 1):
                ex = x + w / 2 + hlean + side * w * 0.18 - off * side
                draw.ellipse([ex - eye, y + h * 0.40, ex + eye, y + h * 0.40 + eye * 2], fill=OUTLINE)
        return
    # body
    draw.rounded_rectangle([x + w * 0.18 + lean, y + h * 0.06, x + w * 0.82 + lean, y + h * 0.72],
                           radius=w * 0.22, fill=CLOTH, outline=OUTLINE)
    # a lighter panel on the side the figure is turned away from, so direction reads
    draw.rounded_rectangle([x + w * 0.30 + lean - turn * 0.5, y + h * 0.12,
                            x + w * 0.70 + lean - turn * 0.5, y + h * 0.60],
                           radius=w * 0.18, outline=CLOTH_LIGHT)
    # a dark seam down the back, only while the figure faces away. Kept inside the
    # cell: art that overhangs its rectangle is drawn in the wrong place.
    if facing <= 1:
        seam = min(max(x + w * 0.5 + lean - turn * 0.5, x + 1), x + w - 3)
        draw.line([(seam, y + h * 0.14), (seam, y + h * 0.66)], fill=OUTLINE, width=2)
    draw.rounded_rectangle([x + w * 0.30 + lean, y + h * (0.66 + swing), x + w * 0.46 + lean, y + h * 0.99],
                           radius=w * 0.16, fill=SKIN_DARK, outline=OUTLINE)
    draw.rounded_rectangle([x + w * 0.54 + lean, y + h * (0.66 - swing), x + w * 0.70 + lean, y + h * 0.99],
                           radius=w * 0.16, fill=SKIN_DARK, outline=OUTLINE)


def build():
    assets, frames = source_lattice()
    cells = {}          # sprite name -> (manifest assets entry, sheet rect, part, direction, frame)
    layout = {}         # part -> (columns, actions, cell size)

    # Only the actions a part actually animates: the head and the shadow carry idle
    # frames alone, so reserving walk rows for them would leave empty cells.
    for part, meta in PARTS.items():
        cell_w, cell_h = meta["cell"]
        actions = [
            (action, count) for action, count in ACTIONS
            if any(f"h_{action}_{part}_1_{direction}_{frame}" in assets
                   for direction in DIRECTIONS for frame in range(count))
        ]
        layout[part] = (len(DIRECTIONS), actions, (cell_w, cell_h))
        row = 0
        for action, frame_count in actions:
            for frame in range(frame_count):
                for column, direction in enumerate(DIRECTIONS):
                    sprite = f"h_{action}_{part}_1_{direction}_{frame}"
                    if sprite not in assets:
                        continue
                    source = frames.get(f"{LIBRARY}_{sprite}", {}).get("frame", {"w": cell_w, "h": cell_h})
                    pad_x = (cell_w - source["w"]) // 2
                    pad_y = (cell_h - source["h"]) // 2
                    entry = dict(assets[sprite])
                    # the sprite sits inside a bigger cell, so its offset gains that padding
                    entry["x"] = entry["x"] - pad_x
                    entry["y"] = entry["y"] - pad_y
                    cells[sprite] = (entry, (column * cell_w, row * cell_h, cell_w, cell_h), part, direction, frame)
                row += 1
    return cells, layout


def compose(cells, layout):
    """One sheet: parts stacked vertically, each a direction x (action,frame) grid."""
    width = max(columns * cw for columns, _, (cw, _) in layout.values())
    rows_of = lambda actions: sum(count for _, count in actions)
    height = sum(rows_of(actions) * ch for _, actions, (_, ch) in layout.values())
    sheet = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    offset_y = 0
    manifest_frames = {}
    for part, (columns, actions, (cell_w, cell_h)) in layout.items():
        for sprite, (_, box, cell_part, direction, frame) in cells.items():
            if cell_part != part:
                continue
            moved = (box[0], box[1] + offset_y, box[2], box[3])
            draw_placeholder(sheet, moved, part, direction, frame)
            manifest_frames[f"character_{sprite}"] = {
                "frame": {"x": moved[0], "y": moved[1], "w": moved[2], "h": moved[3]},
                "rotated": False, "trimmed": False,
                "spriteSourceSize": {"x": 0, "y": 0, "w": moved[2], "h": moved[3]},
                "sourceSize": {"w": moved[2], "h": moved[3]},
                "pivot": {"x": 0.5, "y": 0.5},
            }
        offset_y += rows_of(actions) * cell_h
    return sheet, manifest_frames


def guided(sheet, layout):
    """A labelled copy. Each section composites only its own slice of the sheet, and
    the plate is sized from the sections it holds, so nothing repeats or is clipped."""
    scale = 2
    left, header, gap = 84, 36, 10
    sections = [(part, columns, actions, w, h, sum(count for _, count in actions))
                for part, (columns, actions, (w, h)) in layout.items()]
    total = 46 + sum(header + rows * ch * scale + gap for _, _, _, _, ch, rows in sections)
    plate = Image.new("RGBA", (left + sheet.width * scale, total), (32, 34, 40, 255))
    draw = ImageDraw.Draw(plate)
    font = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 15)
    small = ImageFont.truetype("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 12)
    draw.text((8, 8), "LUNAR PLAZA character sheet  |  columns = direction 0 1 2 3 7", font=font, fill=(232, 216, 176))
    draw.text((8, 26), "rows = idle, then walk frames  |  replace the art, keep the names", font=small, fill=(188, 124, 88))

    offset_y = 46
    src_y = 0
    for part, columns, actions, cell_w, cell_h, rows in sections:
        grid_w, grid_h = columns * cell_w * scale, rows * cell_h * scale
        slice_image = sheet.crop((0, src_y, sheet.width, src_y + rows * cell_h))
        slice_image = slice_image.resize((slice_image.width * scale, slice_image.height * scale), Image.Resampling.NEAREST)
        plate.alpha_composite(slice_image, (left, offset_y + header))

        draw.text((8, offset_y + 2), f"{part} - {PARTS[part]['label']}", font=font, fill=(150, 178, 110))
        draw.text((8, offset_y + 18), f"cell {cell_w}x{cell_h}", font=small, fill=(150, 178, 110))
        for column, direction in enumerate(DIRECTIONS):
            draw.text((left + column * cell_w * scale + 6, offset_y + 6), str(direction),
                      font=small, fill=(232, 216, 176))
        for column in range(columns + 1):
            x = left + column * cell_w * scale
            draw.line([(x, offset_y + header), (x, offset_y + header + grid_h)], fill=(232, 216, 176, 90))
        row = 0
        for action, frame_count in actions:
            for frame in range(frame_count):
                y = offset_y + header + row * cell_h * scale
                draw.line([(left, y), (left + grid_w, y)], fill=(232, 216, 176, 90))
                draw.text((8, y + 4), f"{action}{frame}", font=small, fill=(188, 124, 88))
                row += 1
        offset_y += header + grid_h + gap
        src_y += rows * cell_h
    return plate


def main():
    os.makedirs(OUT, exist_ok=True)
    stage = os.path.join(OUT, ".stage")
    os.makedirs(stage, exist_ok=True)
    cells, layout = build()
    sheet, frames = compose(cells, layout)

    # the sheet and manifest are the artefacts to work from, so they live in OUT;
    # the staging copy exists only so the bundle never packs a previous bundle
    sheet.save(os.path.join(OUT, "character_sheet.png"), optimize=True)
    sheet.save(os.path.join(stage, "character_sheet.png"), optimize=True)
    guided(sheet, layout).save(os.path.join(OUT, "character_sheet_guide.png"), optimize=True)

    manifest = {
        "assets": {sprite: entry for sprite, (entry, _, _, _, _) in cells.items()},
        "documentClass": "character",
        "spritesheet": {"frames": frames},
    }
    with open(os.path.join(OUT, "character_sheet.json"), "w") as handle:
        json.dump(manifest, handle, indent=1)
    with open(os.path.join(stage, "character_sheet.json"), "w") as handle:
        json.dump(manifest, handle, indent=1)

    result = subprocess.run(
        ["cargo", "run", "--quiet", "-p", "assets", "--example", "habpack", "--",
         stage, os.path.join(OUT, "character_sheet.hab"), "character"],
        cwd=REPO, env=ENV, capture_output=True, text=True)
    print(result.stdout.strip() or result.stderr.strip())
    print(f"sprites: {len(cells)}  sheet: {sheet.size}  parts: {list(layout)}")


if __name__ == "__main__":
    main()
