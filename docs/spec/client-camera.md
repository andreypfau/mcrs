# Camera of the client: behavioural specification

| Field | Value |
|-------|-------|
| Version | see `assets/minecraft/version.json` |

This document states how the client places the camera in each frame and how the client
calculates the field of view. It also states the camera modes, the key that cycles them, and what
each mode changes.

## 0. Conventions

### 0.1 Terms

- **Tick**, **frame**, **partial tick** (`pt`), **yaw**, **pitch**, **facing vector**,
  **linear interpolation** (`lerp`), **current value**, **previous value** and **eye height**:
  as `client-entities.md`, section 0.1, defines them.
- **Local player**: the player entity that the client controls.
- **Camera**: the point of view from which the client draws the world in a frame. The camera
  has a position, a yaw, a pitch and a field of view.
- **Camera tick**: the part of a client tick that updates the eye filter (CCAM-EYE-001) and the
  zoom filter (CCAM-FOV-004).
- **Camera entity**: the entity that the camera follows. It is the local player. In spectator
  mode, when the local player spectates another entity, it is that entity.
- **Camera mode**: one of three values: **first person**, **third person back** and **third
  person front**. **Third person** means third person back or third person front.
- **First person**: the camera mode where the camera is at the eye of the camera entity.
- **Third person back**: the camera mode where the camera is behind the camera entity. It looks
  in the direction in which the camera entity looks.
- **Third person front**: the camera mode where the camera is in front of the camera entity. It
  looks at the camera entity.
- **Perspective key**: the key that is bound to the key binding `key.togglePerspective`.
- **Visual shape**: the shape of a block state that the camera ray of CCAM-POSE-004 tests.
- **Field of view** (`F`): the vertical angle of the view, in degrees, from the bottom edge to
  the top edge of the image.
- **FOV option** (`O`): the field of view that the user selects, in degrees.
- **Effect scale** (`k`): the option that scales the changes of the field of view that the
  state of the player causes. `k` is in the range `[0, 1]`.
- **Zoom modifier** (`m`): a factor that multiplies the FOV option. The client filters the zoom
  modifier in each tick.
- **Target modifier** (`m*`): the value toward which the zoom filter moves the zoom modifier.
- **Attribute value**: the value of an attribute of the local player, from its base value and
  its modifiers (CCAM-FOV-002).
- **Walking speed** (`w`): the value `walking speed` of the last packet
  `minecraft:player_abilities`. The value is `0.1` before the first packet.
- **Flying**: the value `flying` of the abilities of the local player. The packet
  `minecraft:player_abilities` sets it, and the input of the player changes it.
- **Use ticks** (`u`): the number of ticks since the local player started to use the item in
  its hand. `u` is 0 when the player uses no item.
- `f32` is a 32-bit IEEE 754 value. `f64` is a 64-bit IEEE 754 value.

### 0.2 Provenance and confidence

The labels of `registry.md`, section 0.3, apply. The kinds of rule are those of `README.md`,
section "Semantics, not accidents". No artefact of the game confirms a rule of this document
yet. Each rule with the label `source_suggested` therefore has an experiment.

### 0.3 ID prefixes

| Prefix | Subject |
|--------|---------|
| `CCAM-TIME` | the order of the camera tick and of the frame |
| `CCAM-EYE` | the eye height that the camera uses |
| `CCAM-POSE` | the position and the orientation of the camera |
| `CCAM-FOV` | the field of view |
| `CCAM-PROJ` | the projection |
| `CCAM-OPT` | the options |
| `CCAM-VIEW` | the camera mode, the key that cycles it, and what each mode changes |
| `CCAM-LATER` | behaviour that a later release adds |
| `CCAM-DEV` | intentional deviations |

## 1. Order

### CCAM-TIME-001: Camera tick

