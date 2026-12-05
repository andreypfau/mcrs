# The crosshair of the client: behavioural specification

Version: see `assets/minecraft/version.json`.

This document states how the vanilla client draws the crosshair in the HUD. It states when the
crosshair shows, its sprite, its position and its blend with the world. It also states the
attack indicator under the crosshair and the 3D crosshair of the debug screen. The attack strength
on the server is in `player-attack.md`, section 3. The target of the client is in
`client-block-breaking.md`, section 1, and in `reach.md`, RCH-RNG-002. The document does not
prescribe an architecture.

## 0. Conventions

### 0.1 Terms

- **Local player**, **frame**, **tick**: as `client-camera.md`, section 0.1, defines them. A tick
  of the client is a **client tick**.
- **First person**, **third person back**, **third person front**: the three camera modes, as
  `client-camera.md`, section 0.1, defines them.
- **HUD**, **HUD game mode**: as `client-hotbar.md`, section 0.1, defines them.
- **Hidden HUD**: as `client-health-hud.md`, section 0.1, defines it.
- **In a world**, **screen**: as `client-widget.md`, section 0.1, defines them.
- **Level loading screen**: as `client-title-screen.md`, section 0.1, defines it.
- **Debug screen**: as `client-menu.md`, section 0.1, defines it.
- **GUI unit**, **W**, **H**: as `client-chat.md`, section 0.1, defines them. The origin is the top
  left corner of the GUI. `y` increases down.
- **GUI scale** `g`: the number of window pixels in one GUI unit, in each direction.
- **GUI sprite**: as `client-gui-sprite.md`, section 0.1, defines it. All the sprites of this
  document have the scaling `stretch` in the vanilla pack.
- **Sprite target**: the rectangle into which the HUD draws a GUI sprite. `client-gui-sprite.md`,
  section 0.1, calls it the target.
- **Living entity**: as `client-entities.md`, section 0.1, defines it.
- **Target**, **block target**, **entity target**, **miss**: as `client-block-breaking.md`,
  section 0.1, defines them.
- **Frame target**: the target that the client calculates in each frame (CBK-TGT-001). The active
  item of `reach.md`, RCH-RNG-002, can change it. The ray starts at the eye of the entity that
  the camera follows.
- **Hit point**: the point where the ray of the frame target meets the block or the entity.
- **Attack range item**, **active item**: as `reach.md`, section 0.1 and RCH-RNG-002, define them.
- **Attack counter** `t`, **attack delay** `D`: as `player-attack.md`, section 0.1, defines them.
  In this document, `t` is the counter that the client keeps for the local player
  (`player-attack.md`, ATK-STR-003).
- **Charge** `c`: the value of CHR-SRC-004, from 0 to 1. The crosshair attack indicator shows it.
- **Redstone conductor**: as `block-simulation.md`, section 0.1, defines it.
- **Crosshair**: the GUI sprite `minecraft:hud/crosshair` at the centre of the GUI (CHR-POS-001).
- **Crosshair attack indicator**: the GUI sprites under the crosshair that show the charge
  (section 4).
- **Hotbar attack indicator**: as `client-hotbar.md`, section 0.1, defines it.
- **3D crosshair**: three short axis lines at the centre of the view, which the client draws in
  place of the crosshair (section 5).
- **Spectator target**: a frame target that lets the crosshair show in spectator mode
  (CHR-SHOW-002).
- **Reduced debug state**: the state of CHR-SRC-002. While it is on, the client hides some debug
  data.
- **3D crosshair entry**: the debug entry `minecraft:3d_crosshair` of CHR-SRC-003.
- **Invert blend**: the blend of CHR-DRAW-001.

### 0.2 Provenance, kind and observer

The labels of `registry.md`, section 0.3, apply. The kinds of rule are those of `README.md`,
section "Semantics, not accidents". The language keys and their English texts are in
`assets/minecraft/lang/en_us.json` of the client jar.

The observer of each rule is a player in normal play who sees the HUD at a known GUI scale.

