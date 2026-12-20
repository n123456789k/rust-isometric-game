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
  then a zlib payload with a manifest). The `assets` crate reads them; **there is
  no writer**, so today our own art cannot be packed into one. That writer is the
  first thing the content pipeline needs.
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

The art itself. There is no engineering work that produces 18,647 sprite sheets;
that is an art-production commitment. Everything above is the pipeline that has to
exist first so that art, once authored, can be dropped in and loaded.