- **Inputs:** a client tick.
- **Behavior:**
  1. The camera tick runs one time in each client tick.
  2. The camera tick runs before the tick of the local player and before the ticks of the other
     client entities.
  3. The camera tick updates the eye filter (CCAM-EYE-001), then the zoom filter
     (CCAM-FOV-004).
- **Postconditions:** the camera tick reads the state of the local player at the end of the
  previous tick. A change of the state of the player therefore changes the target modifier one
  tick later.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium. Experiment: start to sprint
in a frame that is just after a tick. Record frames at 240 Hz. The field of view starts to
change at the second tick after the input, not at the first tick.

### CCAM-TIME-002: Camera in a frame

- **Inputs:** a frame; `pt` of CENTS-TIME-001.
- **Behavior:**
  1. The client applies the look input of the frame to the local player (CCAM-POSE-002) before
     it places the camera.
  2. The client places the camera (CCAM-POSE-001 to CCAM-POSE-004). CCAM-POSE-004, step 4,
     states which field of view the placement reads in third person.
  3. The client calculates the field of view (CCAM-FOV-005).
  4. The client calculates the projection (CCAM-PROJ-001).
- **Postconditions:** the frame uses one camera position, one orientation and one field of view
  for all the world content that it draws.

Provenance: `source_suggested`. Kind: semantic. Confidence: high.

---

## 2. Eye height

### CCAM-EYE-001: Eye filter

- **Inputs:** the eye height `e` of the local player for its current pose; the eye filter value
  `h` and its previous value `h'`, both `f32`.
- **Behavior:** in each camera tick:
  1. `h' = h`.
  2. `h = h + (e − h) · 0.5`.
- **Postconditions:** a change of the pose moves the camera to the new eye height over a few
  ticks. Half of the remaining distance goes in each tick.

The eye heights of a player, with the scale `s` of the attribute `minecraft:scale`, are:

| Pose | Eye height |
|------|------------|
| `standing` | `1.62 · s` |
| `crouching` | `1.27 · s` |
| `swimming`, `fall_flying`, `spin_attack` | `0.4 · s` |
| `sleeping` | `0.2` |
| `dying` | `1.62` |

A pose that the table does not show uses the value of `standing`. The pose names are the values
of the entity data type `pose`.

Provenance: `source_suggested`. Kind: semantic. Confidence: high. Experiment: press the sneak key
and record frames at 240 Hz. The camera moves down by `0.175`, `0.0875`, `0.04375` blocks in the
first three ticks.
 A client that has only the pose `standing` uses the eye height `1.62`.

### CCAM-EYE-002: Start value of the eye filter

- **Inputs:** the first camera tick after the client gets a local player.
- **Behavior:**
  1. Before that tick, `h` and `h'` are equal to the eye height of the local player. The first
     camera tick or the first frame that has the local player sets them, whichever comes
     first.
  2. The filters do not start again while the client keeps the same local player, also after
     a respawn or a change of dimension.
  3. The zoom filter of CCAM-FOV-004 starts the same way, with the value of its target.
- **Postconditions:** the camera is at the eye in the first frame of a world. The filters
  reach a new eye height or a new target within a few ticks, so a new start gives no visible
  change.

Provenance: `design`. Kind: deviation (CCAM-DEV-001). Confidence: high.

---

## 3. Position and orientation

### CCAM-POSE-001: Camera position

- **Inputs:** the current position `P` and the previous position `P'` of the local player, as
  `f64`; the eye filter values `h` and `h'`; `pt`.
- **Behavior:**
  1. The frame position of the player is `Q = lerp(pt, P', P)`, for each axis, in `f64`.
  2. The camera position is `Q + (0, lerp(pt, h', h), 0)`.
- **Postconditions:** the camera moves smoothly between two ticks. The frame position `Q` is also
  the position at which the client draws the local player and all content that the client
  attaches to the local player in that frame.

The previous position is the position at the start of the last tick of the local player.