The sprite names and the sprite sizes are in the client jar, under
`assets/minecraft/textures/gui/sprites/hud/`. Each other rule that comes from the reference keeps
the label `source_suggested`.

### 0.3 ID prefixes

| Prefix | Subject |
|--------|---------|
| `CHR-SRC` | the options and the values that the rules read |
| `CHR-SHOW` | when the crosshair and the 3D crosshair show |
| `CHR-POS` | the sprite, the size and the position of the crosshair |
| `CHR-DRAW` | the blend of the crosshair with the content under it |
| `CHR-ATK` | the crosshair attack indicator |
| `CHR-3D` | the shape of the 3D crosshair |
| `CHR-ORD` | the order of the draw with respect to the other parts of the HUD |

### 0.4 Scope

In scope:

- the crosshair, and the conditions that show it or hide it;
- the crosshair attack indicator, and the values of the option "Attack Indicator";
- the 3D crosshair: when it shows and its shape;
- the order of the crosshair with respect to the other parts of the HUD.

Out of scope:

- the hotbar attack indicator. CHR-ATK-001 states only that the value "Hotbar" draws nothing at
  the crosshair;
- the selection box of a block target;
- the debug screen itself, its other entries and the screen of the debug options;
- the camera overlays and the other parts of the HUD that CHR-ORD-001 names. Other documents state
  their draw.

### 0.5 Constants

| Value | Data | Rule |
|-------|------|------|
| Crosshair sprite | `minecraft:hud/crosshair`, 15 × 15 GUI units | CHR-POS-001 |
| Left edge and top edge of the crosshair | `floor((W − 15) / 2)`, `floor((H − 15) / 2)` | CHR-POS-001 |
| Option key, values and default | `attackIndicator`: 0 "OFF", 1 "Crosshair", 2 "Hotbar"; default 1 | CHR-SRC-001 |
| Indicator background and progress sprites | 16 × 4 GUI units | CHR-ATK-003 |
| Indicator full sprite | 16 × 16 GUI units | CHR-ATK-002 |
| Left edge and top edge of the indicator | `floor(W / 2) − 8`, `floor(H / 2) + 9` | CHR-ATK-004 |
| Steps of the progress | `floor(c · 17)`, from 0 to 16 GUI units | CHR-ATK-003 |
| Limit of the attack delay for the full sprite | `D > 5` | CHR-ATK-002 |
| Entity events of the reduced debug state | 22 on, 23 off | CHR-SRC-002 |
| 3D crosshair entry and its default status | `minecraft:3d_crosshair`, `inOverlay` | CHR-SRC-003 |
| Distance of the 3D crosshair from the camera | 1 block | CHR-3D-001 |
| Length of one axis of the 3D crosshair | `0.01 · g` blocks | CHR-3D-001 |
| Line widths of the 3D crosshair | 4 pixels (outline), 2 pixels (colour) | CHR-3D-001 |

---

## 1. Source values

### CHR-SRC-001: The option "Attack Indicator"

- **Inputs:** the option with the language key `options.attackIndicator`, "Attack Indicator".
- **Behavior:**
  1. The option has three values. The table gives the value in `options.txt`, the language key and
     the English text of each value.
  2. The key of the option in `options.txt` is `attackIndicator`. The default is 1, "Crosshair".
  3. An integer outside `0..2` in `options.txt` wraps into the range: the value is `v mod 3`, with
     a result from 0 to 2.

| Value | Language key | Text | Result at the crosshair |
|-------|--------------|------|-------------------------|
| 0 | `options.off` | "OFF" | no indicator |
| 1 | `options.attack.crosshair` | "Crosshair" | the crosshair attack indicator (section 4) |
| 2 | `options.attack.hotbar` | "Hotbar" | no indicator. The hotbar attack indicator shows. |

- **Postconditions:** the screen of the video settings shows the option under the header
  "Preferences" (`client-menu.md`). A change shows in the next frame.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

### CHR-SRC-002: The reduced debug state

- **Inputs:** the option `options.reducedDebugInfo`, "Reduced Debug Info"; the `login` packet
  (play clientbound 50); the `entity_event` packet (play clientbound 34) for the entity id of the
  local player.
