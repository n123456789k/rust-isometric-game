# Our own content

Files here are served by the web server in preference to anything mirrored from
upstream, at the same path. Dropping a file in replaces that asset; nothing else
has to change.

So replacing the client's textures with our own is: author the file, put it at the
path the client asks for, reload. If a file is missing here, the server fetches the
upstream one once, caches it, and serves that instead — which is how the game runs
today and how it will be replaced a file at a time.

## Paths

The client asks for assets by the same paths upstream serves them, so paths here
mirror the CDN's layout:

| Path | What it holds |
|---|---|
| `habbo-clients/classic-js/prod/<release>/generated/` | client bundles: window skins, inventory, catalog, friend bar, room UI, sounds, fonts |
| `gordon/<release>/` | figure libraries (`.hab`): hair, shirt, item, pets |
| `dcr/` | furniture sprite sheets, one per class |
| `c_images/`, `habbicons/` | badges and icons |
| `habbo-imaging/` | composed badge images |

`.hab` bundles are packed from a directory of our own art with:

```
cargo run -p assets --example habpack -- <dir> <out.hab> [name]
```

## Two things to know

- **Author it, do not lift it.** Everything the client shows today comes from the
  hotel's CDN. Its art is copyrighted, and so is every other game's; emulating a
  style is fine, copying files is not. Anything shipped from here has to be ours.
- **The paths are upstream's layout, and they are a starting point, not a design.**
  Nothing requires us to keep them; they exist so a file dropped here lands where
  the client already looks.