Provenance: `source_suggested`. Kind: semantic. Confidence: high. Experiment: fly forward at a
constant speed and record frames at 240 Hz. The camera position changes in each frame, and the
change between two frames is constant.

### CCAM-POSE-002: Camera orientation

- **Inputs:** the current yaw `y` and pitch `p` of the local player, the previous yaw `y'` and
  pitch `p'`; `pt`.
- **Behavior:**
  1. The look input of a frame adds the same change to the current value and to the previous
     value of the yaw, and the same change to both values of the pitch.
  2. At the start of each tick of the local player, `y' = y` and `p' = p`.
  3. The camera yaw is `lerp(pt, y', y)`. The camera pitch is `lerp(pt, p', p)`. No wrap occurs.
     A client that keeps the yaw in `[−180, 180)` interpolates the yaw along the shorter arc
     from `y'` to `y`. The result is the same when the change of the yaw in one tick is less
     than `180°`.
  4. The view direction of the camera is the facing vector of the camera yaw and the camera
     pitch.
  5. The up direction of the camera is the facing vector of the camera yaw and the pitch
     `camera pitch − 90`.
  6. The pose of the camera has no roll. The hurt tilt and the view bob are not part of the
     pose. The client applies them after the projection (CCAM-LATER-003). They tilt the image,
     and they do not change the view direction, the up direction or the camera position that
     this rule and CCAM-POSE-003 state.
- **Postconditions:** a look input changes the view in the same frame. Only a change of the yaw
  or the pitch that a tick makes, for example a teleport with rotation, is interpolated.

Provenance: `source_suggested`. Kind: semantic. Confidence: high. Experiment: turn the mouse
between two ticks. The view turns in the frame of the input.

### CCAM-POSE-003: Third person placement

- **Observer:** a player: the view in third person back and in third person front.
- **Inputs:** the camera mode; the camera entity; the camera position and the camera yaw and
  pitch that CCAM-POSE-001 and CCAM-POSE-002 give; the camera distance `D` (CCAM-POSE-004).
- **Behavior:** in first person, the camera is the placement of CCAM-POSE-001 and CCAM-POSE-002.
  In third person, the client does these steps:
  1. Place the camera as CCAM-POSE-001 and CCAM-POSE-002 state. The camera entity takes the place
     of the local player. The eye height of an entity that is not a player is its own eye height.
  2. In third person front, set the camera yaw to the yaw of step 1 plus 180. Set the camera
     pitch to the negative of the pitch of step 1.
  3. Calculate the view direction and the up direction from the camera yaw and the camera
     pitch (CCAM-POSE-002, steps 4 to 6).
  4. Calculate `D` (CCAM-POSE-004).
  5. Move the camera position a distance `D` against the view direction.
- **Postconditions:**
  - In third person back, the camera is behind the camera entity and looks in the direction
    that the camera entity looks.
  - In third person front, the camera is in front of the camera entity and looks at it.
  - The client calculates `D` in each frame. The distance does not change smoothly.
  - The sleeping placement of CCAM-LATER-002 does not apply in third person.
  - The camera medium (CFOG-TYPE-001) and the fog of the frame read the camera position of
    step 5.

Provenance: `source_suggested`. Kind: semantic. Confidence: high. Experiment: stand in an open
area with the default camera distance, the yaw 0 and the pitch 0. Select third person back. The
camera is 4 blocks behind the eye at the same height. Select third person front. The camera is 4
blocks in front of the eye and the view shows the face of the player.

### CCAM-POSE-004: Camera distance

- **Observer:** a player: the distance between the camera and the camera entity, and the place
  where a block stops the camera.
- **Inputs:** the camera position `C` and the view direction `v` of CCAM-POSE-003, step 3; `F`
  (step 4); the camera entity and the entity that it rides; the attribute values of `minecraft:scale` and
  `minecraft:camera_distance`; the FOV option `O`; the width and the height of the image; the
  blocks of the world.