- **Behavior:** the reduced debug state is on when one of these conditions is true:
  1. The option "Reduced Debug Info" is on. Its key in `options.txt` is `reducedDebugInfo`, and its
     default is `false`.
  2. The server flag is on. The `login` packet sets the server flag to its Boolean field after
     `simulation_distance`. An `entity_event` with the status 22 sets it on. An `entity_event`
     with the status 23 sets it off.
- **Postconditions:**
  - A `respawn` packet does not change the server flag.
  - A change of the state shows in the next frame.

Provenance: `source_suggested`. Kind: wire. Confidence: medium.

### CHR-SRC-003: The 3D crosshair entry

- **Inputs:** the file `debug-profile.json` in the game directory of the client; the debug screen;
  the reduced debug state.
- **Behavior:**
  1. The 3D crosshair entry has one of three statuses: `alwaysOn`, `inOverlay` or `never`. An entry
     with no status has the status `never`.
  2. The profile `default` gives the 3D crosshair entry the status `inOverlay`. The profile
     `performance` gives it no status.
  3. When the file does not exist or has an error, the client uses the profile `default`.
  4. The 3D crosshair entry is enabled when all these conditions are true:
     1. The status is `alwaysOn`, or the status is `inOverlay` and the debug screen shows.
     2. The reduced debug state is off.
- **Postconditions:**
  - With the profile `default`, the 3D crosshair shows while the debug screen shows. The key F3
    thus replaces the crosshair with the 3D crosshair.
  - While the reduced debug state is on, the debug screen does not replace the crosshair.
  - A change of the debug screen, of the status or of the reduced debug state shows in the next
    frame.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

### CHR-SRC-004: The charge

- **Inputs:** the attack counter `t` and the attack delay `D` of the local player.
- **Behavior:** the charge is `c = clamp(f32(t) / D, 0, 1)`, in `f32`.
- **Postconditions:**
  - The charge does not add 0.5 to `t`. The attack strength `s` of the server adds 0.5
    (`player-attack.md`, ATK-STR-001). Thus `c` is less than `s` until both are 1.
  - The charge changes once in each client tick, not in each frame.
  - Example: with no modifier, `D = 5`. Then `t = 4` gives `c = 0.8`, and `t = 5` gives `c = 1`.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

---

## 2. When the crosshair shows

### CHR-SHOW-001: The conditions of the crosshair

- **Inputs:** a frame in a world; the camera mode; the HUD game mode; the frame target; the 3D
  crosshair entry.
- **Behavior:** the HUD draws the crosshair when all these conditions are true:
  1. The level loading screen does not show (`client-hotbar.md`, CHB-HUD-003).
  2. The HUD is not hidden.
  3. The camera mode is first person.
  4. The HUD game mode is not spectator, or the frame target is a spectator target
     (CHR-SHOW-002).
  5. The 3D crosshair entry is not enabled (CHR-SRC-003).
- **Postconditions:**
  - In survival, creative and adventure mode, the crosshair shows also with a miss.
  - In third person back and in third person front, no crosshair shows.
  - An open screen does not stop the draw. The screen draws over the HUD
    (`client-widget.md`, WID-SCR-004, step 6). Thus the crosshair shows under the chat screen and
    under the death screen.
  - The crosshair attack indicator shows only in a frame that draws the crosshair (CHR-ATK-001).
  - A change of a condition shows in the next frame.

Provenance: `source_suggested`; `source_suggested_black_box_confirmed` for condition 1 in first
person in survival mode, by the experiment of `client-hotbar.md`, CHB-HUD-003. Kind: semantic.
Confidence: medium.

### CHR-SHOW-002: The spectator target

