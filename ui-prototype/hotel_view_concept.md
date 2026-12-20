# Hotel View as Default Screen: UX/Engineering Concept

**Goal:** Make the hotel view (landing page) the client's default screen instead of immediately loading into a room on login.

---

## 1. Current Boot Flow: Where the Client Goes Today

### Entry Point
**File:** `crates/client/src/modules/client_demo/server.rs:143–168`

On `SSOTicket` (login), the demo server sends `NavigatorSettings` with `room_to_enter` set via:

```rust
// server.rs:155–157
out.send("NavigatorSettings", |w| {
    w.int(1).int(landing.room_to_enter());
})?;
```

**File:** `crates/client/src/modules/client_demo/landing.rs:9–11`

```rust
pub fn room_to_enter(self) -> i32 {
    if self.stay_in_hotel_view { 0 } else { 1 }
}
```

Currently `stay_in_hotel_view` defaults to `false` → `room_to_enter() == 1`.

### Room Entry Decision
**File:** `crates/client/src/modules/game_navigator/mod.rs:213–224` (in `Navigator::packet`)

```rust
"NavigatorSettings" => {
    let Ok(s) = NavigatorSettings::parse(r) else { return };
    self.home_room = s.home_room;
    // ...
    if !self.entered {
        self.entered = true;
        if s.room_to_enter > 0 {
            open_room(ctx, s.room_to_enter);  // ← THE TRIGGER
        }
    }
}
```

### Room Entry Path
**File:** `crates/client/src/modules/game_navigator/mod.rs:100–109`

```rust
pub fn open_room(ctx: &mut Ctx, room_id: i32) {
    start_session(ctx, room_id);
    ctx.send("OpenFlatConnection", |w| {
        w.int(room_id).str("").int(-1);
    });
}

fn start_session(ctx: &mut Ctx, room_id: i32) {
    log::info!("opening room {room_id}");
    ctx.emit(Event::RoomSessionStarted { room_id });
}
```

**File:** `crates/client/src/modules/client_demo/server.rs:275–295`

The demo server handles `OpenFlatConnection` and calls `room.enter(&mut out)?` (line 292), which sends `RoomReady`.

**File:** `crates/client/src/modules/game_room/mod.rs:193–204`

```rust
fn handle(&mut self, ctx: &mut Ctx, name: &str, r: &mut Reader) -> WireResult<()> {
    if name == "RoomReady" {
        let m = RoomReady::parse(r)?;
        if ctx.state.room.as_ref().is_some_and(|v| v.room_id == m.room_id) {
            return Ok(());
        }
        log::info!("entering room {} ({})", m.room_id, m.model);  // ← "entering room 1 (model_demo)"
        ctx.state.room = Some(RoomView::new(m.room_id, m.model));
        // ...
        ctx.emit(Event::RoomEntered { room_id: m.room_id });
        return Ok(());
    }
```

**Result:** The client populates `ctx.state.room` and emits `RoomEntered`, causing room rendering and hotel view deactivation.

---

## 2. The Hotel View Module: What Exists vs. Missing

**Location:** `crates/client/src/modules/game_hotel_view/`

**Total Lines:** 2313 (Rust + HTML templates)

### Implemented Components

| File | Purpose | Lines | Key Facts |
|------|---------|-------|-----------|
| `mod.rs` | Module entry, activation/drawing | 163 | Activates on `NavigatorSettings` with `room_to_enter <= 0` (line 96–99). Draws only when `self.active && ctx.state.room.is_none()` (line 141). |
| `config.rs` | Server config from variables | 175 | Loads 6 widget slots, pane widths, separator titles, text colors from `landing.view.*` variables. |
| `widget.rs` | Widget types | 201 | Implements `generic`, `widgetcontainer`, `avatarimage`. Lists 18 unported types (lines 12–31): catalog promos, community goals, daily quests, bonusrare, etc. |
| `elements.rs` | Generic widget elements | — | Buttons, links, captions, bodytext, spacing (HTML templates exist). |
| `compose.rs` | Layout composition | 109 | Builds final HTML node tree from background + fixed widgets + grid + movers. |
| `grid.rs` | Dynamic slot layout | — | Calculates positions for 5 dynamic slots with 2 possible separators. |
| `movers.rs` | Animated foreground objects | 333 | 4 motion types (linear, random walk, spiral, animated). Loads from `landing.view.bgobject.*` or `landing.view.{code}.bgobject.*` variables. Up to 20 objects. |
| `generic.rs` | Generic widget builder | — | Parses element lists, handles config date/time scheduling. |
| `kit.rs` | View building utilities | — | Autosize, localize, colorize helpers. |
| `view.rs` | LandingView orchestration | — | Coordinates widgets, movers, timing codes, event actions (catalog page, client link, web link). |