- **Behavior:** in `f32` for `D`, and in `f64` for positions:
  1. Let `s` and `a` be the attribute values of `minecraft:scale` and `minecraft:camera_distance`
     of the camera entity. When the camera entity is not a living entity, `s = 1` and `a = 4`.
  2. When the camera entity rides a living entity, let `s₂` and `a₂` be the same two values of
     that living entity. Else `s₂ = s` and `a₂ = a`.
  3. `D = max(s · a, s₂ · a₂)`.
  4. Let `G = max(F, O)`, in degrees. `F` is the field of view of this frame (CCAM-FOV-005).
     The client calculates `F` before the placement. The camera medium of CCAM-FOV-005, step 3,
     is then the camera medium of the previous frame. It is air in the first frame.
  5. Let `A` be the width of the image divided by its height. Let `h = 0.05 · tan(G / 2)` and
     `w = h · A`. Let `j = max(0.1, √(0.05² + h² + w²))`.
  6. For each of the eight triples `(x, y, z)` with each value `−1` or `1`, make a ray. The ray
     starts at the point `S = C + j · (x, y, z)`. It ends at `S − D · v`, with the current `D`.
  7. Test the ray against the visual shapes of the blocks. Fluids do not stop the ray. When the
     ray hits at the distance `r` from `S` and `r < D`, set `D = r`.
  8. Do steps 6 and 7 for each triple. The final `D` is the same in each order of the triples.
- **Visual shapes:** the visual shape of a block state is its collision shape, with these
  exceptions:

| Blocks | Visual shape |
|--------|--------------|
| `glass`, `tinted_glass`, each block whose id ends in `stained_glass` or in `copper_grate` | empty |
| `glass_pane`, `iron_bars`, each block whose id ends in `stained_glass_pane` or in `copper_bars` | empty |
| `powder_snow` | empty |
| `mud`, `soul_sand` | the full block |
| `snow`, and each block whose id ends in `_fence` | the outline shape (CBK-TGT-005) |

- **Postconditions:**
  - `D` is in `[0, max(s · a, s₂ · a₂)]`. `r` is measured from `S`, not from `C`.
  - Let the view direction be along an axis. Let a wall face be perpendicular to it, `L` blocks
    behind `C`. Then `D = L − j`.
  - Let `F` be at most `O`. At `O = 70` and an image that is not wider than 16:9, `j = 0.1`. The
    camera then stops 0.1 blocks from the wall face.
  - A ray that starts inside a visual shape gives `r` of at most 1/1000 of its length. The camera
    then stays at the eye. This occurs when a visual shape is in the cube of half-width `j` around
    the eye.
  - Glass, a glass pane, iron bars and powder snow do not stop the camera. A block of ice and a
    leaf block stop it.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium. Experiment: use the default options and an image of 16:9. Stand with
the back to a flat stone wall, with the eye 2 blocks from the wall face. Look along an axis away
from the wall. Select third person back. A capture of the camera position shows the camera 0.1
blocks from the wall face. Replace the wall with glass. The camera goes 4 blocks back, through
the glass.

---

## 4. Field of view

### CCAM-FOV-001: Target modifier

- **Inputs:** flying; the attribute value `v` of `minecraft:movement_speed`; the walking speed
  `w`; the item that the local player uses and the use ticks `u`; the camera mode; the effect
  scale `k`.
- **Behavior:** in `f32`:
  1. Let `a = 1`.
  2. If the local player is flying, `a = a · 1.1`.
  3. If `w` is not 0, `a = a · (v / w + 1) / 2`.
  4. If the local player uses the item `minecraft:bow`, let `t = min(u / 20, 1)`. Then
     `a = a · (1 − t² · 0.15)`.
  5. Else, if the local player uses the item `minecraft:spyglass` and the camera mode is first
     person, `m* = 0.1`. Step 6 does not occur.
  6. `m* = lerp(k, 1, a)`.
