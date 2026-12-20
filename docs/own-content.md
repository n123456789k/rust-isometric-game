# Running on our own content

Where the client's art, data and assets come from today, what "our own" costs, and
in what order it can be replaced. Measured against the deployed build, not
estimated.

## What we call today

A single load of the demo room, recorded at the network level:

| Host | Requests | Bytes | What it is |
|---|---|---|---|
| `images.habbo.com` | 106 | 12.0 MB | every sprite, sound and window skin |
| our origin | 9 | 6.4 MB | the wasm bundle (4.7 MB) and gamedata proxied from the hotel |
| `api.github.com` | 1 | 4.0 KB | the client's own release check |

The `images.habbo.com` traffic breaks down as:

| Path | Requests | Bytes | What it is |
|---|---|---|---|
| `/habbo-clients/.../generated/*` | 31 | 9.4 MB | the client bundles: window skins, inventory, friend bar, room UI, catalog, sounds, fonts |
| `/gordon/flash-assets-*/​*.hab` | 19 | 1.9 MB | the avatar sprite libraries (`hh_human_hair`, `hh_human_shirt`, `hh_human_item`, pets) |
| `/dcr/*` | 45 | 617 KB | one sprite sheet per piece of furniture in the room |
| `/c_images/*`, `/habbicons/*` | 11 | 78 KB | badges and icons |

## What "our own" actually means

| Category | Count | Note |
|---|---|---|
| Furniture classes | **18,647** | 17,790 floor + 857 wall; each needs a sprite sheet |
| Avatar figure sets | **3,373** | across 3,342 sprite libraries, per the client's own boot log |
| Effects | 252 | |
| Gamedata files | 6 | `external_variables`, `external_texts`, `furnidata`, `figurepartlist`, `figurepartlist_json`, `productdata` |
| Client bundles | ~100 in the release | window skins, inventory, catalog, friend bar, room UI, sounds, fonts |

That is not a code change. Replacing it is authoring a game's entire 2D art
library, which for a hand-drawn game is an artist-months job. The engineering
around it is small by comparison.

## Formats our art has to be authored in

- **Sprite libraries are `.hab` bundles**, a custom binary container (magic `HAB\0`,
  then a deflated index followed by a deflated payload). The `assets` crate reads
  them, and `assets::hab::pack` now writes them, so art authored outside the
  project can be packed into the format the loader reads. The packing step is
  `cargo run -p assets --example habpack -- <dir> <out.hab> [name]`, which reads
  what it wrote back through the real parser before reporting success.
- **Furniture sprite sheets** are fetched per class by name, built from
  `flash.dynamic.download.url` + a name template in `external_variables`. 44 floor
  items in the demo room produced 45 requests, so this scales with content: a room
  only costs what it uses.
- **Gamedata** is JSON/text with a fixed schema (`furnidata` nests
  `roomitemtypes`/`wallitemtypes` → `furnitype`, each with `classname`, `revision`,
  dimensions, colours).
- **The client bundles** carry the UI: window skins, buttons, fonts. Without them
  the client does not boot, so they cannot be skipped — they are the first
  unavoidable art dependency.

## We do not have to replace 18,647 sheets

The counts above are the *hotel's* catalogue, not our workload. The client fetches
furniture art per class **used in the room it is in** — 44 floor items produced 45
requests — and it fetches a figure library only when an avatar wears something from
it. Nothing pulls the catalogue down.

So the content set is defined by the world we build, not by what exists upstream. A
room with twenty pieces of our own furniture costs twenty of our own sprite sheets
and zero requests to anyone else. That is the difference between "port a decade-old
virtual world" and "ship our own small game on this engine", and it is the only
version of this that is reachable.

The consequence for the plan: the art queue is what *our* world contains, and it
grows only when we add content. It is never "18,647 sheets" unless we decide to
rebuild the hotel's catalogue, which we should not.

## Order it can be replaced in

1. **Our own gamedata** (6 files). Self-contained, no art needed to author it, but
   it must describe the art we actually have.
2. **The `.hab` writer**, so art authored as plain PNG + a manifest can be packed
   into the format the client reads. Without this, nothing else can land.
3. **Fonts and window skins** — the minimum for the client to boot without
   reaching the CDN.
4. **Room art**: floors, walls, landscapes, tiles.
5. **Furniture**, class by class. This one is incremental and room-driven: an
   untouched furni class simply never appears in a room we build.
6. **Avatars**: figure sets and libraries, then effects.
7. Drop the GitHub release check, or point it at our own repo.

Steps 1–3 are what make "zero requests to the hotel" true. Steps 4–6 are the
artist's queue, and step 5 is the only one that can be deferred indefinitely
without breaking the client.

## Art direction

The reference the user gave (Witchbrook) is a painted pixel-art life-sim: soft
edges inside a pixel grid, warm desaturated palette, high-contrast readable
silhouettes, larger-than-Habbo characters with visible costume detail, and layered
tiles that blend rather than reading as a grid.

Constraints it imposes on us:

- **Author it, do not lift it.** Existing sprite sheets on the reference site and
  the hotel's CDN are both copyrighted. Emulating a style is fine; copying files is
  not. Every sprite we ship has to be ours.
- **The client draws instanced quads from an atlas with integer zoom only**, so
  art must be authored at the final pixel size and scaled by whole numbers. No
  fractional scaling, no filtering — soft edges have to come from the artwork, not
  from the sampler.
- **Silhouette and colour have to carry the read**, because the client has no
  lighting model beyond what the sprite sheets contain.

## What is blocked

The art for our own world — the room, the furniture and the characters it contains.
Nothing generates that; it is an art-production commitment. What this document and
the packing tool establish is the pipeline it drops into, so that art, once
authored, can be packed and loaded without touching the client.