### HTML Templates (`views/`)
- `landing_view_default_dynamic_layout.html` (layout root)
- `generic_widget.html`, `widget_container_widget.html`, `dynamic_widget_grid.html`
- `element_button.html`, `element_link.html`, `element_title.html`, `element_caption.html`, `element_subcaption.html`, `element_bodytext.html`, `element_spacing.html`
- `dynamic_widget_grid_separator.html`, `avatar_image.html`, `moving_object_floating.html`

### What Is Missing

1. **Landscape rendering:** Mentioned as "not implemented" upstream. The hotel view has no background landscape (sky/cityscape, like .nitro/legacy Flash hotel views). The current implementation composes widgets over a flat background.
   - `crates/room/src/materials.rs:57,105,106,121,171,179` references landscape data parsing from XML, but no rendering observed in hotel view.
2. **Room canvas integration:** The hotel view does not reuse any part of the room renderer (`game_room/planes`, isometric furni). It draws via `WindowPainter` (UI-layer rendering, not 3D isometric).
3. **A complete set of widgets:** Only 3 widget types ported (`generic`, `widgetcontainer`, `avatarimage`). The 18 unported types (catalog promos, community goals, etc.) would require referencing the original Flash client or server config.
4. **A "Browse Rooms" embedded navigator:** Not present. Users would open the full navigator window.

### Size Estimate
- Core logic: ~1200 lines Rust
- Templates: ~1100 lines HTML
- **No heavy 3D or lighting logic:** purely 2D UI.

---

## 3. Proposed Flow: Boot → Hotel View → Room Entry/Exit

| Step | Trigger | State Change | Server Request | Client Action |
|------|---------|--------------|----------------|---------------|
| 1. Boot | User launches client | — | `SSOTicket` | — |
| 2. Login handshake | Server authenticates | `ctx.state.me` populated | — | Receives `UserObject`, `AuthenticationOK` |
| 3. NavigatorSettings | Server sends `room_to_enter = 0` | `self.entered = true` in Navigator | — | Hotel view activates (`game_hotel_view/mod.rs:48–55`), no `open_room()` call |
| 4. Hotel view shown | — | `ctx.state.room = None` | — | Widgets/movers draw, toolbar shows hotel icons |
| 5. User clicks "Navigator" | Toolbar click → `Event::Toolbar(Navigator)` | Navigator window opens | `NewNavigatorInit` (line 307) | Search results shown |
| 6. User chooses room | Navigator click → `open_room(ctx, room_id)` | Navigator `self.entered = true` | `OpenFlatConnection` → `RoomReady` | `ctx.state.room = Some(...)`, `Event::RoomEntered`, hotel view deactivates (line 121) |
| 7. User exits room | Home button or quit | `ctx.state.room = None` | `Quit` packet | `Event::RoomLeft`, hotel view reactivates (line 122) |

### State That Persists

**Available throughout:**
- `ctx.state.me`: avatar name, figure, ID (`crates/client/src/host.rs`, part of `State` struct)
- `ctx.state.wallet`: credits, activity points (duckets, diamonds) — updated independently of room
- `ctx.state.unseen`: badge counts for inventory/catalog/etc. — toolbar updates (line `client_toolbar/mod.rs:86–99`)
- Friend list: maintained by `game_messenger` module (not room-dependent)

**Lost on room exit:**
- `ctx.state.room`: the room model, heightmap, floor items list
- `ctx.state.furni`: floor/wall item instances
- `ctx.state.units`: room avatars (users, pets, bots)

---

## 4. Screen/Module Mapping

| Screen | Existing Module | Host Surface | In Hotel View? | In Room? |
|--------|-----------------|--------------|----------------|----------|
| Hotel view background + widgets | `game_hotel_view` | Full screen (layer 1) | ✓ | ✗ (deactivates on `RoomEntered`) |
| Navigator | `game_navigator` | Draggable window (layer 110) | ✓ | ✓ |
| Catalog | `game_catalog` | Draggable window | ✓ (opens via widget button or toolbar) | ✓ |
| Inventory | `game_inventory` | Draggable window | ✓ (toolbar icon) | ✓ |
| Messenger (friends/chat) | `game_messenger` | Sidebar + conversation windows | ✓ | ✓ |
| Quests | `game_quests` | HUD overlay | ✓ (can track outside room) | ✓ |
| Toolbar | `client_toolbar` | Bottom bar (layer 95) | ✓ (shows hotel icons) | ✓ (shows room icons, home button) |