- **Postconditions:** with `k = 0`, only the spyglass changes the target modifier.

Provenance: `source_suggested`. Kind: semantic. Confidence: high. Experiment: set the effect
scale to 100 %. Fly in creative mode with no sprint. The field of view settles at `1.1 · O`.
Then sprint. The field of view settles at `1.265 · O`.

### CCAM-FOV-002: Attribute value

- **Inputs:** the base value `b` of an attribute; its modifiers, each with an amount and an
  operation; the range `[lo, hi]` of the attribute.
- **Behavior:** the attribute value is the result of ATR-VAL-001 to ATR-VAL-003 of
  `attributes.md`, in `f64`. ATR-VAL-002 gives the order of the modifiers in one operation.

For `minecraft:movement_speed` of a player:

- The base value is `0.1`, as `f32` and then widened to `f64`, before the packet
  `minecraft:update_attributes` gives a value.
- The range is `[0, 1024]`.
- While the local player sprints, the client adds a modifier with the id
  `minecraft:sprinting`, the amount `0.3` (as `f32`, widened to `f64`) and the operation
  `add_multiplied_total`. The client removes it when the player stops to sprint.
- The client narrows the attribute value to `f32` before step 3 of CCAM-FOV-001.

Provenance: that of the ATR-VAL rules for the value. `source_suggested` for the values of the player.
Kind: semantic. Confidence: high. Experiment: give the player the effect `minecraft:speed` with
the amplifier 0, stand still and do not fly, with the effect scale at 100 %. The field of view settles at
`1.1 · O` (`v = 0.12`).
 A client that has no attribute data uses the base value and the sprint modifier.

### CCAM-FOV-003: Camera entity that is not a player

- **Inputs:** a camera that follows an entity that is not a player, for example in spectator
  mode.
- **Behavior:** `m* = 1`.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

### CCAM-FOV-004: Zoom filter

- **Inputs:** the target modifier `m*` of the camera tick; the zoom modifier `m` and its previous
  value `m'`, both `f32`.
- **Behavior:** in each camera tick:
  1. `m' = m`.
  2. `m = m + (m* − m) · 0.5`.
  3. `m = clamp(m, 0.1, 1.5)`.
- **Postconditions:** the zoom modifier is in `[0.1, 1.5]` after each camera tick. Half of the
  remaining distance to the target goes in each tick.

Provenance: `source_suggested`. Kind: semantic. Confidence: high. Experiment: as CCAM-FOV-001.
Record frames at 240 Hz. Count the ticks until the field of view settles.

The start value of `m` and `m'` is the target modifier of the first camera tick
(CCAM-DEV-001). Provenance: `design`.

### CCAM-FOV-005: Field of view of a frame

- **Inputs:** the FOV option `O`; `m` and `m'`; `pt`; the effect scale `k`; the dying state and
  the death time `d` of the local player (CENTS-DEATH-002); the camera medium of the previous
  frame (`client-fog.md`, CFOG-TYPE-001).
- **Behavior:** in `f32`:
  1. `F = O · lerp(pt, m', m)`.
  2. If the camera entity is dying, let `t = min(d + pt, 20)` and
     `Z = (1 − 500 / (t + 500)) · 2 + 1`. Then `F = F / lerp(k, 1, Z)`.
  3. If the camera medium of the previous frame is water or lava, `F = F · lerp(k, 1, 6/7)`.
- **Postconditions:** `F` is the vertical field of view of the projection (CCAM-PROJ-001). With
  `k = 0`, steps 2 and 3 change nothing.

`client-fog.md`, CFOG-TYPE-001, states the test of the camera medium. The client runs the test
after it calculates `F` in the same frame. Step 3 therefore reads the result of the test in the
previous frame. The medium is air in the first frame of a world. A frame in which the camera
enters or leaves a fluid gets the field of view of the old medium. The next frame gets the new
one. Its near plane uses `O`, not `F`. A cell of powder snow stops the test with the medium
powder snow, and step 3 then does not apply.