- **Inputs:** the frame target in spectator mode; the client world.
- **Behavior:** the frame target is a spectator target in each of these cases:
  1. It is an entity target, and the entity type is `minecraft:chest_minecart`,
     `minecraft:hopper_minecart`, or a type whose id ends in `_chest_boat` or `_chest_raft`.
  2. It is a block target, and the block is in the list of blocks with a menu below.
  3. It is a block target on a block with a menu of the chest group, and that chest is not
     blocked. The chest group is `minecraft:chest`, `minecraft:trapped_chest` and each block whose
     id ends in `copper_chest`.
  4. It is a block target on `minecraft:nether_portal`, `minecraft:end_portal` or
     `minecraft:end_gateway`.
- **Blocks with a menu:** `crafting_table`, `cartography_table`, `smithing_table`, `loom`,
  `stonecutter`, `grindstone`, `anvil`, `chipped_anvil`, `damaged_anvil`, `enchanting_table`,
  `furnace`, `smoker`, `blast_furnace`, `brewing_stand`, `beacon`, `barrel`, `dispenser`,
  `dropper`, `hopper`, `crafter`, `shulker_box` and each block whose id ends in `_shulker_box`.
  `lectern` is in the list only when its property `has_book` is `true`. Each id has the namespace
  `minecraft`.
- **Blocked chest:** a chest is blocked when one of these conditions is true:
  1. The block above it is a redstone conductor.
  2. A cat (`minecraft:cat`) that sits is in the box of one block above it. A cat sits when its
     entity data has the sitting pose: bit 0 of the entry 18 (`entity-tracking.md`, TRK-DATA-007).
  3. The chest has another half, and the other half meets condition 1 or 2.
     `block-entity-models.md`, BEM-SHAPE-011, states the other half. When the chest has no other
     half, condition 3 is false.
- **Postconditions:**
  - A miss is never a spectator target.
  - A mob, a player, an item frame and an armor stand are never spectator targets.
  - `minecraft:ender_chest` and `minecraft:fletching_table` are not spectator targets.
  - A chest with a solid block on it is not a spectator target. The same rule blocks its lid for
    a player (`container-loot.md`, CTL-TRG-003).
  - A shulker box with a blocked lid is still a spectator target.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium. The ray of the frame target
on the three portal blocks has confidence low.

### CHR-SHOW-003: The conditions of the 3D crosshair

- **Inputs:** a frame in a world; the camera mode; the 3D crosshair entry.
- **Behavior:** the client draws the 3D crosshair when all these conditions are true:
  1. The 3D crosshair entry is enabled (CHR-SRC-003).
  2. The camera mode is first person.
  3. The HUD is not hidden.
- **Postconditions:**
  - The 3D crosshair does not read the HUD game mode or the frame target. In spectator mode, it
    also shows with a miss.
  - The crosshair and the 3D crosshair never show in the same frame.
  - While the 3D crosshair shows, no crosshair attack indicator shows.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

---

## 3. The crosshair

### CHR-POS-001: The sprite and the position

- **Inputs:** a frame that draws the crosshair (CHR-SHOW-001); `W` and `H`.
- **Behavior:**
  1. The HUD draws the GUI sprite `minecraft:hud/crosshair` into a sprite target of 15 × 15 GUI units.
  2. The left edge of the sprite target is `x = floor((W − 15) / 2)`.
  3. The top edge of the sprite target is `y = floor((H − 15) / 2)`.
- **Postconditions:**
  - The vanilla image is 15 × 15 pixels, grey with alpha, and has no sprite metadata.
  - Example: a GUI of 480 × 270 GUI units puts the crosshair at `(232, 127)`. Its last column
    is 246, and its last row is 141.
  - Example: a GUI of 481 × 271 GUI units puts the crosshair at `(233, 128)`.
  - A resource pack can replace the image. The sprite target stays 15 × 15 GUI units
    (`client-gui-sprite.md`, GSPR-DRAW-001).

Provenance: `source_suggested_black_box_confirmed` for the name and the size, from the client jar.
Kind: layout. Confidence: high.

### CHR-DRAW-001: The invert blend

- **Inputs:** each pixel of a sprite of this document, with the colour `S` of the sprite and the
  colour `B` under it. Each channel is a value from 0 to 1.