**Note:** The toolbar already toggles between `BarState::Hotel` and `BarState::Room` (`client_toolbar/mod.rs:50–52`, responds to `RoomEntered`/`RoomLeft`). No additional state machine needed.

---

## 5. Minimal Code Change: One-Line Fix

**File:** `crates/client/src/modules/client_demo/landing.rs:4–11`

```diff
 #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
 pub struct DemoLanding {
-    pub stay_in_hotel_view: bool,
+    pub stay_in_hotel_view: bool,  // ← change default to true
 }

 impl DemoLanding {
     pub fn room_to_enter(self) -> i32 {
-        if self.stay_in_hotel_view { 0 } else { 1 }
+        if self.stay_in_hotel_view { 0 } else { 1 }  // ← already correct logic
     }
 }
```

**Change:**

Instantiate `DemoLanding { stay_in_hotel_view: true }` when creating the demo server.

**File:** `crates/client/src/modules/client_demo/mod.rs` (startup code, not shown fully here, but the demo hotel is created with `DemoLanding::default()` somewhere).

Alternatively, set `stay_in_hotel_view: true` in the CLI args for `--demo` mode.

**What Would Visibly Happen:**

1. Client boots, logs in.
2. `NavigatorSettings` arrives with `room_to_enter == 0`.
3. `game_navigator/mod.rs:221` sees `s.room_to_enter <= 0` → does **not** call `open_room()`.
4. `game_hotel_view/mod.rs:96–99` sees `s.room_to_enter <= 0` → calls `self.activate(ctx)`.
5. Hotel view draws its widgets/movers.
6. User sees the landing page (no room).
7. Clicking "Navigator" or "Home" (if home is set to 0) does nothing; clicking a specific room in Navigator → enters room as normal.

**Missing for Correct Implementation:**

- **Toolbar "Home" button behavior:** Currently `client_toolbar/mod.rs:64–70` checks `if icon == RECEPTION` and quits the room if inside one. It should **not** try to enter a room if `home_room == 0`. Add a guard:

```diff
         if icon == RECEPTION {
             if ctx.state.room.is_some() {
                 ctx.send("Quit", |_| {});
                 ctx.state.room = None;
                 ctx.emit(Event::RoomLeft);
                 bar.set_state(BarState::Hotel);
+            } else {
+                // already in hotel view, do nothing or open navigator
             }
         }
```

- **Navigator opening on boot (optional):** Some clients auto-open the navigator when landing. Currently it waits for user click. To auto-open, emit `Event::Toolbar(ToolbarIcon::Navigator)` after hotel view activates. Not required for minimal change.

---

## 6. Landscape Implementation: Cheapest Honest Approach

### Problem
Hotel views in Habbo (Flash/.nitro) have a **static background landscape** (sky, buildings, distant scenery) behind the widget layer. The current hotel view just draws widgets over a flat background node from the layout.

### Renderer Constraints
**File:** `crates/render/src/lib.rs:1–112, docs/migration/blueprint.md:106`

- Instanced quad renderer (wgpu).
- Atlas pages (texture packing).
- Integer zoom only (no fractional scale).
- No lighting model, no depth buffer (just z-sorted quads).

### Options

| Approach | Implementation | Cost | Downsides |
|----------|----------------|------|-----------|
| A. Static fullscreen quad | Add `landscape.png` to assets, render as a single quad at z=0 behind all widgets. Update `game_hotel_view/mod.rs:140–162` to push one `Quad::sprite(landscape_tex, 0, 0, false)` before `WindowPainter`. | ~10 lines | No parallax, no animation. Must fit in atlas (or use a dedicated non-paged texture). |
| B. Layered quads (parallax) | 2–3 quads (sky, far buildings, near buildings) with offset on mouse move. Store in `HotelView` state, update in `update()`. | ~50 lines | Still no depth, requires art for each layer. |
| C. Static HTML background | Set `background-image` on the landing layout root node. | 0 Rust lines (content change only) | Cannot interact with 3D/room elements (fine for hotel view). Browser handles scaling. |
| D. Skip landscape | Accept a minimal look; rely on widget backgrounds/images for visual interest. | 0 lines | Less authentic to Habbo UX. |

### Recommendation: **Option A** (Static Quad, Single Large Texture)

**Reasoning:**
- Honest: clearly states it's a static backdrop, no fake depth.
- Fast: one quad, one draw call.
- Scales at integer zoom like everything else.
- Cheap engineering: add one quad to the draw list, load one image.