Provenance: `source_suggested`. Kind: semantic. Confidence: high. The delay of the medium is
`source_suggested` with confidence medium. Experiment: with `O = 70` and `k = 1`, die. The field
of view goes down to about `65` in 20 ticks. With `k = 0.5`, it goes down to about `67.4`. Swim
with the camera under water. The field of view is `60` with `k = 1`. Record frames at 240 Hz and
dive through the surface of the water with the camera. The field of view changes one frame after
the fog.

---

## 5. Projection

### CCAM-PROJ-001: Projection

- **Inputs:** `F`; the width and the height of the image in pixels; the render distance `r` in
  chunks that the client uses; the cloud range `c` in chunks.
- **Behavior:**
  1. The projection is a perspective projection with the vertical field of view `F`.
  2. The aspect ratio is the width divided by the height.
  3. The near plane is at `0.05` blocks from the camera.
  4. The far plane is at `max(64 · r, 16 · c)` blocks or farther. The cloud range `c` is an
     option of the client, from `2` to `128` chunks. The default is `128`.
  5. A client that draws no clouds can use the far plane `64 · r`.
- **Postconditions:** world content at `0.05` blocks or more from the camera, and inside the
  far plane, is not clipped.

Provenance: `source_suggested` for items 1 to 3. `design` for item 4: a client with a reversed
or infinite depth range can put the far plane farther. Kind: semantic. Confidence: high.
Experiment: stand with the eye `0.1` blocks from a wall and look at the wall. The wall is not
clipped.

---

## 6. Options

### CCAM-OPT-001: FOV option

- **Inputs:** the options of the user.
- **Behavior:**
  1. `O` is an integer in `[30, 110]`. The default is `70`.
  2. `k` is a number in `[0, 1]`. The default is `1`.
  3. The options file stores the line `fov:<x>` with `x = (O − 70) / 40` as a decimal number. A
     reader sets `O = trunc(x · 40 + 70)`.
  4. The options file stores the line `fovEffectScale:<k>`.
  5. The caption of the slider of the effect scale shows `k` as a percentage, and its handle is
     at the position `√k`. A position `q` of the slider sets `k = q²` (`client-menu.md`,
     MENU-VAL-002).
- **Postconditions:** the defaults give `m* = 1.1` for a player that flies and does not sprint.

Provenance: `source_suggested`. Kind: client agreement for items 3 and 4, semantic for the
other items. Confidence: high. Experiment: set the field of view to 90 in the options screen,
close the game, and read `options.txt`. The line is `fov:0.5`.

---

## 7. Camera mode

### CCAM-VIEW-001: The perspective key

- **Observer:** a player: the view after a press of the key.
- **Inputs:** a press of the perspective key; the open screen; the camera mode.
- **Behavior:**
  1. The default key of `key.togglePerspective` is F5. A player can bind another key in the
     screen "Key Binds", which is out of scope.
  2. The camera mode is first person when the client starts.
  3. The order of the camera modes is: first person, third person back, third person front. The
     order then starts again at first person.
  4. A press of the perspective key counts as one step. A repeat event of the operating system
     for a key that stays down also counts as one press.
  5. A press while a screen is open counts as nothing. A screen is, for example, the chat
     screen, the pause menu, the inventory and the death screen.
  6. When a screen opens, the client discards each counted press that it has not applied.
  7. In each client tick, before the camera tick (CCAM-TIME-001), the client applies the counted
     presses. Each press moves the camera mode one step in the order of step 3.
- **Postconditions:**
  - A frame shows the new camera mode only after the tick of step 7. Two presses that the client
    applies in one tick move the camera mode two steps.
  - These events do not change the camera mode:
    - a respawn and a change of dimension;
    - a change of game mode;
    - the start and the end of the spectate of an entity;
    - a disconnect and a new connection.
  - No packet of the server changes the camera mode.
  - The client does not write the camera mode to the options file. Each start of the client
    begins in first person.