- **Behavior:**
  1. A pixel of the sprite with the alpha 0 does not change `B`.
  2. For each other pixel, the result in each of the channels red, green and blue is
     `S · (1 − B) + B · (1 − S)`.
  3. The alpha of the sprite pixel does not weight the result.
- **Postconditions:**
  - A white sprite pixel gives `1 − B`. The crosshair thus shows the inverted colour of the
    world under it. Over a grey of 0.5, the crosshair shows the same grey.
  - A black sprite pixel gives `B`, so it shows no change.
  - `B` is the result of all the draws before the sprite. A later sprite of this document
    inverts the result of an earlier sprite.
  - The crosshair, the background, the progress and the full sprite of the crosshair attack
    indicator use this blend.

Provenance: `source_suggested`. Kind: layout. Confidence: medium.

---

## 4. The crosshair attack indicator

### CHR-ATK-001: When the indicator shows

- **Inputs:** a frame; the option "Attack Indicator".
- **Behavior:** the HUD draws the crosshair attack indicator when all these conditions are true:
  1. The frame draws the crosshair (CHR-SHOW-001).
  2. The option "Attack Indicator" is "Crosshair".
- **Postconditions:**
  - The HUD draws the indicator after the crosshair, in the same frame.
  - With "OFF" and with "Hotbar", nothing shows under the crosshair.
  - In third person, in spectator mode without a spectator target, and while the 3D crosshair
    shows, no crosshair attack indicator shows.
  - CHR-ATK-002 and CHR-ATK-003 select what the indicator draws.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

### CHR-ATK-002: The full sprite

- **Inputs:** the charge `c`; the attack delay `D`; the frame target; the active item.
- **Behavior:** the indicator draws the GUI sprite `minecraft:hud/crosshair_attack_indicator_full`
  into a sprite target of 16 × 16 GUI units when all these conditions are true:
  1. The frame target is an entity target, and its entity is a living entity.
  2. The health of that entity is more than 0.
  3. `c = 1`.
  4. `D > 5`.
  5. The active item is not an attack range item, or the hit point is in the reach of that item.
     The hit point is in the reach when its distance from the eye of the local player is from
     `min − m` to `max + m`, both included. `min`, `max` and `m` are the values of `reach.md`,
     RCH-RNG-003. The client reads them from the component `minecraft:attack_range` of the item.
     `item-stack.md`, STK-SHP-064, states its wire form.
- **Postconditions:**
  - With no modifier of the attribute `attack_speed`, `D = 5`. Then the full sprite never shows,
    for example with an empty hand.
  - With a sword, the attack speed is 1.6 and `D = 12.5`. The full sprite shows from `t = 13`,
    while the crosshair is on a living entity.
  - When the conditions are true, the indicator draws only the full sprite (CHR-ATK-003).
- **Edge cases:** for step 5, the vanilla client uses the eye at the position of the last client
  tick. It does not use the position of the frame. An implementation can use either position.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium. The position of the eye in
step 5 is of the kind unspecified.

### CHR-ATK-003: The charge bar

- **Inputs:** the charge `c`; the result of CHR-ATK-002.
- **Behavior:**
  1. When CHR-ATK-002 draws the full sprite, the indicator draws nothing else.
  2. Else, when `c = 1`, the indicator draws nothing.
  3. Else, the indicator draws the GUI sprite
     `minecraft:hud/crosshair_attack_indicator_background` into a sprite target of 16 × 4 GUI units.
  4. Then it draws the GUI sprite `minecraft:hud/crosshair_attack_indicator_progress` into the same
     sprite target. Only the left `p = floor(c · 17)` columns of GUI units show. The client computes
     `c · 17` in `f32`.
- **Postconditions:**
  - `p` goes from 0 to 16. With `p = 0`, only the background shows.
  - The progress sprite does not stretch into `p` columns. The left `p` columns of the full
    sprite target of 16 × 4 GUI units show, and the other columns show the background only.
  - Example: with `D = 12.5`, `t = 6` gives `c = 0.48` and `p = 8`. `t = 12` gives `c = 0.96`
    and `p = 16`.
  - With `c = 1` and no living entity in the frame target, no indicator shows.