**Code Change:**

**File:** `crates/client/src/modules/game_hotel_view/mod.rs:140–162` (in `HotelView::draw`)

```rust
fn draw(&mut self, ctx: &mut Ctx, frame: &mut Frame) {
    if !self.active || ctx.state.room.is_some() || self.view.is_none() {
        return;
    }
+   // Draw landscape backdrop
+   let state = &mut *ctx.state;
+   if let Some(landscape_uri) = state.boot.as_ref()
+       .and_then(|b| b.gamedata.variables.get("landing.view.landscape.uri"))
+   {
+       if let Some(tex) = state.assets.peek_image(landscape_uri) {
+           frame.overlay.push(Quad::sprite(tex, 0.0, 0.0, false));
+       }
+   }
    self.draw_avatar(ctx);
    // …
}
```

**Asset:** Add `landing.view.landscape.uri=hotel_view/landscape_v1.png` to external config (Gamedata variables), ship `landscape_v1.png` as a widescreen 1920×1080 image (or 1280×720 if smaller atlas).

**Note:** If the image exceeds atlas page size (e.g., 2048×2048), either:
1. Downscale the asset.
2. Use a non-paged texture (requires renderer change to support multiple textures, more than 10 lines).

Option A is honest because it admits the limitation: **the client can draw large static images as quads, one per asset, no fancy 3D**. That is what the renderer does.

---

## 7. Unclear/Risky Items

1. **Timing code scheduling:** `game_hotel_view/widget.rs:124–129, server.rs:209–214` handle dynamic widget swapping per time-of-day. If a hotel view widget references a timed catalog page or event that the server must know about, this requires **server-side implementation** (the demo server currently returns canned timing codes). Real deployment needs backend.

2. **Unported widget types:** 18 widget types listed as unported (`widget.rs:12–31`). If the hotel view config references one (e.g., `expiringcatalogpage`), it logs "not ported yet" and renders nothing. **Unknown scope** without Flash/legacy specs.

3. **Navigator auto-opening:** Some clients open the navigator by default on the hotel view. This is a UX choice, not a technical blocker. Unmapped in current code.

4. **Room preview in Navigator:** When browsing rooms, the navigator shows a rendered preview of the room. This is handled by `crates/client/src/room_preview.rs` and is **independent** of hotel view vs. room state. Should work in both.

5. **State persistence across room entry/exit:** Inventory, messenger, catalog are **already** designed to work in and out of rooms (their windows persist, data is not cleared on `RoomLeft`). No known issue, but untested in this exact flow.

6. **Initial asset load:** Hotel view widgets reference images (`landing.view.{code}.image`). If the asset loader is not primed, the view waits (`mod.rs:158–161` checks `settled()` before emitting `HotelViewReady`). This is **already implemented** but adds load time (no blocker, just UX).

7. **Clicking "Home" when home is 0:** Currently ambiguous. Proposal: open navigator, or do nothing. Needs UX decision.

---

## Summary: 5 Key Conclusions

1. **Boot path trigger:** `NavigatorSettings.room_to_enter` sent by demo server (`client_demo/landing.rs:9`, `server.rs:156`) drives whether the client enters a room (>0) or stays in hotel view (0). Change `DemoLanding::default()` to `stay_in_hotel_view: true`.

2. **Hotel view is 2D-only:** No isometric renderer, no room planes. Widgets are HTML nodes rendered by `WindowPainter` over a static background. Movers are animated sprites (333 lines, 4 motion types). Total module size: 2313 lines. Landscape not implemented. Cheapest honest approach: one fullscreen quad with a static image, ~10 lines.

3. **State persistence works:** Avatar (me), wallet, friends, inventory, catalog, messenger all exist outside `ctx.state.room`. Toolbar already toggles hotel/room modes. Navigator opens rooms via `open_room(ctx, room_id)` (line `game_navigator/mod.rs:100`). Exiting a room clears `ctx.state.room`, emits `RoomLeft`, hotel view reactivates (`game_hotel_view/mod.rs:122`).

4. **Minimal change:** One flag (`stay_in_hotel_view: true` in `client_demo/landing.rs:5`) + guard in toolbar home button. Result: client boots to hotel view, user manually enters rooms via Navigator, home button returns to hotel view, all existing modules (catalog/inventory/messenger/quests) function in both contexts.

5. **Risk/unknowns:** Timing code backend (server must supply real scheduling), 18 unported widget types (scope unknown without specs), navigator auto-open UX (not implemented), home==0 behavior (needs decision).