Provenance: `source_suggested`. Kind: semantic. Confidence: high. Experiment: join a world. Press
F5 three times and record the view after each press. The view shows third person back, third
person front and first person. Open the chat screen, press F5, and close the chat screen. The
camera mode does not change. Press F5 once in the world and respawn. The camera mode stays. Leave
the world, join the world again, and the camera mode stays. Stop the client and read
`options.txt`. The file has no line for the camera mode. Start the client and join a world. The
view is first person.

### CCAM-VIEW-002: What the camera mode changes

- **Observer:** a player: the image of the world.
- **Inputs:** the camera mode; the camera entity; the local player; the game mode; the state of
  the HUD (`client-health-hud.md`, section 0.1).
- **Behavior:**
  1. The camera entity draws in the world in third person. In first person, it draws only when
     it is a living entity that sleeps.
  2. The local player draws in the world only when it is the camera entity, in the cases of step
     1. When the camera entity is another entity, the local player does not draw in any camera
     mode.
  3. A model that draws follows `client-entity-render.md` and, for a player,
     `client-player-render.md`. CEREN-VIS-001 applies with the local player as the entity and as
     the viewer. Thus a local player that is invisible and not a spectator shows no model.
  4. The camera entity shows no name tag in any camera mode (CEREN-NAME-001, condition 4, and
     CEREN-NAME-003, item 3).
  5. These parts draw in first person only. No part draws in third person:
     - the hand and the item in the hand of the local player;
     - the fire overlay and the water overlay of the view;
     - the spyglass overlay and the overlay of a worn item, for example a carved pumpkin
       (`client-crosshair.md`, CHR-ORD-001, item 3);
     - the crosshair and the 3D crosshair (`client-crosshair.md`, CHR-SHOW-001 and
       CHR-SHOW-003);
     - the zoom of the spyglass (CCAM-FOV-001, step 5);
     - the spyglass rule of the text of a sign (`client-sign-text.md`).
  6. The hand draws only when the HUD is not hidden, the camera entity does not sleep, and the
     game mode is not spectator. The fire overlay and the water overlay draw only when the
     camera entity does not sleep and the game mode is not spectator.
- **Postconditions:**
  - In spectator mode with a spectated entity, third person shows the model of the spectated
    entity, and the local player does not draw.

These subjects have a first person case, and they are out of scope: the turn speed of the
spyglass, the start of a fishing line, and the hold point of a lead. The post effect of the
spectator view of a creeper, a spider or an enderman is also out of scope.

Provenance: `source_suggested`. Kind: semantic. Confidence: high for steps 1, 2 and 5, medium for
steps 3 and 6. Experiment: join a world and press F5. The model of the local player shows, and
no name tag shows. Hold an item. The hand of the first person view does not show. Lie in a bed in
first person. The model shows in the bed. Spectate a second player in first person and in third
person. The second player draws only in third person, and the local player never draws.

### CCAM-VIEW-003: Aim and movement

- **Observer:** a player: the target of an attack and of a use, and the move of the local player.
- **Inputs:** the camera mode; the input of the player.
- **Behavior:**
  1. The ray of the frame target, and of an attack or a use, starts at the eye of the camera
     entity. It goes along the view direction of the camera entity (CBK-TGT-001 to CBK-TGT-003 of
     `client-block-breaking.md`). The camera position of third person does not change it.
  2. The movement keys move the local player relative to its own yaw, as in first person. In
     third person front, the key "forward" moves the local player toward the camera.
  3. A mouse motion changes the yaw and the pitch of the local player as CTRL-TURN-002 of
     `client-controls.md` states. The camera mode does not invert it.
  4. The packets that the client sends do not depend on the camera mode.