Provenance: `source_suggested_black_box_confirmed` for the names and the sizes, from the client
jar. Kind: layout. Confidence: medium.

### CHR-ATK-004: The position of the indicator

- **Inputs:** `W` and `H`.
- **Behavior:** the left edge of each sprite target of the indicator is `x = floor(W / 2) − 8`. The top
  edge is `y = floor(H / 2) + 9`.
- **Postconditions:**
  - The background, the progress and the full sprite have the same top left corner.
  - Example: a GUI of 480 × 270 GUI units puts the indicator at `(232, 144)`. Two empty rows of
    GUI units, 142 and 143, separate it from the crosshair.
  - Example: a GUI of 481 × 271 GUI units puts the indicator at `(232, 144)`. One empty row, 143,
    separates it from the crosshair. The left edge is one column left of the crosshair.
  - The indicator and the crosshair never overlap.

Provenance: `source_suggested`. Kind: layout. Confidence: medium.

---

## 5. The 3D crosshair

### CHR-3D-001: The shape of the 3D crosshair

- **Inputs:** a frame that draws the 3D crosshair (CHR-SHOW-003); the camera; the GUI scale `g`.
- **Behavior:**
  1. The origin of the 3D crosshair is 1 block in front of the camera, on the axis of the view.
     The origin is thus at the centre of the window.
  2. Three lines go from the origin along the directions east (`+x`), up (`+y`) and south
     (`+z`) of the world. Each line has the length `0.01 · g` blocks.
  3. The client first draws the three lines in the colour `FF000000`, with a width of 4 window
     pixels.
  4. Then it draws them again with a width of 2 window pixels, over the black lines. The colours
     are `FFFF0000` for east, `FF00FF00` for up and `FF7F7FFF` for south.
  5. The projection of the 3D crosshair has a vertical field of view of 70 degrees. Steps 2 and 3
     of `client-camera.md`, CCAM-FOV-005, change this value. The FOV option and the zoom modifier
     do not change it.
- **Postconditions:**
  - The lines turn with the camera so that each line keeps its direction in the world.
  - The length on the window increases with the GUI scale. The FOV option does not change it.
  - The width of a line is in window pixels. The GUI scale does not change it.
  - The world does not hide the 3D crosshair. Whether the hand of the first person view hides a
    part of it is unspecified.

Provenance: `source_suggested`. Kind: layout. Confidence: medium. The overlap with the hand is of
the kind unspecified.

---

## 6. The order of the draw

### CHR-ORD-001: The crosshair among the parts of the HUD

- **Inputs:** a frame that draws the crosshair or the 3D crosshair.
- **Behavior:** the client draws these parts in this order. A later part covers an earlier part
  where they overlap.
  1. The world, the hand of the first person view and the overlays of the view after the hand,
     for example the fire overlay.
  2. The 3D crosshair.
  3. The camera overlays of the HUD, in this order:
     1. the vignette;
     2. the spyglass overlay, or the overlay of a worn item such as a carved pumpkin;
     3. the powder snow overlay;
     4. the portal overlay or the nausea overlay.
  4. The crosshair, then the crosshair attack indicator.
  5. The hotbar and the parts around it, for example the hearts, the food bar and the experience
     bar. Then the icons of the effects and the boss bars.
  6. The other parts of the HUD, in this order: the sleep overlay, the scoreboard sidebar, the
     action bar text, the title, the chat, the player list and the subtitles.
  7. The open screen, the toasts and the debug screen.
- **Postconditions:**
  - The invert blend of the crosshair applies to the result of items 1 to 3. Thus the crosshair
    inverts the vignette and a camera overlay.
  - A title at the centre of the GUI covers the crosshair with its normal colours.
  - The camera overlays draw over the 3D crosshair.

Provenance: `source_suggested`. Kind: layout. Confidence: medium.

---

## 7. Known vanilla quirks

None.

---

## 8. Intentional deviations

None.

---

## 9. Unresolved

None.