- **Postconditions:**
  - In third person, the point at the centre of the image does not need to be the target.
    The crosshair does not show to help the player (CCAM-VIEW-002, step 5).

Provenance: `source_suggested`. Kind: semantic. Confidence: high. Experiment: in third person
front, stand 2 blocks from a stone block, and look at it. The camera is between the player and
the block. Press the attack key. The client sends the packet that starts the break of that block.
Press the key "forward". The player moves toward the camera.

---

## 8. Later behaviour

### CCAM-LATER-002: Other placements

- A sleeping player in first person: the camera yaw is the yaw of the bed direction minus 180,
  the pitch is 0, and the camera moves `0.15` blocks up along its up direction. A bed with no
  direction gives the yaw 0.
- A passenger of a minecart that interpolates its own movement: the camera follows the
  interpolated position of the minecart plus the seat offset and the eye filter value.

Provenance: `source_suggested`. Kind: semantic. Confidence: low.

### CCAM-LATER-003: Hurt tilt and view bob

- **Observer:** a player: the tilt of the image when the camera entity takes damage or dies, and
  the sway of the image when the local player walks.
- **Inputs:** the camera entity; `pt`; the hurt time `h` (CENTS-HURT-001); the hurt duration `u`;
  the hurt direction `a` in degrees; the death time `d` (CENTS-DEATH-002); the damage tilt option
  `T`; the view bobbing option; the walk distance `W` of the local player, interpolated backwards
  from the walk distance of the player; the bob amount `b` of the local player, interpolated.
- **Behavior:** the client builds one view transform from the steps below, in this order, and
  multiplies the projection (CCAM-PROJ-001) on the right by it. The world and the hand use the
  same transform. Each rotation is about an axis of the view space, in degrees.
  1. When the camera entity is a living entity and is dying, roll by
     `40 − 8000 / (min(d + pt, 20) + 200)`.
  2. When the camera entity is a living entity and `s = h − pt` is not less than 0: let
     `e = sin(π · (s / u)⁴)`. Turn by `−a` about the vertical axis. Roll by `−14 · e · T`. Turn
     by `a` about the vertical axis.
  3. When the view bobbing option is on and the camera entity is a player: translate the view by
     `(0.5 · b · sin(π · W), −|b · cos(π · W)|, 0)`. Roll by `3 · b · sin(π · W)`. Pitch by
     `5 · |b · cos(π · W − 0.2)|`.
- **Postconditions:** the camera position, the view direction and the up direction of
  CCAM-POSE-002 do not change. The tilt of step 2 is 0 when `h = 0` and `pt = 0`, and it ends at
  the end of the hurt time. The tilt of step 1 does not depend on the option `T`.

Provenance: `source_suggested`. Kind: semantic. Confidence: low. Experiment: with `T = 1`, take a
hit from a side. The image rolls and returns within `u` ticks. Die. The image rolls by up to
about `3.6` degrees in 20 ticks. Turn the option View Bobbing on and walk. The image sways with the steps.

---

## 9. Intentional deviations

### CCAM-DEV-001: Settled start values

- **Rule:** CCAM-EYE-002, CCAM-FOV-004.
- **Reference:** the eye filter and the zoom filter start at 0 when the game starts, and they
  keep their values from one world to the next. In the first world, the camera rises from the
  feet to the eye, and the view opens from the minimum zoom, over the first ticks.
- **Visible to the client:** yes, in the first ticks of the first world only.
- **Test:** none.

---

## 10. Unresolved

1. CCAM-FOV-001: the bow use ticks of the reference count from the start of the use on the
   client. This document does not state how a use that the server cancels resets `u`.
2. CCAM-LATER-003: no specification states the hurt duration `u`, the hurt direction `a`, the
   walk distance `W` and the bob amount `b`, or the signs of the roll and of the turn in the
   view space. An experiment with a recorded image decides the signs.
