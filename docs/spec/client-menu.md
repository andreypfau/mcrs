# Pause and options menus of the client: behavioural specification

| Field | Value |
|-------|-------|
| Protocol version | `1073742169` |
| Packets | CONFIGURATION, serverbound: `client_information` 0. PLAY, serverbound: `chunk_batch_received` 11, `client_information` 14. PLAY, clientbound: `chunk_batch_finished` 11, `chunk_batch_start` 12, `forget_level_chunk` 38, `level_chunk_with_light` 46, `login` 50, `set_chunk_cache_center` 96, `set_chunk_cache_radius` 97, `set_simulation_distance` 113 |

Source of these values: `assets/minecraft/version.json`, and `assets/mcrs/reports/packets.json`
for the packet ids.

This document states the pause screen and the options screens of the vanilla client. It
states each option (section 4), except Sensitivity (`client-controls.md`,
CTRL-VAL-001), and the packets that Render Distance and
Simulation Distance cause. It uses the terms of `client-widget.md` and `client-list.md` and cites
their rules for each widget, layout and background. The document does not prescribe an
architecture.

## 0. Conventions

### 0.1 Terms

- The terms of `client-widget.md`, section 0.1, apply with their words: **GUI unit**, **W**,
  **H**, **in a world**, **screen**, **parent screen**, **in-game screen**, **widget**,
  **bounds**, **visible**, **active**, **hovered**, **focused**, **activation**, **activation
  key**, **click sound**, **focus navigation**, **tooltip of a widget**, **last input device**,
  **tab order group**, **caption**, **change mode**, **layout element**, **layout**, **cell**,
  **padding**, **alignment** and **gap**.
- The terms of `client-list.md`, section 0.1, apply with their words: **list**, **row**,
  **option list**, **section label row**, **widget list** and **Ctrl**.
- **Option**: one value of the options of the user, for example the field of view. A widget of
  an options screen shows one option and changes it.
- **Options file**: the file in which the client keeps the options between two starts. It is in
  the game directory, the same directory that holds the saves folder (`client-world-screens.md`,
  WORLD-DIR-004, step 1). Its form is out of scope.
- **Stop of the client**: the end of the client on a request of the player. The player closes
  the window, or activates "Quit Game" on the title screen (`client-title-screen.md`,
  TITLE-QUIT-001). A crash and a kill of the process are not a stop of the client.
- **Options screen**: the screen with the title "Options" (section 2).
- **Option sub-screen**: a screen that the options screen or an option sub-screen opens, and
  that shows an option list (section 3). For example, "Mouse Settings" opens from "Controls"
  (`client-controls.md`, CTRL-MOUSE-001).
- **Pending value**: a value of an option slider that waits and is not stored yet
  (`client-widget.md`, WID-SLD-007, step 2).
- **Stored options**: the value that each option stores. A pending value is not in the stored
  options. A **change of the stored options** changes one of these values. A store of the value
  that an option already has is not a change.
- **Local world**: a world that the client runs in its own process. A singleplayer world is a
  local world, also when it is open to LAN. A world on a server that the client does not run is
  not a local world.
- **Window pixels** (`pw`, `ph`): the width and the height of the framebuffer of the window, in
  pixels. On a display with a pixel density above 1, they are larger than the window size in
  points.
- **GUI scale** (`s`): the number of window pixels in one GUI unit. It is an integer ≥ 1
  (MENU-SCALE-001).
- **Host**: the player whose client runs a local world.
- **Debug modifier**: the key binding `key.debug.modifier`, "Debug Modifier Key". Its default is
  F3.
- **Debug screen**: the text over the world that the key binding `key.debug.overlay`, "Toggle
  Overlay", shows and hides. Its default key is F3, the same key as the debug modifier.
- **Pause screen with no menu**: the screen with the title "Game Paused" that the debug modifier
  and Escape open together (MENU-PAUSE-007). "Pause screen" alone is the pause screen with its
  menu.
- **Server view distance** (`V`): the largest view distance that a server gives to a player, in
  columns (MENU-DIST-004).
- **Render distance of the client** (`r`): the radius in columns in which the client draws the
  world (MENU-DIST-001).
- The terms of `client-chat.md`, section 0.1, apply with their words: **paused** and **screen
  that pauses**. A **pause** is the time in which the game is paused (MENU-PAUSE-009).
- **Game tick**: a server tick that runs the steps of `block-simulation.md`, SIM-TICK-001,
  step 2. A server tick that handles only the connections is not a game tick.
- **World tick**: the part of a client tick that changes the world of the client: the time, the
  weather, the entities, the block entities, the particles and the timers of the HUD
  (MENU-PAUSE-012). The other part of a client tick runs the screens.

### 0.2 Provenance, confidence and observer

The labels of `registry.md`, section 0.3, apply. The kinds of rule are those of `README.md`,
section "Semantics, not accidents". The language keys and their English texts are in
`assets/minecraft/lang/en_us.json` of the client jar. The sprites are in
`assets/minecraft/textures/gui/sprites/` of the client jar. The choice of a key or a sprite for
a widget comes from the reference. No experiment ran.

The observer of each rule is a player in normal play who sees the screen, unless the rule names
another observer.

### 0.3 Arithmetic

The arithmetic of `client-widget.md`, section 0.3, applies: `a / b`, `a % b`, `trunc`, `floor`,
`round`, `clamp`, `lerp` and the even split. `ceil(v)` rounds the real `v` up. `sign(v)` is −1,
0 or 1.

Each example uses W = 427 and H = 240, with the window of 854 × 480 pixels and the GUI scale 2.

### 0.4 ID prefixes

| Prefix | Subject |
|--------|---------|
| `MENU-PAUSE` | the pause screen |
| `MENU-OPT` | the options screen |
| `MENU-SUB` | the common rules of an option sub-screen |
| `MENU-VID` | the "Video Settings" screen |
| `MENU-ACC` | the "Accessibility Settings" screen |
| `MENU-VAL` | the options: widget, values, caption, tooltip and effect |
| `MENU-DIST` | the effect of Render Distance and Simulation Distance: the client, the packets and the server |
| `MENU-DISP` | the frame limit, VSync, the fullscreen window and the key "Toggle Fullscreen" |
| `MENU-SCALE` | the GUI scale: its computation, its values and the Ctrl wheel |
| `MENU-SAVE` | the moments when the client writes the options file, and a write that fails |
| `MENU-PROP` | the properties of each screen that `client-widget.md` leaves open |

### 0.5 Scope

In scope:

- the pause screen with its menu: the key that opens it, the close, the title and the buttons;
- the pause screen with no menu: the keys that open it, its text, its draw and the close;
- the pause of a local world: when it starts and ends, what the client and the server of the
  local world do in it, and a leave of the world in it;
- the options screen;
- the option sub-screens "Video Settings" and "Accessibility Settings", for the order of their
  rows;
- the options (section 4);
- the packets that a change of Render Distance or Simulation Distance causes, on a server and
  in a local world;
- the key "Toggle Fullscreen";
- the moment when the client writes the options file, and what a write that fails leaves in it;
- the points that `client-widget.md`, section 16, items 4 and 5, hand to this document.

Out of scope:

- the pause on a loss of the window focus;
- the debug screen, the other keys of the debug modifier, and the release of the debug modifier
  in other cases than MENU-PAUSE-007 and MENU-PAUSE-010;
- the screen of the key binding `key.friends`, "Friends". It can open over each form of the
  pause screen;
- the title screen, and the screens between it and a world (`client-title-screen.md`);
- the form of the options file;
- the other vanilla options. This document names them only where an order needs them;
- the frame limits of "Reduce FPS When", and the frame limit outside a world;
- "Exclusive Fullscreen", "Exclusive Fullscreen Mode" and the video modes of a monitor;
- the colour of the fog, and the environmental fog;
- the size of a batch and the rate of the chunk send, and the change of the view when a player
  moves to another column;
- the use of the simulation distance in the client;
- the screens that the other buttons open, for example the statistics screen;
- the narrator, the restart message of "Video Settings" and the check for a draft player
  report.

### 0.6 Constants

| Value | Data | Rule |
|-------|------|------|
| Pause screen: title top | 40 | MENU-PAUSE-002 |
| Pause screen: full button, half button | 204 × 20, 98 × 20 | MENU-PAUSE-003 |
| Pause screen: default padding `pl`, `pt`, `pr`, `pb` | 4, 4, 4, 0 | MENU-PAUSE-003 |
| Pause screen: top padding of the first cell | 50 | MENU-PAUSE-003 |
| Pause screen: alignment of the grid in the screen | (0.5, 0.25) | MENU-PAUSE-003 |
| Pause screen: icon button, gap of the icon row | 20 × 20, 4 | MENU-PAUSE-003 |
| Pause screen with no menu: title top | 10 | MENU-PAUSE-008 |
| Options screen: header height `hh` | 61 | MENU-OPT-002 |
| Options screen: gap of the header column and of its row | 8, 8 | MENU-OPT-002 |
| Options screen: padding `pl`, `pr`, `pb` of a grid cell | 4, 4, 4 | MENU-OPT-002 |
| FOV: range, default | [30, 110], 70 | MENU-VAL-001 |
| FOV Effects: range, default | [0, 1], 1.0 | MENU-VAL-002 |
| Brightness: range, default | [0, 1], 0.5 | MENU-VAL-003 |
| Smooth Lighting: default | ON | MENU-VAL-004 |
| Clouds: default | Fancy | MENU-VAL-005 |
| Cloud cell, height of a fancy cloud | 12 × 12 blocks, 4 blocks | MENU-VAL-005 |
| GUI Scale: default | 0 (Auto) | MENU-VAL-006 |
| Render Distance: range, default | [2, 32], or [2, 16] with a heap below 1 000 000 000 bytes; 12 | MENU-VAL-007 |
| Simulation Distance: range, default | [5, 32], or [5, 16] with a heap below 1 000 000 000 bytes; 12 | MENU-VAL-008 |
| Max Framerate: values, default, value with no limit | 10 to 260 in steps of 10, 120, 260 | MENU-VAL-009 |
| VSync: default | ON | MENU-VAL-010 |
| Fullscreen: default | OFF | MENU-VAL-011 |
| Improved Transparency: default | OFF | MENU-VAL-012 |
| Menu Background Blur: range, default | [0, 10], 5 | MENU-VAL-013 |
| Draw test of the client: margin | 1 column | MENU-DIST-001 |
| Render-distance fog: end, length | `16 · r` blocks, `clamp(16 · r / 10, 4, 64)` blocks | MENU-DIST-001 |
| View of a player on the server: margin | 2 columns | MENU-DIST-003 |
| Server view distance: clamp | [2, 32] | MENU-DIST-004 |
| "Toggle Fullscreen": default key | F11 | MENU-DISP-005 |
| GUI scale: smallest W and H for a scale above 1 | 320, 240 | MENU-SCALE-001 |

---

## 1. Pause screen

### MENU-PAUSE-001: Open the pause screen

- **Inputs:** a press of Escape in a world, with no screen open, while the debug modifier is
  up.
- **Behavior:**
  1. The pause screen with its menu opens (`client-widget.md`, WID-SCR-001). It has no parent
     screen.
  2. The key is always Escape. The player cannot bind the action to another key.
  3. While a screen is open, Escape goes to that screen (WID-FOC-003). It does not open the
     pause screen.
  4. While the debug modifier is down, MENU-PAUSE-007 applies in place of this rule.
- **Postconditions:** the game releases the mouse pointer. No widget is focused, because the
  screen opens from the game (WID-FOC-002, postconditions).
- **Edge cases:** the pause on a loss of the window focus is out of scope.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

### MENU-PAUSE-002: Title of the pause screen

- **Behavior:**
  1. The title is `menu.game`, "Game Menu". It is a one-line text widget (WID-TXT-001) of the
     size `tw` × 9.
  2. Its position is (`W / 2 − tw / 2`, 40), with the integer division.
  3. The title is not a child of the grid of MENU-PAUSE-003.
- **Postconditions:** a title of the width 52 at W = 427 starts at x = 187.

Provenance: `source_suggested`; `black_box_confirmed` for the English text. Kind: layout.
Confidence: medium.

### MENU-PAUSE-003: Grid of the vanilla pause screen

- **Inputs:** W and H, and the state of the client that the column "Shows when" names.
- **Behavior:**
  1. The buttons are the children of a grid that the screen fills by rows (WID-LAY-005) with
     `n` = 2.
  2. The default cell of the grid has the padding `pl` = 4, `pt` = 4, `pr` = 4, `pb` = 0 and
     the alignment (0, 0).
  3. The screen adds the children of the table below in its order. It skips a child whose
     condition is false. "Span 2" is the column span 2.
  4. The screen arranges the grid (WID-LAY-004). Then it aligns the grid in (0, 0, W, H) with
     the alignment (0.5, 0.25) (WID-LAY-003).
  5. The widgets go to the screen in the order of the table. This is also the order of the Tab
     navigation (WID-FOC-004).

| # | Widget | Key and English | Size | Span and cell | Shows when | Action |
|---|--------|-----------------|------|---------------|------------|--------|
| 1 | button | `menu.returnToGame` "Back to Game" | 204 × 20 | span 2, `pt` = 50 | always | MENU-PAUSE-004 |
| 2 | button | `gui.advancements` "Advancements" | 98 × 20 | span 1 | always | opens the advancements screen |
| 3 | button | `gui.stats` "Statistics" | 98 × 20 | span 1 | always | opens the statistics screen |
| 4 | icon row (step 6) | none | 92 × 20 | span 2, `ax` = 0.5 | always | none |
| 5 | button | step 7 | 204 × 20 | span 2 | step 7 | opens a dialog or the server links |
| 6 | button | `menu.options` "Options..." | 98 × 20 | span 1 | in a world | opens the options screen (MENU-OPT-001) |
| 7 | button | `options.worldOptions.button` "World Options..." | 98 × 20 | span 1 | in a world | opens the world options screen |
| 8 | button | MENU-PAUSE-005 | 204 × 20 | span 2 | always | MENU-PAUSE-005 |

  6. The icon row is a row (WID-LAY-006) with the gap 4. It holds four icon only buttons of
     20 × 20 (WID-ICON-001). The caption of each one is also its tooltip. In order:
     - "Friends", `gui.friends.open`, with the icon `friends/friends` (16 × 16). It is inactive
       in a demo world.
     - "Other Players", `menu.other_players`, with the icon `pause_menu/other_players`
       (16 × 16). It is active only on a server that is not a local world, or in a local world
       that is open to LAN. When it is inactive, its tooltip is
       `menu.other_players.no_players`, "This world is not currently joinable by other
       players".
     - "Report Bugs", `menu.reportBugs`, with the icon `pause_menu/bug` (13 × 13). It opens a
       confirm screen for a web link.
     - "Give Feedback", `menu.sendFeedback`, with the icon `pause_menu/feedback` (20 × 20). It
       opens a confirm screen for a web link.
  7. Child 5 shows when the server gives dialogs for the pause screen, or else when the server
     gives server links. With one dialog, its caption is the title of the dialog. With more
     dialogs, it is `menu.custom_options`, "Custom Options...". With only server links, it is
     `menu.server_links`, "Server Links...". With dialogs, the tooltip is
     `menu.custom_options.tooltip`.
- **Postconditions:** in a world with no child 5, at W = 427 and H = 240:
  - The column widths are 106 and 106. The row heights are 70, 24, 24, 24 and 24. The grid is
    212 × 166 at (107, 18).
  - "Back to Game" is at (111, 68). "Advancements" is at (111, 92). "Statistics" is at
    (217, 92).
  - The icon buttons are at x = 167, 191, 215 and 239, with y = 116.
  - "Options..." is at (111, 140). "World Options..." is at (217, 140). Child 8 is at
    (111, 164).

Provenance: `source_suggested`; `black_box_confirmed` for the English texts and for the sizes
of the four icon sprites. Kind: layout. Confidence: medium.

### MENU-PAUSE-004: Back to Game and the close

- **Inputs:** an activation of "Back to Game", or Escape while the pause screen is open.
- **Behavior:**
  1. The pause screen closes. It has no parent screen, so the player returns to the game
     (WID-SCR-002, step 3).
  2. The game takes the mouse pointer again.
- **Postconditions:** Escape on the options screen opens the pause screen again (WID-SCR-002,
  step 2). The pause screen then builds its widgets again (WID-SCR-003, the second kind). It
  does the same after a resize and after a change of the GUI scale.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

### MENU-PAUSE-005: Last button of the vanilla pause screen

- **Inputs:** whether the world is a local world.
- **Behavior:**
  1. In a local world, the caption is `menu.returnToMenu`, "Save and Quit to Title". Else it is
     `menu.disconnect`, "Disconnect".
  2. An activation makes the button inactive. Then the client leaves the world.
  3. After a local world, the client shows the title screen. After a server, it shows the list
     of multiplayer servers.
- **Edge cases:** the check for a draft player report before step 2 is out of scope.

Provenance: `source_suggested`; `black_box_confirmed` for the English texts. Kind: semantic.
Confidence: medium.

### MENU-PAUSE-006: Pause screen (mcrs subset)

- **Inputs:** W, H, and whether the world is a local world. mcrs is always in a world. By
  default the mcrs client starts its own local server, so the world is a local world. The
  client can also join a server that it does not run.
- **Behavior:**
  1. The screen keeps the title of MENU-PAUSE-002, and the grid, the cells and the alignment of
     MENU-PAUSE-003.
  2. The grid holds only the children 1, 6 and 8 of the table of MENU-PAUSE-003, in that order:
     "Back to Game", "Options..." and the last button.
  3. "Back to Game" and Escape act as MENU-PAUSE-004 states. "Options..." opens the options
     screen (MENU-OPT-001).
  4. The caption of the last button keeps the condition of MENU-PAUSE-005, step 1: "Save and
     Quit to Title" in a local world, else "Disconnect".
  5. An activation of the last button makes it inactive. Then the client leaves the world and
     opens the title screen (`client-title-screen.md`, TITLE-LEAVE-002). This is the same for
     both captions.
- **Postconditions:** at W = 427 and H = 240:
  - WID-LAY-005 puts "Back to Game" in row 0, "Options..." in row 1 at column 0, and the last
    button in row 2. The right half of row 1 is empty.
  - The column widths are 106 and 106. The row heights are 70, 24 and 24. The grid is
    212 × 118 at (107, 30).
  - "Back to Game" is at (111, 80, 204, 20). "Options..." is at (111, 104, 98, 20). The last
    button is at (111, 128, 204, 20).

Provenance: `design` for the set of widgets and the action of the last button.
`source_suggested` for the positions. Kind: layout for the positions, semantic for the
actions. Confidence: medium.

### MENU-PAUSE-007: Open the pause screen with no menu

- **Inputs:** a press of Escape in a world, with no screen open, while the debug modifier is
  down. Whether the world is a local world, and whether it is open to LAN.
- **Behavior:**
  1. In a local world that is not open to LAN, the pause screen with no menu opens
     (`client-widget.md`, WID-SCR-001). It has no parent screen.
  2. In each other world, the pause screen with its menu opens, as MENU-PAUSE-001 states.
  3. The debug modifier must be down at the press of Escape. A press of Escape and then of the
     debug modifier is a plain Escape (MENU-PAUSE-001).
  4. The press of Escape counts as a use of the debug modifier (MENU-DEV-015).
- **Postconditions:** the debug screen keeps its state: shown or hidden. This is the same for
  both forms of the pause screen.
- **Edge cases:** when the debug modifier has no key, it is never down. Escape then always
  opens the pause screen with its menu.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

### MENU-PAUSE-008: Text and draw of the pause screen with no menu

- **Inputs:** W, and the font width `tw` of the title.
- **Behavior:**
  1. The screen has one widget: the title `menu.paused`, "Game Paused". It is a one-line text
     widget (WID-TXT-001) of the size `tw` × 9.
  2. The position of the title is (`W / 2 − tw / 2`, 10), with the integer division.
  3. The screen draws no background (WID-SCR-008). It draws no gradient, no blur and no menu
     background texture.
  4. The title draws over the world and the HUD.
  5. When the debug screen is shown, it draws over the title.
  6. A resize or a change of the GUI scale places the title again (WID-SCR-003).
- **Postconditions:** at W = 427, `tw` is 64, and the title is at (181, 10, 64, 9).

Provenance: `source_suggested`; `black_box_confirmed` for the English text. Kind: layout.
Confidence: medium.

### MENU-PAUSE-009: Pause of the local world

- **Observer:** a player in the world, the client on the wire and the save files.
- **Inputs:** the current screen, whether the world is a local world, and whether it is open to
  LAN.
- **Behavior:**
  1. The game is paused while the conditions of `client-chat.md`, section 0.1, "Paused", are
     true. The pause screen and the pause screen with no menu are screens that pause. A dialog
     screen with `pause` = `true` is also a screen that pauses (`dialog.md`, DLG-KEY-003).
  2. The level loading screen (`client-title-screen.md`, section 0.1) does not pause the game.
  3. On a server that the client does not run, and in a local world that is open to LAN, the
     game is never paused. There, the client and the server run all their ticks while each
     screen is open.
  4. The pause starts in the frame in which a screen that pauses becomes the current screen.
     After that frame, the client runs no world tick (MENU-PAUSE-012).
  5. The server of the local world runs at most one game tick that starts after that frame.
     Then it runs no game tick until the pause ends (MENU-PAUSE-011).
- **Postconditions:**
  - The pause ends in the frame in which the current screen is no longer a screen that pauses,
    for example when the screen closes (MENU-PAUSE-010). The first client tick after that frame
    runs the world tick.
  - The server of the local world starts its next game tick at most one tick length after that
    frame. The tick length is 50 ms at the tick rate 20 (`command-tick.md`).
  - No tick of the pause runs later. After the pause, the client and the server do not run
    extra ticks for the time of the pause. The game time continues from its value in the pause.
- **Edge cases:**
  - A screen that pauses can open over a screen that pauses, or replace it. The pause then
    continues, and it does not start again.
  - When a screen that does not pause replaces a screen that pauses, the pause ends. A later
    screen that pauses starts a new pause, with a new save (MENU-PAUSE-011, step 5).

Provenance: `source_suggested`; `design` for the bounds of step 5 and of the postconditions,
because the server of the local world gets the pause from its client. Kind: semantic;
unspecified for the bounds of the server. Confidence: medium.

### MENU-PAUSE-010: Close of the pause screen with no menu, and other input

- **Inputs:** a key or a mouse event while the pause screen with no menu is open.
- **Behavior:**
  1. Escape closes the screen, also while the debug modifier is down. The screen has no parent
     screen, so the player returns to the game (WID-SCR-002, step 3). The close ends the pause
     (MENU-PAUSE-009, postconditions).
  2. A press, a release and a wheel event of the mouse do nothing. A press does not take the
     mouse pointer.
  3. The key bindings of the game do nothing while the screen is open, except the keys of the
     edge case below. For example, `key.chat` "Open Chat", `key.command` "Open Command" and
     `key.inventory` "Open/Close Inventory" open no screen over it. `key.hotbar.1` "Hotbar
     Slot 1" does not change the selected slot.
  4. A loss of the window focus does not change the screen.
  5. When Escape closes the screen while the debug modifier is down, the press counts as a use
     of the debug modifier (MENU-DEV-015).
- **Edge cases:** the keys that act while each screen is open are out of scope. Examples are
  "Toggle Fullscreen" (MENU-DISP-005), `key.screenshot` "Take Screenshot" and the debug keys.
  They act, and none of them closes the screen.

Provenance: `source_suggested`; `design` for the release of the debug modifier after a close
with Escape (MENU-DEV-015). Kind: semantic; deviation for step 5. Confidence: medium.

### MENU-PAUSE-011: The server of the local world in a pause

- **Observer:** a player in the world, the client on the wire and the save files.
- **Inputs:** a pause (MENU-PAUSE-009).
- **Behavior:**
  1. The server runs no game tick. Thus these results stop for the time of the pause:
     - The game time and each world clock do not advance. The day cycle stops.
     - The weather does not change.
     - No dimension tick runs: no entity, block entity, scheduled tick, random tick or block
       event changes the world.
     - The function tag `#minecraft:tick` does not run.
     - The base tick of each player does not run. For example, the food level, the health and
       the time left of an effect do not change.
     - A tick of the pause does not count toward the autosave interval (SIM-TICK-001, step 2.6;
       `persistence.md`, SAVE-COLUMN-004).
     - A change of Render Distance or Simulation Distance waits (MENU-DIST-004, MENU-DIST-005).
  2. The server sends no column. A column that waits for its send stays in the queue until the
     pause ends.
  3. The server handles each packet that the host sends in the pause, as it does between two
     server ticks (`block-simulation.md`, SIM-TICK-001). A command in such a packet runs in the
     pause. Its feedback message goes to the client at once.
  4. Each change in the world that the server sends from its game tick waits for the end of the
     pause. For example, a block that a command sets in the pause shows on the client after the
     pause.
  5. At the start of each pause, the server saves the world: the data of each player, each
     loaded column that changed, and `level.dat`. The save runs although no game tick and no
     dimension tick run in the pause. When the writes end, the files hold the world at the start
     of the pause.
  6. In each server tick of the pause, the statistic `minecraft:total_world_time` of each player
     increases by 1. The statistic `minecraft:play_time` does not change.
  7. At the first game tick after the pause, the server sends `set_time` to each player. The
     packet carries the game time from before the advance of that tick, as the time
     synchronization of SIM-TICK-001, step 2.3, does.
  8. The pause does not end the connection of the host. The `keep_alive` exchange and the probe
     of `movement-checks.md`, MVC-LAT-012, continue in the pause, with the same time limits. The
     client answers them in the pause (MENU-PAUSE-012, step 3). Thus a pause of each length
     causes no timeout.
  9. Before the server sends `login` to the host, it runs no game tick. In that time, it handles
     the login and the configuration of the host. It also loads the columns of the spawn
     placement (`persistence.md`, SAVE-DEV-007). This wait is not a pause, and step 5 does not
     apply to it. A screen that pauses in this time, for example a dialog of the configuration
     phase, starts no pause and no save.
  10. From the `login` of the host, only the screens of the client pause the server. The level
      loading screen does not pause, so the game ticks run while it shows.
- **Postconditions:** the host can leave the world in a pause, for example with "Save and Quit to
  Title" (MENU-PAUSE-006, step 5). The server then runs no more game ticks. It stops and saves the
  world at once (`client-title-screen.md`, TITLE-LEAVE-001, step 2). The game time in the save
  is the game time of the pause.

Provenance: `source_suggested`; `design` for step 8, because the reference sends no
`keep_alive` to the host, and for the column load of step 9 (SAVE-DEV-007). Kind: semantic; wire
for step 7. Confidence: medium.

### MENU-PAUSE-012: The client in a pause

- **Observer:** a player in the world, and the server on the wire.
- **Inputs:** a pause (MENU-PAUSE-009).
- **Behavior:**
  1. The client runs its ticks at the usual rate, but no world tick. Thus:
     - The time of the world of the client and the sky do not change. The rain level does not
       change.
     - No entity moves. An entity does not move to the last position that the server sent, and
       its animations stop.
     - The player of the client does not move and does not fall.
     - No block entity changes, for example the lid of a chest.
     - The client makes no ambient particle. Each particle keeps its position and its age.
     - The timers of the HUD do not change, for example the time of a title.
  2. The client sends no packet of its world tick: no move packet, no `player_input` and no
     `client_tick_end`.
  3. The client applies each packet that it receives in the pause. It answers each `keep_alive`
     and each `ping` in the pause. It sends `client_information` when an option changes
     (MENU-DIST-002).
  4. The client draws frames in the pause. The world draws with the partial tick of the start of
     the pause, so the image of the world stands still. The HUD and the current screen draw over
     it.
  5. The current screen keeps its own ticks, for example the blink of the caret of a text field.
  6. When the pause starts, each sound pauses, except the music and the sounds of the GUI. The
     music continues.
  7. The game releases the mouse pointer when the screen opens (WID-SCR-001, step 2).
- **Postconditions:** after the pause, the partial tick continues from its value at the start of
  the pause. The paused sounds continue. When the last screen closes, the game takes the mouse
  pointer again.

Provenance: `source_suggested`; `design` for the answers of step 3, because in the reference the
host receives no `keep_alive` and no `ping`. Kind: semantic. Confidence: medium.

---

## 2. Options screen

### MENU-OPT-001: Open and close the options screen

- **Inputs:** an activation of "Options..." on the pause screen or the title screen, then
  Escape or an activation of "Done".
- **Behavior:**
  1. "Options..." opens the options screen. The pause screen, or the title screen
     (`client-title-screen.md`, TITLE-SCR-006), is its parent screen.
  2. Escape and "Done" close the options screen. The parent screen opens (WID-SCR-002,
     step 2).
  3. The options screen keeps its widgets when it re-arranges (WID-SCR-003, the first kind).
  4. A button of the grid opens an option sub-screen. The options screen is its parent screen.
- **Postconditions:** the client writes the options file each time that the options screen is
  removed (MENU-SAVE-001).

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

### MENU-OPT-002: Layout of the vanilla options screen

- **Inputs:** W and H.
- **Behavior:**
  1. The screen is a header, a content and a footer (WID-LAY-011) with `hh` = 61, and the
     default `fh` = 33 and `cm` = 30.
  2. The header holds a column (WID-LAY-006) with the gap 8. Its first child is the title
     `options.title`, "Options", a one-line text widget. Its cell has `ax` = 0.5.
  3. The second child of the column is a row with the gap 8. It holds the FOV slider
     (MENU-VAL-001), 150 × 20, then the button `options.online`, "Online...", 150 × 20.
  4. The content holds a grid that the screen fills by rows (WID-LAY-005) with `n` = 2. Its
     default cell has the padding `pl` = 4, `pr` = 4, `pb` = 4 and `ax` = 0.5.
  5. The grid holds these buttons of 150 × 20, in order. Each one opens its screen, with the
     options screen as the parent screen:

| # | Key | English |
|---|-----|---------|
| 1 | `options.skinCustomisation` | "Skin Customization..." |
| 2 | `options.sounds` | "Music & Sounds..." |
| 3 | `options.video` | "Video Settings..." |
| 4 | `options.controls` | "Controls..." |
| 5 | `options.language` | "Language..." |
| 6 | `options.chat` | "Chat Settings..." |
| 7 | `options.resourcepack` | "Resource Packs..." |
| 8 | `options.accessibility` | "Accessibility Settings..." |
| 9 | `options.telemetry` | "Telemetry Data..." |
| 10 | `options.credits_and_attribution` | "Credits & Attribution..." |

  6. Button 9 is inactive when telemetry is not allowed. Its tooltip is then
     `options.telemetry.disabled`, "Telemetry is disabled."
  7. The footer holds the button `gui.done`, "Done", 200 × 20.
  8. The widgets go to the screen in this order: the header, the content, the footer.
- **Postconditions:** at W = 427 and H = 240:
  - The column is 308 × 37 at (59, 12). The title starts at x = `59 + trunc(0.5·(308 − tw))`,
    y = 12.
  - The FOV slider is at (59, 29). "Online..." is at (217, 29).
  - The grid is 316 × 120 at (55, 87). Its buttons are at x = 59 and x = 217, and at
    y = 87, 111, 135, 159 and 183.
  - "Done" is at (113, 214).

Provenance: `source_suggested`; `black_box_confirmed` for the English texts. Kind: layout.
Confidence: medium.

### MENU-OPT-003: Options screen (mcrs subset)

- **Inputs:** W and H.
- **Behavior:**
  1. The screen keeps the parts, the column, the row, the grid and the cells of MENU-OPT-002.
  2. The row of the header holds only the FOV slider.
  3. The grid holds only "Video Settings...", "Controls..." and "Accessibility Settings...", in
     that order. WID-LAY-005 puts the first two in row 0, at the columns 0 and 1. It puts
     "Accessibility Settings..." in row 1, at the column 0.
  4. "Controls..." opens the "Controls" screen of `client-controls.md` (CTRL-SCR-001). The
     options screen is its parent screen.
  5. The footer holds "Done", 200 × 20. Escape and "Done" act as MENU-OPT-001 states.
- **Postconditions:** at W = 427 and H = 240, with a title not wider than 150:
  - The column is 150 × 37 at (138, 12). The FOV slider is at (138, 29).
  - The grid is 316 × 48. The top of the content is `min(61 + 30, 240 − 33 − 48)` = 91. The
    grid is at (55, 91).
  - "Video Settings..." is at (59, 91). "Controls..." is at (217, 91). "Accessibility
    Settings..." is at (59, 115). The right half of row 1 is empty.
  - "Done" is at (113, 214).

Provenance: `design` for the set of widgets, as MENU-PAUSE-006 states. `source_suggested` for the positions. Kind: layout.
Confidence: medium.

---

## 3. Option sub-screens

### MENU-SUB-001: Form of an option sub-screen

- **Inputs:** the title of the screen, its rows, W and H.
- **Behavior:**
  1. The screen is a header, a content and a footer (WID-LAY-011) with the default `hh` = 33
     and `fh` = 33.
  2. The header holds the title, a one-line text widget.
  3. The content is an option list (LIST-OPT-001) in the rectangle of LIST-GEO-001:
     `t` = 33 and `h` = `H − 66`.
  4. The footer holds "Done", 200 × 20, unless the screen states another footer.
  5. The widgets go to the screen in this order: the title, the list, the footer.
  6. The list draws its background (LIST-BG-001) and its separators (LIST-BG-002). The screen
     draws no separators of WID-SCR-006.
- **Postconditions:** at W = 427 and H = 240, the title starts at (`trunc(0.5·(427 − tw))`, 12)
  and "Done" is at (113, 214). The widgets of a row start at x = 58 and x = 218
  (LIST-OPT-001).

Provenance: `source_suggested`. Kind: layout. Confidence: medium.

### MENU-SUB-002: Close an option sub-screen

- **Inputs:** Escape, or an activation of "Done".
- **Behavior:**
  1. Each slider of the screen stores its pending value at once (WID-SLD-007, step 2).
  2. Then the parent screen opens (WID-SCR-002, step 2).
- **Postconditions:**
  - The sub-screen keeps its widgets when it re-arranges (WID-SCR-003, the first kind). The
    list gets its new rectangle (LIST-GEO-001, step 3).
  - The client writes the options file each time that the sub-screen is removed
    (MENU-SAVE-001).

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

### MENU-VID-001: Rows of the vanilla "Video Settings" screen

- **Inputs:** the platform of the client: Windows, macOS or another.
- **Behavior:**
  1. The title is `options.videoTitle`, "Video Settings". The screen has the form of
     MENU-SUB-001.
  2. The list holds three sections. Each section has a section label row (LIST-OPT-002), then
     an optional row with one wide widget, then a flat list of options.
  3. The flat list of a section fills rows of two widgets, in order. The first option of a
     pair is at the index 0 of its row. A last option with no pair is alone at the index 0.
  4. The sections, in order:

| Section label | Wide row | Flat list of options, in order |
|---------------|----------|--------------------------------|
| `options.video.display.header` "Display" | Exclusive Fullscreen Mode | **Max Framerate**, **VSync**, Reduce FPS When, **GUI Scale**, **Fullscreen**, Exclusive Fullscreen, **Brightness**, Graphics API; then "Prefer DXGI Present" on Windows, or "Menu/Dock Visibility" on macOS |
| `options.video.quality.header` "Quality & Performance" | Preset | Biome Blend, **Render Distance**, Chunk Builder, **Simulation Distance**, **Smooth Lighting**, **Clouds**, Particles, Mipmap Levels, Entity Shadows, Entity Distance, Menu Background Blur, Cloud Distance, See-Through Leaves, **Improved Transparency**, Texture Filtering, Anisotropic Filtering, Weather Effect Radius |
| `options.video.preferences.header` "Preferences" | none | Autosave Indicator, Show Vignette, Attack Indicator, Chunk Fade Time |

- **Postconditions:**
  - "Max Framerate" and "VSync" share the first row of "Display". "GUI Scale" is at the index 1
    of the second row. "Fullscreen" is at the index 0 of the third row. "Brightness" is at the
    index 0 of the fourth row.
  - "Render Distance" is at the index 1 of the first row of "Quality & Performance".
    "Simulation Distance" is at the index 1 of the second row. "Smooth Lighting" and "Clouds"
    share the third row. "Improved Transparency" is at the index 1 of the seventh row.
- **Edge cases:** the Ctrl wheel on this screen changes the GUI scale (MENU-SCALE-003).

Provenance: `source_suggested`; `black_box_confirmed` for the English texts. Kind: layout.
Confidence: medium.

### MENU-VID-002: "Video Settings" screen (mcrs subset)

- **Inputs:** W and H.
- **Behavior:**
  1. The screen keeps the title, the form and the order of MENU-VID-001.
  2. The flat list of each section holds only the options of mcrs, in the vanilla order. Then
     step 3 of MENU-VID-001 makes the rows.
  3. A wide row shows only when its option is an option of mcrs. No wide row shows.
  4. A section label row shows only when its section holds an option of mcrs.
  5. The Ctrl wheel acts as MENU-SCALE-003 states.
- **Postconditions:** the list holds these eight rows. At W = 427 and H = 240 with the scroll
  offset 0:

| Row | Content | Row top | Height | Widgets |
|-----|---------|---------|--------|---------|
| 0 | label "Display" | 35 | 18 | label box top 37 |
| 1 | "Max Framerate", "VSync" | 53 | 25 | (58, 55) and (218, 55) |
| 2 | "GUI Scale", "Fullscreen" | 78 | 25 | (58, 80) and (218, 80) |
| 3 | "Brightness" | 103 | 25 | (58, 105) |
| 4 | label "Quality & Performance" | 128 | 36 | label box top 148 |
| 5 | "Render Distance", "Simulation Distance" | 164 | 25 | (58, 166) and (218, 166) |
| 6 | "Smooth Lighting", "Clouds" | 189 | 25 | (58, 191) and (218, 191) |
| 7 | "Menu Background Blur", "Improved Transparency" | 214 | 25 | (58, 216) and (218, 216) |

  - The content height is 208. The list is 174 high, so it scrolls with `M` = 34
    (`client-list.md`, SCRL-AREA-001).
  - At the scroll offset 0, the bottom of row 6 is below the bottom of the list at y = 207.
    Row 7 does not show.
  - At the scroll offset 34, row 7 is at the top 180, and its bottom is 2 above the bottom of
    the list.
  - The scrollbar shows at x = 376 (SCRL-BAR-001). Its thumb is 145 high (SCRL-BAR-002).

Provenance: `design` for the set of rows, as MENU-PAUSE-006 states. `source_suggested` for the
positions. Kind: layout. Confidence: medium.

### MENU-ACC-001: Rows of the vanilla "Accessibility Settings" screen

- **Behavior:**
  1. The title is `options.accessibility.title`, "Accessibility Settings". The screen has the
     form of MENU-SUB-001, but with another footer (step 4).
  2. The first row holds "Narrator", then the button `options.controls`, "Controls...",
     150 × 20. The button opens the "Controls" screen (`client-controls.md`, CTRL-SCR-001), with
     "Accessibility Settings" as its parent screen.
  3. A flat list of options fills the next rows, two in each row, as MENU-VID-001, step 3,
     states. In order: Closed Captions, High Contrast, Menu Background Blur, Text Background
     Opacity, Text Background, Chat Text Opacity, Line Spacing, Chat Delay, Notification Time,
     View Bobbing, Distortion Effects, **FOV Effects**, Darkness Pulsing, Damage Tilt, Glint
     Speed, Glint Strength, Hide Sky Flashes, Monochrome Logo, Panorama Scroll Speed, Hide
     Splash Texts, Narrator Hotkey, Rotate with Minecarts, High Contrast Block Outlines.
  4. The footer holds a row (WID-LAY-006) with the gap 8: the button
     `options.accessibility.link`, "Accessibility Guide", 150 × 20, then "Done", 150 × 20.
     "Accessibility Guide" opens a confirm screen for a web link.
- **Postconditions:** "FOV Effects" is at the index 1 of the seventh row. At W = 427 and
  H = 240, "Accessibility Guide" is at (59, 214) and "Done" is at (217, 214).

Provenance: `source_suggested`; `black_box_confirmed` for the English texts. Kind: layout.
Confidence: medium.

### MENU-ACC-002: "Accessibility Settings" screen (mcrs subset)

- **Behavior:**
  1. The screen keeps the title, the form and the order of MENU-ACC-001.
  2. The list holds two rows. Row 0 holds "Controls..." alone, at the index 0. "Narrator" does
     not show. Row 1 holds "Menu Background Blur" at the index 0 and "FOV Effects" at the
     index 1.
  3. "Controls..." keeps the caption, the size and the action of MENU-ACC-001, step 2.
  4. The row of the footer (WID-LAY-006) holds only "Done". "Done" keeps its vanilla size,
     150 × 20. The footer frame places the row with its one child (WID-LAY-011). Escape and
     "Done" act as MENU-SUB-002 states.
- **Postconditions:** at W = 427 and H = 240:
  - "Controls..." is at (58, 37). "Menu Background Blur" is at (58, 62). "FOV Effects" is at
    (218, 62). "Done" is at (138, 214).
  - The content height is 54, so the list does not scroll.

Provenance: `design` for the set of widgets, as MENU-PAUSE-006 states. "Controls..." is in the
set because mcrs has the "Controls" screen (MENU-DEV-002). `source_suggested` for the
positions. Kind: layout. Confidence: medium.

---

## 4. The options

The options are on these screens:

| Option | Screen | Rule |
|--------|--------|------|
| FOV | the options screen, in the header | MENU-VAL-001 |
| FOV Effects | "Accessibility Settings" | MENU-VAL-002 |
| Brightness | "Video Settings", section "Display" | MENU-VAL-003 |
| Smooth Lighting | "Video Settings", section "Quality & Performance" | MENU-VAL-004 |
| Clouds | "Video Settings", section "Quality & Performance" | MENU-VAL-005 |
| GUI Scale | "Video Settings", section "Display" | MENU-VAL-006 |
| Render Distance | "Video Settings", section "Quality & Performance" | MENU-VAL-007 |
| Simulation Distance | "Video Settings", section "Quality & Performance" | MENU-VAL-008 |
| Max Framerate | "Video Settings", section "Display" | MENU-VAL-009 |
| VSync | "Video Settings", section "Display" | MENU-VAL-010 |
| Fullscreen | "Video Settings", section "Display" | MENU-VAL-011 |
| Improved Transparency | "Video Settings", section "Quality & Performance" | MENU-VAL-012 |
| Menu Background Blur | "Video Settings", section "Quality & Performance", and "Accessibility Settings" | MENU-VAL-013 |

The rules MENU-DIST-001 to MENU-DIST-005 state the effect of Render Distance and Simulation
Distance. The rules MENU-DISP-001 to MENU-DISP-005 state the effect of Max Framerate, VSync and
Fullscreen. `client-fog.md` states the effect of Improved Transparency. `client-widget.md`,
WID-SCR-005, states the effect of Menu Background Blur.
`client-controls.md`, CTRL-VAL-001, states the option Sensitivity.

### MENU-VAL-001: FOV

- **Behavior:**
  1. The widget is an option slider over the integer range [30, 110] (WID-SLD-005). The step
     of a key in change mode is 1. The default is 70.
  2. The caption is `options.generic_value` with `options.fov`, "FOV", and a value text. The
     value text of 70 is `options.fov.min`, "Normal". The value text of 110 is
     `options.fov.max`, "Quake Pro". The value text of each other value is its number.
  3. The slider has no tooltip.
  4. The option applies at once (WID-SLD-007, step 1).
  5. The value is the FOV option `O` of `client-camera.md` (CCAM-OPT-001, CCAM-FOV-005).
- **Postconditions:** the captions are "FOV: Normal", "FOV: 90" and "FOV: Quake Pro". The
  field of view of the world changes in the next frame after each change.

Provenance: `source_suggested`; `black_box_confirmed` for the English texts. Kind: semantic.
Confidence: medium.

### MENU-VAL-002: FOV Effects

- **Behavior:**
  1. The widget is a slider with the position `q` from 0 to 1. The value is `k` = `q²`. The
     position of the value `k` is `√k`. The default value is 1.0.
  2. In change mode, Left and Right move the position by `1 / (w − 8)` (WID-SLD-003, step 3).
  3. When `k` is exactly 0, the caption is `options.generic_value` with
     `options.fovEffectScale`, "FOV Effects", and `options.off`, "OFF".
  4. Else the caption is `options.percent_value`, `"%s: %s%%"`, with "FOV Effects" and
     `trunc(k · 100)`.
  5. The tooltip is `options.fovEffectScale.tooltip`, "Controls how much the field of view can
     change with gameplay effects."
  6. The option applies at once (WID-SLD-007, step 1).
  7. The value is the effect scale `k` of `client-camera.md` (CCAM-FOV-001, step 6, and
     CCAM-FOV-005).
- **Postconditions:**
  - The handle at the right end shows "FOV Effects: 100%". The handle at the centre shows
    "FOV Effects: 25%". The handle at the left end shows "FOV Effects: OFF".
  - A position above 0 and below 0.1 shows "FOV Effects: 0%".

Provenance: `source_suggested`; `black_box_confirmed` for the English texts. Kind: semantic.
Confidence: medium.

### MENU-VAL-003: Brightness

- **Behavior:**
  1. The widget is a slider whose value `b` is its position, from 0 to 1. The default is 0.5.
  2. In change mode, Left and Right move the position by `1 / (w − 8)` (WID-SLD-003, step 3).
  3. Let `p` = `trunc(b · 100)`. The caption is `options.generic_value` with
     `options.gamma`, "Brightness", and a value text:
     - `p` = 0: `options.gamma.min`, "Moody";
     - `p` = 50: `options.gamma.default`, "Default";
     - `p` = 100: `options.gamma.max`, "Bright";
     - else the number `p`, with no percent sign.
  4. The slider has no tooltip.
  5. The option applies at once (WID-SLD-007, step 1).
  6. The light map uses `b`. For each colour `c` of the light map, after the clamp to [0, 1],
     let `m` be the largest of its three parts. When `m` > 0, let
     `n` = `c · (1 − (1 − m)⁴) / m`. When `m` = 0, let `n` = `c`. The final colour is
     `lerp(b, c, n)`.
- **Postconditions:**
  - The captions are "Brightness: Moody", "Brightness: 75" and "Brightness: Bright".
  - With `b` = 0 the light map does not change. A higher `b` makes the dark places of the world
    brighter. The full light stays the same.
- **Edge cases:** the Darkness effect lowers `b` for the light map. That is out of scope.

Provenance: `source_suggested`; `black_box_confirmed` for the English texts and for the curve
of step 6 in `assets/minecraft/shaders/core/lightmap.fsh` of the client jar. Kind: semantic.
Confidence: medium.

### MENU-VAL-004: Smooth Lighting

- **Behavior:**
  1. The widget is a Boolean cycle button (WID-CYC-001, step 4), with the caption form "name
     and value". Its name is `options.ao`, "Smooth Lighting". The default is ON.
  2. The button has no tooltip.
  3. Each change applies at once. Each chunk mesh builds again. `block-smooth-light.md`,
     BSL-MODE-001, then selects the smooth path or the flat path.
  4. Each change writes the options file (MENU-SAVE-001).
- **Postconditions:** the captions are "Smooth Lighting: ON" and "Smooth Lighting: OFF". After
  the chunk meshes build again, the blocks show the smooth light or the flat light.

Provenance: `source_suggested`; `black_box_confirmed` for the English texts. Kind: semantic.
Confidence: medium.

### MENU-VAL-005: Clouds

- **Behavior:**
  1. The widget is a cycle button with the caption form "name and value". Its name is
     `options.renderClouds`, "Clouds".
  2. In vanilla, the values in order are OFF (`options.off`), Fast (`options.clouds.fast`) and
     Fancy (`options.clouds.fancy`). The default is Fancy.
  3. The look of each vanilla value:
     - OFF: no clouds draw.
     - Fast: each cloud cell is one flat horizontal face, with no height.
     - Fancy: each cloud cell is a box with its top, bottom and side faces. The box is 4 blocks
       high.
     - A cloud cell is 12 × 12 blocks. The cloud texture is
       `assets/minecraft/textures/environment/clouds.png` of the client jar.
  5. The button has no tooltip.
  6. Each change applies at once and writes the options file (MENU-SAVE-001).
- **Postconditions:** the captions are "Clouds: OFF", "Clouds: Fast" and "Clouds: Fancy".

Provenance: `source_suggested`; `black_box_confirmed` for the English texts and the texture.
`design` for step 4. Kind: semantic. Confidence: medium.

### MENU-VAL-006: GUI Scale

- **Behavior:**
  1. The widget is a cycle button with the caption form "name and value". Its name is
     `options.guiScale`, "GUI Scale".
  2. The values are 0, then 1 to `max` (MENU-SCALE-002). The value text of 0 is
     `options.guiScale.auto`, "Auto". The value text of each other value is its number.
  3. The default is 0.
  4. The button has no tooltip.
  5. Each change applies at once (MENU-SCALE-001) and writes the options file
     (MENU-SAVE-001).
- **Postconditions:** the captions are "GUI Scale: Auto", "GUI Scale: 1", and so on.

Provenance: `source_suggested`; `black_box_confirmed` for the English texts. Kind: semantic.
Confidence: medium.

### MENU-VAL-007: Render Distance

- **Behavior:**
  1. The widget is an option slider over the integer range [2, `hi`] (WID-SLD-005). The step
     of a key in change mode is 1.
  2. In vanilla, `hi` is 32 when the Java runtime of the client has a maximum heap of at least
     1 000 000 000 bytes. Else `hi` is 16. The default is 12.
  4. The caption is `options.generic_value` with `options.renderDistance`, "Render Distance",
     and the value text `options.chunks`, "%s Chunks", with the number.
  5. The slider has no tooltip.
  6. The slider waits (WID-SLD-007, step 2).
  7. The stored value is the option `o` of MENU-DIST-001 to MENU-DIST-004.
- **Postconditions:** the captions are "Render Distance: 2 Chunks" and "Render Distance: 12
  Chunks".

Provenance: `source_suggested`; `black_box_confirmed` for the English texts. Kind: semantic. Confidence: medium.

### MENU-VAL-008: Simulation Distance

- **Behavior:**
  1. The widget is an option slider over the integer range [5, `hi`] (WID-SLD-005). The step
     of a key in change mode is 1. The default is 12.
  2. In vanilla, `hi` is 32 or 16, with the condition of MENU-VAL-007, step 2.
  4. The caption is `options.generic_value` with `options.simulationDistance`, "Simulation
     Distance", and the value text `options.chunks`, "%s Chunks", with the number.
  5. The slider has no tooltip.
  6. The slider waits (WID-SLD-007, step 2).
  7. The stored value is the option `m` of MENU-DIST-005.
- **Postconditions:** the captions are "Simulation Distance: 5 Chunks" and "Simulation
  Distance: 12 Chunks".

Provenance: `source_suggested`; `black_box_confirmed` for the English texts.
Kind: semantic. Confidence: medium.

### MENU-VAL-009: Max Framerate

- **Behavior:**
  1. The widget is an option slider over the integer range [1, 26] (WID-SLD-005). The value of
     the option is 10 times the integer of the slider: 10, 20, …, 260.
  2. The step of a key in change mode is 1 on the slider. Thus it is 10 on the value.
  3. The default is 120.
  4. The caption is `options.generic_value` with `options.framerateLimit`, "Max Framerate",
     and a value text:
     - 260: `options.framerateLimit.max`, "Unlimited";
     - else `options.framerate`, "%s FPS", with the value.
  5. The slider has no tooltip.
  6. The option applies at once (WID-SLD-007, step 1).
  7. The value is the frame limit `L` of MENU-DISP-001.
- **Postconditions:** the captions are "Max Framerate: 10 FPS", "Max Framerate: 120 FPS" and
  "Max Framerate: Unlimited".

Provenance: `source_suggested`; `black_box_confirmed` for the English texts. Kind: semantic.
Confidence: medium.

### MENU-VAL-010: VSync

- **Behavior:**
  1. The widget is a Boolean cycle button (WID-CYC-001, step 4), with the caption form "name
     and value". Its name is `options.vsync`, "VSync". The default is ON.
  3. The button has no tooltip.
  4. Each change applies from the next frame (MENU-DISP-002).
  5. Each change writes the options file (MENU-SAVE-001).
- **Postconditions:** the captions are "VSync: ON" and "VSync: OFF".

Provenance: `source_suggested`; `black_box_confirmed` for the English texts.
Kind: semantic. Confidence: medium.

### MENU-VAL-011: Fullscreen

- **Behavior:**
  1. The widget is a Boolean cycle button (WID-CYC-001, step 4), with the caption form "name
     and value". Its name is `options.fullscreen`, "Fullscreen". The default is OFF.
  2. The button has no tooltip.
  3. Each change applies at the next frame (MENU-DISP-003).
  4. Each change writes the options file (MENU-SAVE-001).
  5. The key "Toggle Fullscreen" also changes the option (MENU-DISP-005).
- **Postconditions:** the captions are "Fullscreen: ON" and "Fullscreen: OFF".

Provenance: `source_suggested`; `black_box_confirmed` for the English texts. Kind: semantic.
Confidence: medium.

### MENU-VAL-012: Improved Transparency

- **Behavior:**
  1. The widget is a Boolean cycle button (WID-CYC-001, step 4), with the caption form "name
     and value". Its name is `options.improvedTransparency`, "Improved Transparency". The
     default is OFF.
  2. For each value, the tooltip is `options.improvedTransparency.oitWithImprovedFog.tooltip`,
     "An experimental approach that uses an order-independent transparency algorithm to avoid
     graphical issues normally present when looking through multiple layers of translucent
     objects.\nThis option will also blend the sky background and the clouds with render
     distance-based fog to make the boundary between the terrain and the sky invisible.\nThis
     will impact performance." Each `\n` is a line break, U+000A (`client-tooltip.md`,
     section 0.3).
  3. Each change applies from the next frame. ON: `client-fog.md`, CFOG-TIME-002 step 3 and
     CFOG-DRAW-002. OFF: CFOG-TIME-002 step 2 and CFOG-DRAW-001 step 1.
  5. Each change writes the options file (MENU-SAVE-001).
  6. The stored value is the option Improved Transparency of `client-fog.md`, section 0.1.
- **Postconditions:**
  - The captions are "Improved Transparency: ON" and "Improved Transparency: OFF".
  - In the frame after a change to ON, the terrain at the end of the render distance has the
    colour of the sky and the clouds behind it. After a change to OFF, it has the fog colour.

Provenance: `source_suggested`; `black_box_confirmed` for the English texts. The language file
has two other tooltip keys of the option, `options.improvedTransparency.oit.tooltip` and
`options.improvedTransparency.tooltip`. The button shows neither of them. `design` for step 4.
Kind: semantic. Confidence: medium.

### MENU-VAL-013: Menu Background Blur

- **Behavior:**
  1. The widget is an option slider over the integer range [0, 10] (WID-SLD-005). The step of a
     key in change mode is 1. The default is 5.
  2. When the value is 0, the caption is `options.generic_value` with
     `options.accessibility.menu_background_blurriness`, "Menu Background Blur", and
     `options.off`, "OFF". Else the caption is `options.generic_value` with "Menu Background
     Blur" and the number.
  3. The tooltip is `options.accessibility.menu_background_blurriness.tooltip`, "Changes the
     blurriness of menu backgrounds.".
  4. The option applies at once (WID-SLD-007, step 1).
  5. Each change writes the options file (MENU-SAVE-001).
  6. The value is the blur radius `r` of `client-widget.md`, WID-SCR-005.
  7. The two screens of section 4 show one option. A change on one screen shows on the other
     screen when it opens.
- **Postconditions:**
  - The captions are "Menu Background Blur: OFF", "Menu Background Blur: 5" and "Menu
    Background Blur: 10".
  - In the next frame after a change to 0, a screen with the default background shows the world
    or the panorama sharp (WID-SCR-004).

Provenance: `source_suggested`; `black_box_confirmed` for the English texts. Kind: semantic.
Confidence: medium.

### MENU-DIST-001: The render distance of the client

- **Inputs:** the stored value `o` of Render Distance, and the server radius `v`. `v` is the
  chunk radius of `login`, or the radius of the last `set_chunk_cache_radius` after it.
- **Behavior:**
  1. When `v` > 0, the render distance of the client is `r = min(o, v)`. Else `r = o`.
  2. A change of `o` or of `v` changes `r` from the next frame.
  3. Let (`cx`, `cz`) be the column of the camera. The client draws the sections of the column
     (`x`, `z`) only when `max(0, |x − cx| − 1)² + max(0, |z − cz| − 1)² < r²`.
  4. The far plane uses `r` (`client-camera.md`, CCAM-PROJ-001).
  5. The render-distance fog uses `r`. Let (`dx`, `dy`, `dz`) be the offset from the camera to
     a point. The fog distance of the point is `max(√(dx² + dz²), |dy|)`.
  6. The fog value is 0 at the start or nearer, 1 at the end or farther, and linear between.
     The end is `16 · r` blocks. The start is `16 · r − clamp(16 · r / 10, 4, 64)` blocks. The
     client computes the start, the end and the value in `f32`, not in integers.
  7. The fog of a point is the larger of this value and the value of the environmental fog
     (`client-fog.md`, CFOG-MIX-001). The environmental fog uses the spherical distance.
  8. The client keeps each column that it got until `forget_level_chunk` for that column
     arrives. A change of `r` removes no column.
- **Postconditions:**
  - With `o` = 12 on a server with `v` = 10, `r` = 10.
  - A lower `o` makes the drawn world smaller in the next frame. A higher `o` shows more columns
    only after the server sends them (MENU-DIST-003).
  - With `r` = 12, the fog starts at 172.8 blocks and ends at 192 blocks. With `r` = 2, it
    starts at 28 blocks and ends at 32 blocks.
- **Edge cases:** the client can drop a column outside the square of the radius `max(2, v) + 3`
  around the column of the last `set_chunk_cache_center`. A vanilla server sends no column
  outside that square.

Provenance: `source_suggested`; `black_box_confirmed` for the form of the fog of steps 5 to 7 in
`assets/minecraft/shaders/include/fog.glsl` of the client jar. Kind: semantic. Confidence:
medium.

### MENU-DIST-002: The view distance that the client sends

- **Observer:** the server, on the wire.
- **Inputs:** the stored value `o` of Render Distance, and the moments of MENU-SAVE-001 and
  MENU-SAVE-002.
- **Behavior:**
  1. In the configuration state, the client sends `client_information` (configuration,
     serverbound 0) one time, at the start of the state.
  2. In the play state, at each moment of MENU-SAVE-001 and MENU-SAVE-002, the client makes its
     client information from the current options. This occurs also when the write of the
     options file fails.
  3. When that information differs from the last `client_information` that the client sent in
     the play state, the client sends `client_information` (play, serverbound 14). The first
     moment in the play state always sends it.
  4. The field "view distance" holds `o`, not `r`. The other fields are out of scope.
  5. The client sends `client_information` at no other moment.
- **Postconditions:**
  - A move of the Render Distance slider sends nothing. "Done" sends one `client_information`
    with the new value, because the close stores the pending value first (MENU-SUB-002).
  - A press of a cycle button sends the stored value of Render Distance when it differs from
    the value that the client sent last. A pending value is not stored, so it does not go.

Provenance: `source_suggested`. Kind: wire. Confidence: medium.

### MENU-DIST-003: The view of a player on the server

- **Observer:** the client of the player, on the wire.
- **Inputs:** the view distance `q` of the last `client_information` of the player, the server
  view distance `V` (MENU-DIST-004), and the column (`cx`, `cz`) of the player.
- **Behavior:**
  1. The view distance of the player is `d = clamp(q, 2, V)`.
  2. The view of the player holds the column (`x`, `z`) when
     `max(0, |x − cx| − 2)² + max(0, |z − cz| − 2)² < d²`.
  3. When `client_information` arrives, the server stores `q`. At its next tick, the server
     computes `d` again.
  4. When `d` changes, the server first sends `forget_level_chunk` for each column that left
     the view and that the client got.
  5. A column that left the view before the server sent it gets no packet.
  6. Then the server sends the columns that entered the view, in the batches of the chunk send:
     `chunk_batch_start`, one `level_chunk_with_light` for each column, then
     `chunk_batch_finished`. The client answers each batch with `chunk_batch_received`.
  7. The columns nearest to the player go first.
  8. A change of `q` sends no `set_chunk_cache_radius`.
- **Postconditions:**
  - With `V` = 10, a change of `q` from 20 to 30 sends nothing.
  - With `V` = 10, a change of `q` from 12 to 6 sends `forget_level_chunk` for each column of
    the view of `d` = 10 that is not in the view of `d` = 6.
  - When several `client_information` arrive between two ticks, only the `q` of the last one
    counts. The tick compares the view of the new `d` with the view of the `d` of the previous
    tick, one time. Example: with `V` = 32, `q` = 12 and then 13, 14 and 15 in one tick, the
    server computes `d` = 15 one time. A change of `q` from 16 to 10 and back to 16 in one tick
    sends nothing.
- **Edge cases:**
  - The load tickets of the player use `V`, not `d` (`block-simulation.md`, SIM-TICK-005).
  - The tracking range of entities uses `d` (`entity-tracking.md`, TRK-RNG-001). The server
    tests it at the times of TRK-RNG-003.
  - A dimension change keeps `d` (`dimension-change.md`, DIM-CHG-007).

Provenance: `source_suggested`. Kind: wire for the packets, semantic for the order of the
columns. Confidence: medium.

### MENU-DIST-004: Render Distance in a local world

- **Observer:** the client of each player of a local world, on the wire.
- **Inputs:** the stored value `o` of Render Distance of the host. A pending value is not an
  input.
- **Behavior:**
  1. At the end of each tick that it runs, the server of a local world compares `max(2, o)`
     with its server radius `v`.
  2. When they differ, the server sets `v` to `max(2, o)`. It sends `set_chunk_cache_radius`
     with `v` to each player: the host and each player that joined over LAN.
  3. Then the server view distance becomes `V = clamp(v, 2, 32)`. The server computes the view
     of each player again at once (MENU-DIST-003).
  4. The `login` of a player carries the current `v` as its chunk radius.
  5. While the server of a local world runs no game tick, for example in a pause
     (MENU-PAUSE-011), a change of `o` waits.
  6. A server that the client does not run takes `V` from its own configuration. A vanilla
     dedicated server clamps its property `view-distance` to [2, 32].
- **Postconditions:**
  - A player that joined over LAN has `d = clamp(q, 2, V)` with its own `q`. Its client draws
    with `r = min(o', v)`, where `o'` is its own option (MENU-DIST-001).
  - When the host lowers `o`, its client draws the smaller world in the next frame. The server
    lowers `V` at the end of its next tick.
  - When the host raises `o`, the host keeps `d = clamp(q, 2, V)` with its old `q`. The new
    columns arrive only after the next `client_information` of the host (MENU-DIST-002), for
    example at "Done".

Provenance: `source_suggested`. Kind: wire. Confidence: medium.

### MENU-DIST-005: Simulation Distance in a local world

- **Observer:** the client of each player of a local world, on the wire, and a player who sees
  the blocks and the entities of the world.
- **Inputs:** the stored value `m` of Simulation Distance of the host.
- **Behavior:**
  1. At the end of each tick that it runs, the server of a local world compares `max(2, m)`
     with the value that it took last.
  2. At the first tick that runs, and when the two values differ, the server takes `max(2, m)`
     as its simulation distance `S`. It sends `set_simulation_distance` with `S` to each player.
  3. `S` is the simulation distance of `block-simulation.md`, SIM-TICK-005, in each dimension.
  4. The `login` of a player that joins over LAN carries the current `S`.
  5. On a server that the client does not run, the option has no effect. `client_information`
     has no field for it.
- **Postconditions:** with `m` = 5, the simulation level of a column at the Chebyshev distance
  `d` from a player is `26 + d` (SIM-TICK-005).
- **Edge cases:** the client keeps the value of `login` and of the last
  `set_simulation_distance`. The use of that value in the client is out of scope.

Provenance: `source_suggested`. Kind: wire. Confidence: medium.

### MENU-DISP-001: The frame limit

- **Inputs:** the value `L` of Max Framerate, in a world.
- **Behavior:**
  1. When `L` < 260, the client waits after the present of each frame. The wait ends when
     `1 / L` seconds passed since the end of the previous wait.
  2. When `L` = 260, the client does not wait.
  3. An open screen, the pause screen and a loss of the window focus do not change `L`.
  4. VSync (MENU-DISP-002) applies together with the wait of step 1. When `L` = 260, only VSync
     applies.
- **Postconditions:**
  - With `L` = 60 and VSync OFF, the client draws 60 frames or fewer in each second.
  - With VSync ON and `L` < 260, the frame rate is not above the lower of `L` and the refresh
    rate of the monitor.
  - With VSync ON and `L` = 260, only the refresh rate of the monitor limits the frame rate. On a
    monitor of 360 Hz, the frame rate can be above 260.
- **Edge cases:** the frame limits of "Reduce FPS When" for a minimised window and for an
  inactive player are out of scope.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

### MENU-DISP-002: VSync and the present

- **Inputs:** the value of VSync.
- **Behavior:**
  1. With VSync ON, each present waits for the vertical blank of the monitor. This is the
     present mode FIFO of the graphics API.
  2. With VSync OFF, a present does not wait for the vertical blank. The present mode is
     Immediate when the surface supports it, else Mailbox, else FIFO.
  3. A change applies from the next frame.
- **Postconditions:**
  - With VSync ON and Max Framerate "Unlimited", the frame rate is not above the refresh rate
    of the monitor.
  - With VSync OFF on a surface that supports only FIFO, the result is the same as with VSync
    ON.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

### MENU-DISP-003: Fullscreen in vanilla

- **Inputs:** the value of Fullscreen, and the vanilla option "Exclusive Fullscreen".
- **Behavior:**
  1. A change applies at the next frame.
  2. ON with "Exclusive Fullscreen" OFF, the default: the window becomes a borderless window
     over the bounds of the monitor that holds the window.
  3. ON with "Exclusive Fullscreen" ON: the window takes an exclusive video mode of that
     monitor. This case is out of scope.
  4. OFF: the window gets back the position and the size that it had before fullscreen.
  5. When the switch fails, the option takes the real state of the window. The client then
     writes the options file.
  6. When the system changes the fullscreen state of the window, the option takes the new
     state. The client writes the options file. The Fullscreen button of an open "Video
     Settings" shows the new value.
- **Postconditions:** the window pixels change. MENU-SCALE-001, step 4, computes the GUI scale
  again, and the open screen re-arranges.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

### MENU-DISP-004: Fullscreen (mcrs subset)

- **Behavior:**
  1. ON: the window becomes a borderless window that covers the primary monitor of the system.
  2. mcrs has no exclusive video mode and no list of video modes. "Exclusive Fullscreen" and
     "Exclusive Fullscreen Mode" are not options of mcrs.
  3. Steps 1, 4, 5 and 6 of MENU-DISP-003 apply.
- **Postconditions:** for a window on a second monitor, ON moves the window to the primary
  monitor. OFF puts it back at its old position on the second monitor.

Provenance: `design`: fullscreen in mcrs is a borderless window on the primary monitor. `source_suggested` for step 3. Kind: semantic. Confidence:
medium. mcrs deviates: MENU-DEV-009. For step 3, mcrs deviates from
step 6 of MENU-DISP-003: MENU-DEV-012.

### MENU-DISP-005: The key "Toggle Fullscreen"

- **Inputs:** a press of the key of `key.fullscreen`, "Toggle Fullscreen". The default key is
  F11. The player can bind the action to another key or to a mouse button.
- **Behavior:**
  1. A press inverts the option Fullscreen. A repeat of a held key does nothing.
  2. While the key of `key.debug.modifier`, "Debug Modifier Key", is down, the press does
     nothing. The default of that key is F3.
  3. The key acts in a world with no screen and with each screen of this document open. It
     also acts while an edit box captures the keyboard (`client-edit-box.md`, EDIT-KEY-005).
  4. The new value applies as MENU-DISP-003 states.
  5. The client writes the options file (MENU-SAVE-001, step 3).
  6. The Fullscreen button of an open "Video Settings" shows the new value.
- **Postconditions:** two presses put the window back at its old position and size.

Provenance: `source_suggested`; `black_box_confirmed` for the English texts. Kind: semantic.
Confidence: medium.

---

## 5. GUI scale

### MENU-SCALE-001: Computation of the GUI scale

- **Inputs:** the window pixels `pw` and `ph`, and the value `g` of the option GUI Scale.
- **Behavior:**
  1. Let `s` = 1.
  2. While all of these are true, add 1 to `s`:
     - `s` ≠ `g`;
     - `s < pw` and `s < ph`;
     - `pw / (s + 1)` ≥ 320 and `ph / (s + 1)` ≥ 240, with the integer division.
  3. `s` is the GUI scale. W = `ceil(pw / s)` and H = `ceil(ph / s)`.
  4. The client computes `s` again after each change of `g` and after each change of the
     window size. Then the open screen re-arranges with the new W and H (WID-SCR-003).
- **Postconditions:**
  - With `g` = 0, `s` is the largest scale that fits. "Auto" means this scale.
  - With `g` ≥ 1, `s` = `min(g, ` the scale of "Auto"`)`.
  - Window pixels of 854 × 480 give the scale 2 for "Auto", with W = 427 and H = 240.
    Window pixels of 1920 × 1080 give the scale 4.
- **Edge cases:** on a screen that keeps its widgets, the widgets keep their values and the
  focus. After a change by the GUI Scale button, the list of "Video Settings" keeps its scroll
  offset (LIST-GEO-001, step 3).

Provenance: `source_suggested`. Kind: layout. Confidence: medium.

### MENU-SCALE-002: Values of the GUI Scale button

- **Inputs:** the stored value `v` of the option GUI Scale, the window pixels at the moment of
  each activation of the button, and the state of Shift.
- **Behavior:**
  1. At each activation, let `max` be the scale of "Auto" for the window pixels of that moment
     (MENU-SCALE-001 with `g` = 0).
  2. The values of the button are 0, 1, …, `max`, in that order. The list follows the window
     size of the moment of the activation, not the window size when the screen built the
     button.
  3. An activation with no Shift selects `v + 1` when `v + 1` ≤ `max`, else 0.
  4. An activation with Shift selects `max` when `v` = 0 or `v` > `max`, else `v − 1`.
  5. The option stores the selected value. The caption shows the stored value.
- **Postconditions:**
  - At 854 × 480 window pixels, the values are Auto, 1 and 2. An activation of "GUI Scale: 2"
    selects "GUI Scale: Auto" (WID-CYC-002, step 1).
  - The caption always agrees with the stored value.
- **Edge cases:** after the window becomes smaller while "Video Settings" is open, the next
  activation uses the new `max`. A stored value above `max` gives the scale of "Auto"
  (MENU-SCALE-001).

Provenance: `source_suggested`. Kind: semantic.
Confidence: medium.

### MENU-SCALE-003: Ctrl wheel on "Video Settings"

- **Inputs:** a wheel event with the vertical value `y`, while Ctrl is down and "Video Settings"
  is open.
- **Behavior:**
  1. Let `max` be the scale of "Auto" for the current window pixels. Let `old` be the value of
     the option GUI Scale, or `max + 1` when that value is 0.
  2. Let `new` = `old + sign(y)`.
  3. When 1 ≤ `new` ≤ `max`, the option gets `new`, and the GUI Scale button shows `new`. The
     GUI scale applies at once (MENU-SCALE-001). The scroll offset of the list becomes 0.
  4. Else nothing changes.
  5. While Ctrl is down, the wheel never scrolls the list and never goes to a widget.
- **Postconditions:**
  - The wheel turned away from the player makes the GUI larger. From "Auto", the wheel turned
    toward the player selects `max`. The wheel never selects "Auto".
  - This change does not write the options file at once (MENU-SAVE-001).
- **Edge cases:** the wheel with no Ctrl scrolls the list (`client-list.md`, SCRL-AREA-002). The
  GUI Scale button does not get it.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

---

## 6. Options file

### MENU-SAVE-001: When the client writes the options file

- **Observer:** the options file, as the client reads it at the next start.
- **Behavior:** the client writes the options file at these moments:
  1. after each change of the value of an option cycle button by an activation. Smooth
     Lighting, Clouds, GUI Scale, VSync, Fullscreen and Improved Transparency are such buttons;
  2. each time that the options screen or an option sub-screen is removed: it closes, or
     another screen replaces it. For example, the options screen is removed when a sub-screen
     opens;
  3. after each change of Fullscreen by the key "Toggle Fullscreen", by a switch of the window
     that fails, or by the system (MENU-DISP-003, MENU-DISP-005).
- **Postconditions:**
  - Each moment of this rule also sends `client_information` when its content changed
    (MENU-DIST-002).
  - A change of a slider writes nothing at once. The write of step 2 includes it.
  - A change of the GUI scale by the Ctrl wheel (MENU-SCALE-003) writes nothing at once. The
    write of step 2 includes it.
  - The close of the pause screen writes nothing.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

### MENU-SAVE-002: Stop of the client

- **Observer:** the options file, as the client reads it at the next start.
- **Inputs:** a stop of the client, and the screen that is open at that moment.
- **Behavior:**
  1. At a stop of the client, the client removes the screen that is open.
  2. When that screen is the options screen or an option sub-screen, MENU-SAVE-001, step 2,
     writes the options file.
  3. The stop of the client does not write the options file at another moment.
- **Postconditions:**
  - The write of step 2 occurs also when no option changed. The client does not compare the
    options with the content of the file.
  - With the options screen or an option sub-screen open, the file gets each change that waits
    for MENU-SAVE-001, step 2. Examples: a change of a slider, and a change by the Ctrl wheel.
  - With no such screen open, the stop writes nothing. The title screen is not such a screen.
    Thus "Quit Game" (`client-title-screen.md`, TITLE-QUIT-001) writes nothing. The last button
    of the pause screen (MENU-PAUSE-006, step 5) is not a stop of the client and writes nothing.
  - After a stop of the client, the file holds the last value of each option of section 4.
    MENU-SAVE-003 states the exception.
- **Edge cases:** the client removes only the screen that is open. When an option sub-screen is
  open, the options screen was removed when the sub-screen opened. Thus a stop writes the file
  one time at most.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

### MENU-SAVE-003: A write that fails

- **Observer:** the player, and the options file as the client reads it at the next start.
- **Inputs:** a write of the options file (MENU-SAVE-001, MENU-SAVE-002) that the client cannot
  complete. For example, the file is read-only, its directory does not exist, or the disk is
  full.
- **Behavior:**
  1. The client does not try the write again. No timer and no later attempt exists for it.
  2. The options in memory keep their new values. Each change applies as section 4 states, also
     when its write fails.
  3. The client shows no message. Each screen acts as after a write that succeeds. For example,
     "Done" opens the parent screen.
  4. The next write occurs at the next moment of MENU-SAVE-001 or MENU-SAVE-002. Each write
     stores the value that each option has in memory at that moment.
- **Postconditions:**
  - When a later write succeeds, the file holds the value that each option has in memory at that
    moment. For the option of the failed write, this is the value of that change, or a later
    value when the option changed again.
  - When no later write succeeds, the next start gets the values that the file holds. These are
    the old values when the client could not open the file. They are the result of MENU-SAVE-004
    when the write failed after the open, and that result can hold the change.
  - When the client cannot open the file, the file keeps the content that it had before the
    write. A read-only file is an example.
  - When the write fails after the client opened the file, the file holds the result of
    MENU-SAVE-004. A full disk is an example.
- **Edge cases:** the log of the client is not an observer of this rule. The reference writes an
  error line to its log when it cannot open the file. It writes no line when the write fails
  after the open. An implementation can write a line for each write that fails.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

### MENU-SAVE-004: A write that stops before its end

- **Observer:** the options file, as the client reads it at the next start.
- **Inputs:** a write of the options file that stops before its end. For example, the process
  ends, the computer loses power, or the disk becomes full.
- **Behavior:**
  1. The client writes the new content into the options file itself. It uses no other file: no
     temporary file, no copy of the old content and no rename.
  2. When the write starts, the file loses its old content. Then the new content goes into the
     file from its first line to its last line.
  3. The client does not wait until the disk holds the content.
- **Postconditions:**
  - After a write that stops before its end, the file is empty or holds the first part of the
    new content. The old content is lost, and no other file holds it.
  - The last line in the file can be cut. Its value can then differ from the value in memory.
  - At the next start, the client reads the options that the file holds. Each other option has
    its default value.
  - Because of step 3, a loss of power soon after a write can also leave the file empty or cut.
- **Edge cases:** a write that cannot open the file does not change the file (MENU-SAVE-003).

Provenance: `source_suggested`. Kind: semantic. Confidence: medium for steps 1 and 2, low for the
content after a loss of power.

---

## 7. Screen properties

### MENU-PROP-001: Properties of the screens of this document

- **Behavior:** these are the properties that `client-widget.md`, section 16, items 4 and 5,
  leave open:

| Screen | In-game screen | Own background | Separators | Re-arrange (WID-SCR-003) | Tab order group | Sliders that wait |
|--------|----------------|----------------|------------|--------------------------|-----------------|-------------------|
| Pause screen | no | no | none | builds its widgets again | 0 | none |
| Pause screen with no menu | no | yes | none | builds its widgets again | 0 | none |
| Options screen | no | no | none | keeps its widgets | 0 | none |
| "Video Settings" | no | no | of the list (LIST-BG-002) | keeps its widgets | 0 | vanilla: Biome Blend, Render Distance, Simulation Distance |
| "Accessibility Settings" | no | no | of the list (LIST-BG-002) | keeps its widgets | 0 | none |

- **Postconditions:**
  - Each screen of this document, except the pause screen with no menu, draws the background of
    WID-SCR-004, step 3. In a world, that is the blur of WID-SCR-005 and then the texture
    `inworld_menu_background.png`.
  - The pause screen and the options screen draw no separators of WID-SCR-006.
  - No screen of this document names an initial widget (WID-FOC-002, step 1).

Provenance: `source_suggested`. Kind: layout. Confidence: medium.

---

## 9. Intentional deviations

### MENU-DEV-001: The last button of the pause screen opens the title screen after a server

- **Rule:** MENU-PAUSE-006, step 5.
- **Reference:** the client leaves the world. After a local world it shows the title screen.
  After a server it shows the list of multiplayer servers (MENU-PAUSE-005).
- **Visible to the client:** yes, after "Disconnect" only. mcrs has no server list
  (`client-title-screen.md`, TITLE-DEV-004).
- **Test:** a differential test compares the screen after "Save and Quit to Title". It does not
  compare the screen after "Disconnect".

### MENU-DEV-002: The screens show only the widgets of mcrs

- **Rule:** MENU-PAUSE-006, MENU-OPT-003, MENU-VID-002, MENU-ACC-002.
- **Reference:** each screen shows all the widgets of MENU-PAUSE-003, MENU-OPT-002,
  MENU-VID-001 and MENU-ACC-001.
- **Visible to the client:** yes. The screens have fewer widgets, and the layout rules place the
  other widgets at other positions.
- **Test:** a differential test compares the bounds of each widget of mcrs with the rules of
  the rules of MENU-PAUSE-006, MENU-OPT-003, MENU-VID-002 and MENU-ACC-002. It does not compare them with a vanilla capture.

### MENU-DEV-003: The Clouds button has two values

- **Rule:** MENU-VAL-005, step 4.
- **Reference:** three values: OFF, Fast and Fancy.
- **Visible to the client:** yes. The caption shows only OFF and one vanilla value.
- **Test:** a differential test compares only those two values.

### MENU-DEV-004: The GUI Scale button follows the window size

- **Rule:** MENU-SCALE-002, step 2.
- **Reference:** the button gets its list of values one time, when the screen builds it. The
  list keeps the old `max` after the window becomes smaller while "Video Settings" is open.
  The player can then select a value above the new `max`. The client stores `max`, but the
  caption shows the selected value.
- **Visible to the client:** yes, only after the window becomes smaller while "Video Settings"
  is open. In mcrs the caption agrees with the stored value.
- **Test:** a differential test does not compare the GUI Scale caption after a change of the
  window size while "Video Settings" is open.

### MENU-DEV-005: The stop of the client writes only a change that waits

- **Rule:** MENU-SAVE-002.
- **Reference:** the rule. The stop writes the file when the options screen or an option
  sub-screen is open, also when no option changed. With another screen open or none, the stop
  writes nothing.
- **mcrs:**
  1. At a stop of the client, mcrs lets a write that still runs come to its end.
  2. Then mcrs writes the file when a change waits for its write, or when the last write that
     ended before the stop failed (MENU-DEV-006). MENU-DEV-011, step 3, states when a change
     waits. A change of a slider that the player still holds is an example. The screen that is
     open has no effect.
  3. When no change waits and no write that ended before the stop failed, the stop writes
     nothing. The removal of the options screen or of an option sub-screen at the stop does not
     write the file.
  4. When the write of step 1 fails, it does not count as a failed write for step 2. When the
     write of step 2 fails, mcrs does not try it again.
- **Reason:** when no write failed, the file already holds each change that does not wait. A
  write of the same values at the stop adds nothing for the next start.
- **Visible to the client:** no, in normal play. After a stop, the file holds the last value of
  each option, as in the reference. The time of the file can differ. MENU-DEV-006 states the
  result after a write that failed.
- **Test:** a differential test does not compare the time of the file after a stop.
  It compares the values in the file.

### MENU-DEV-006: A write that failed occurs again at the stop

- **Rule:** MENU-SAVE-003, step 1.
- **Reference:** the client does not try a write that failed again. A later write of
  MENU-SAVE-001 or MENU-SAVE-002 that succeeds stores the value that each option has at that
  moment. With no such write, the file holds what the postconditions of MENU-SAVE-003 state:
  the old content, or the result of MENU-SAVE-004.
- **mcrs:**
  1. mcrs keeps the fact that the last write failed.
  2. At the stop of the client, mcrs writes the file once more (MENU-DEV-005, step 2), with any
     screen open or none. A write that fails during the stop is not tried again (MENU-DEV-005,
     step 4).
  3. mcrs does not try the write again on a timer or on each frame.
  4. A later write that succeeds clears the fact of step 1.
  5. mcrs writes a warning to its log for each write that fails. The log is not an observer
     (MENU-SAVE-003, edge cases).
  6. Steps 2 and 3 of MENU-SAVE-003 apply to mcrs. Step 4 applies with the moments of
     MENU-DEV-011 and MENU-DEV-005 in place of MENU-SAVE-001 and MENU-SAVE-002.
- **Reason:** without the write at the stop, the player loses a change that the screens showed
  as applied.
- **Visible to the client:** yes, after a write that failed, when the write at the stop
  succeeds. At the next start, mcrs has the last value of each option. The reference has the
  values that its file holds: the old values, or the result of MENU-SAVE-004, which can hold a
  part of the new values.
- **Test:** a differential test does not compare the options at the next start after a write
  that failed.

### MENU-DEV-007: The options file holds the old or the new content whole

- **Rule:** MENU-SAVE-004.
- **Reference:** the client writes into the options file itself and does not wait for the disk.
  After a write that stops before its end, the file is empty or cut. At the next start, each
  option that the file does not hold gets its default value.
- **mcrs:**
  1. mcrs writes the new content to a second file beside the options file.
  2. mcrs waits until the disk holds the content of the second file.
  3. mcrs then renames the second file over the options file.
  - After a write that stops before its end, the options file holds the old content whole or
    the new content whole. The second file can stay with a part of the new content. The next
    write replaces it.
  - A write that fails at a step does not change the options file. Thus the last postcondition
    of MENU-SAVE-003 does not apply to mcrs.
- **Reason:** the native client of mcrs refuses to start on an options file that it cannot read.
  The game gives each missing option its default value.
- **Visible to the client:** yes, only after a crash, a kill of the process or a loss of power
  during a write. mcrs starts with the old or the new options. The reference can start with
  default values.
- **Test:** a differential test does not compare the file after a write that stops before its
  end. Because of the rename, a read-only options file in a
  writable directory can let a write succeed. A test of MENU-SAVE-003 against mcrs makes the
  directory read-only in place of the file.

### MENU-DEV-008: The range and the default of Render Distance

- **Rule:** MENU-VAL-007, step 3; MENU-VAL-008, step 3; the edge case of MENU-DIST-004.
- **Reference:** the range is [2, 32], or [2, 16] with a small heap of the Java runtime. The
  default is 12. Each vanilla server clamps its server view distance to [2, 32]. The largest
  Simulation Distance is 32, or 16 with a small heap.
- **mcrs:**
  1. The range is [2, 96]. The default is 96.
  2. The server of mcrs clamps its server view distance to [2, 96]. In a local world, the view
     of a player can thus reach 96 columns. The load level from player tickets uses the same
     clamp (`block-simulation.md`, B.4, DEV-10).
  3. The largest Simulation Distance is 32 on each client (MENU-VAL-008, step 3).
- **Reason:** mcrs sets the range, the default and the largest Simulation Distance itself. mcrs does not run in a Java runtime, so no condition on a heap applies.
- **Visible to the client:** yes. The slider of mcrs goes to 96, and a new client starts with
  96. A vanilla server clamps the request of 96 to its own server view distance
  (MENU-DIST-003).
- **Test:** a differential test does not compare the range, the default, or a view with a
  distance above 32.

### MENU-DEV-009: Fullscreen covers the primary monitor

- **Rule:** MENU-DISP-004.
- **Reference:** the borderless window covers the monitor that holds the window. With
  "Exclusive Fullscreen" ON, the window takes an exclusive video mode.
- **mcrs:** the borderless window always covers the primary monitor. mcrs has no exclusive
  fullscreen.
- **Reason:** the window system of mcrs does not find the monitor that holds the window.
- **Visible to the client:** yes, only with more than one monitor, when the window is not on the
  primary monitor.
- **Test:** a differential test uses one monitor, or it does not compare the monitor that the
  window covers.

### MENU-DEV-010: VSync is OFF by default

- **Rule:** MENU-VAL-010, step 2.
- **Reference:** the default of VSync is ON.
- **mcrs:** the default is OFF. A client with no options file, or with no value of VSync in
  it, starts with VSync OFF.
- **Reason:** mcrs starts with VSync OFF by design.
- **Visible to the client:** yes, at the first start of the client. The frame rate is not bound
  to the refresh rate of the monitor, and the image can tear (MENU-DISP-002).
- **Test:** a differential test writes the value of VSync into the options file before it
  compares. It does not compare the default.

### MENU-DEV-011: The options file and `client_information` follow the stored options

- **Rule:** MENU-SAVE-001; steps 2, 3 and 5 and the first two postconditions of MENU-DIST-002;
  the last postcondition of MENU-DIST-004, of MENU-SUB-002 and of MENU-SCALE-003; the
  postconditions of MENU-OPT-001; the moments of MENU-SAVE-003, step 4. `client-controls.md`,
  CTRL-DEV-002, applies this entry to Sensitivity.
- **Reference:** the rules. The client writes the options file at the moments of MENU-SAVE-001.
  A change of a slider and a change by the Ctrl wheel wait for the removal of the options screen
  or of an option sub-screen. In the play state, the client sends `client_information` at the
  moments of MENU-SAVE-001 and MENU-SAVE-002 when the information changed (MENU-DIST-002). The
  first such moment always sends it.
- **mcrs:**
  1. After each change of the stored options, mcrs writes the options file. The write stores the
     value of each option at the start of the write.
  2. The write starts in the first frame in which the left button is up and no other write of
     the options file runs. This can be the frame of the change.
  3. Until that frame, the change waits. Each change that waits goes into the next write. Thus a
     drag that changes an option many times causes one write.
  4. The removal of a screen writes nothing. Examples: the close of the options screen or of an
     option sub-screen, the open of an option sub-screen, and the close of the pause screen.
     MENU-DEV-005 states the stop of the client.
  5. The table gives the moments for each input. "At once" means that the write starts in the
     frame of the change, when step 2 lets it.

| Input | Change of the stored options | Start of the write |
|-------|------------------------------|--------------------|
| Activation of a cycle button by a press of the left button (WID-CYC-002) | at the press | at the release of the left button |
| Activation of a cycle button by an activation key, or a wheel event on the button | at the key or at the wheel event | at once |
| Drag of a slider that applies at once (WID-SLD-002; WID-SLD-007, step 1) | at the press and at each move | one write, at the release of the left button |
| Key step on a slider that applies at once, in change mode (WID-SLD-003, WID-SLD-005) | at each key | at once |
| Slider that waits (WID-SLD-007, step 2) | at the store: the first frame at least 600 ms after the last change of the pending value, or the close of the screen (MENU-SUB-002, step 1) | at once when the left button is up at the store; else at the release of the left button |
| Ctrl wheel on "Video Settings" (MENU-SCALE-003) | at the wheel event | at once |
| Key "Toggle Fullscreen" (MENU-DISP-005) | at the press of the key | at once |

  6. Each other change of the stored options acts in the same way. An example is a change of
     Fullscreen by the system (MENU-DISP-003, step 6).
  7. In the play state, the client sends `client_information` (play, serverbound 14) in each
     frame in which the client information made from the stored options differs from the last
     `client_information` that the client sent, in the configuration state or in the play state.
     The left button and a write that runs do not delay this. The field "view distance" of that
     client information holds the value `p` of MENU-DEV-014, step 4.
  8. Step 7 applies from the first frame of the play state. Thus, after a change of the stored
     options while the connection is not in the play state, the client sends one
     `client_information` in the first frame of the play state only when the client information
     made from the stored options then differs from the last `client_information`. A change of
     an option that is not in the client information, for example Sensitivity, sends nothing.
     When a value changes and then becomes equal to the value of the last `client_information`
     again before the play state starts, the client sends nothing.
  9. When the client information is equal to the last `client_information`, the client sends
     nothing. This applies to the start of the play state, a write of the options file, the
     removal of a screen and the stop of the client.
  10. Steps 1 and 4 of MENU-DIST-002 apply to mcrs in the configuration state. Step 1 states
      what the client sends in that state. MENU-DEV-014 replaces step 4 in the play state.
  11. Render Distance is the only option of mcrs in the client information. Its slider applies at
      once (MENU-DEV-014). A larger view distance goes in the frame of its change. A smaller view
      distance goes after a wait of 600 ms.
- **Postconditions in mcrs:** these replace the postconditions of the rules of the field "Rule"
  that name "Done", the removal of a screen or a write that waits.
  - A drag of Render Distance sends each value above the last sent view distance in the frame of
    its change. It sends a smaller value 600 ms after the last change. MENU-DEV-014 gives an
    example.
  - "Done" and Escape send nothing. A smaller value that waits goes at the end of its wait, also
    after the close of the screen.
  - A drag of Render Distance that ends at its start value writes the options file one time, at
    the release. When the drag went above the last sent view distance, the client sends the start
    value at the end of the wait. Else it sends nothing.
  - A press of a cycle button sends nothing. No option of a cycle button is in the client
    information.
  - In a local world, when the host raises `o`, the client sends the new value in the frame of
    the change. The new columns arrive after the next tick of the server (MENU-DIST-004).
  - After a change of Render Distance while the connection is not in the play state, a larger
    stored value goes in the first frame of the play state. A smaller stored value goes in the
    first frame of the play state at least 600 ms after its last change. When the stored value
    is equal to the value of the last `client_information`, nothing goes.
  - After a drag of FOV, the write starts at the release. The close of the options screen then
    writes nothing.
  - A change by the Ctrl wheel writes the options file at once.
- **Reason:** The stored options are one state. The options
  file and the server follow that state, with work in proportion to the change. A write does not
  wait for the removal of a screen. The reference writes a change of a slider only at the removal
  of a screen. After a crash or a kill of the process, the options file holds the options of the
  last write that came to its end. A change that still waited (steps 2 and 3) is lost. The wait of
  a smaller view distance (MENU-DEV-014) and the comparison with the last `client_information`
  put a limit on the traffic to the server.
- **Visible to the client:** yes.
  - The time of the options file differs. A crash or a kill of the process can occur while the
    options screen or an option sub-screen is open. Then mcrs starts with the options of the last
    write that came to its end. A change that still waited for the release of the left button or
    for a write that ran is lost. The reference starts with the values of its last write.
  - A server gets a larger view distance in the frame of the change, and a smaller one 600 ms
    after its last change (MENU-DEV-014). The reference sends it at the next moment of
    MENU-SAVE-001, for example at "Done". Thus in mcrs, the view of the player changes while
    the screen is open.
  - A server gets no `client_information` in the play state while the client information of
    step 7 is equal to the last `client_information`. The reference sends one at the first moment of
    MENU-SAVE-001 in the play state.
  - After a change of Render Distance outside the play state, a server gets the new value in the
    first frame of the play state, or after the wait of a smaller value (MENU-DEV-014). This
    occurs only when that value differs from the value of the last `client_information`. The
    reference sends it at the first moment of MENU-SAVE-001 in the play state.
- **Test:** a differential test does not compare the time of the options file. It does not
  compare the moments of `client_information` in the play state. It compares the values in the file after the left button is up and each write
  ended. It compares the view distance of the last `client_information` after the close of the
  screen and at least 600 ms after the last change of each slider. A conformance test of mcrs
  uses the moments of this entry.

Provenance: `design`. Kind: semantic for the options file, wire for `client_information`.
Confidence: high.

### MENU-DEV-012: mcrs sees a change of fullscreen by the system only with a change of size

- **Rule:** MENU-DISP-003, step 6, which MENU-DISP-004, step 3, applies to mcrs. After such a
  change: MENU-DISP-005 and MENU-SAVE-001, step 3.
- **Reference:** the rule. The option takes each change of the fullscreen state by the system.
  The client writes the options file, and an open "Video Settings" shows the new value.
- **mcrs:**
  1. The client reads the fullscreen state of the window only at these times:
     - in each frame from a change of the window size until 2 s after that change;
     - in each frame after a switch that the client starts, until 2 s pass with no change of
       the window size.
  2. When a read gives a state that differs from the option, the option takes that state at
     once. The rest of MENU-DISP-003, step 6, then applies.
  3. Thus the client does not see a change of the fullscreen state by the system that does not
     change the window size. The option keeps its old value until the next change of the window
     size or the next switch.
  4. While the option keeps its old value, the options file and the Fullscreen button of an
     open "Video Settings" show the old value.
  5. While the option keeps its old value, a press of "Toggle Fullscreen" sets the option to the
     state that the window already has. The window does not change. The Fullscreen button shows
     the other value, which is now the state of the window.
  6. The next press switches the window as MENU-DISP-005 states.
- **Reason:** The window library of mcrs sends no message
  for a change of the fullscreen state. A read in each frame is a system that runs in each frame
  with no condition. The project keeps each system of an empty frame behind a condition. The
  case is rare, and it does not justify the cost of a read in each frame.
- **Visible to the client:** yes, only on a system that changes the fullscreen state with no
  change of the window size. On macOS, Windows and X11, a switch between a window and a
  borderless window over a monitor changes the window size. There, the case needs a window that
  already has the size of the monitor. A compositor of Wayland can change the state with no
  change of the size. The player then sees the old value of Fullscreen, and the first press of
  "Toggle Fullscreen" does not change the window.
- **Test:** a differential test changes the fullscreen state by the system together with a
  change of the window size. Else it does not compare the option, the options file or the
  Fullscreen button after a change by the system with no change of the size.

### MENU-DEV-013: A change of Improved Transparency does not build the chunk meshes again

- **Rule:** MENU-VAL-012, step 4.
- **Reference:** each change of Improved Transparency builds each chunk mesh again, as a change
  of Smooth Lighting does (MENU-VAL-004, step 3).
- **mcrs:** the world keeps its chunk meshes. The new value shows in the next frame.
- **Reason:** the rules of `client-fog.md` that the option selects change only how the client
  draws a frame. They do not change the content of a chunk mesh.
- **Visible to the client:** yes. In vanilla, the chunk meshes build again over some frames
  after a change. In mcrs,
  the world shows only the effect of the option.
- **Test:** after a change of the option, a differential test compares the frames only after
  each chunk mesh of the reference is built again.

### MENU-DEV-014: Render Distance applies at once, and a smaller value goes to the server later

- **Rule:** MENU-VAL-007, step 6; MENU-DIST-001, step 2, for a change of `o` by the slider; step
  4 in the play state and the first postcondition of MENU-DIST-002; the last postcondition of
  MENU-DIST-004. MENU-DEV-011, steps 7 and 11, use this entry.
- **Reference:** the slider of Render Distance waits (WID-SLD-007, step 2). It stores `o` in the
  first frame at least 600 ms after the last change, or at the close of the screen. The drawn world
  and the render-distance fog change only then. The client sends `o` at a moment of
  MENU-SAVE-001.
- **mcrs:**
  1. The slider of Render Distance applies at once (WID-SLD-007, step 1). Each change of the
     slider changes `o`. Render Distance has no pending value.
  2. The image of the frame in which `o` changes uses the new `r` of MENU-DIST-001. This
     applies to the draw test, the far plane and the render-distance fog. No image with the old
     `r` follows the change.
  3. A drag causes one write of the options file, at the release of the left button
     (MENU-DEV-011, step 5).
  4. Let `s` be the view distance of the last `client_information` that the client sent, in the
     configuration state or in the play state. In each frame of the play state, the view
     distance to send `p` is:
     - `o`, when `o` ≥ `s`;
     - `o`, when `o` < `s` and at least 600 ms passed since the last change of `o`;
     - `s` in each other case.
  5. The field "view distance" of the client information of MENU-DEV-011, step 7, holds `p`.
     Thus the client sends a value above `s` in the frame of its change. It sends a value below
     `s` in the first frame at least 600 ms after the last change of `o`.
  6. Each change of `o` starts the wait again. This applies also to a change to a value that is
     still below `s`.
  7. A value above `s` goes at once, also while a value below `s` waits. Then no value waits.
     When `o` becomes equal to `s` again, nothing goes and no value waits.
  8. The client sends at most one `client_information` in a frame. When the pointer passes over
     several values in one frame, only the value of that frame goes.
  9. The left button, a write that runs, "Done" and Escape do not change these moments. The close
     of the screen does not send a value that waits.
- **Postconditions in mcrs:**
  - This example is on a server with `v` = 32. Before the drag, `o` = 12 and `s` = 12. The
    player drags the handle from 12 to 16, then down to 10, and releases it. The pointer passes
    over one value in each frame. `T` is the time of the change to 10.

| Frame | Input | `o`, and `r` of the image | `client_information` | Options file |
|-------|-------|---------------------------|----------------------|--------------|
| 1 | press on the handle | 12 | none | none |
| 2 to 5 | moves to 13, 14, 15, 16 | 13, 14, 15, 16 | one in each frame: 13, 14, 15, 16 | none |
| 6 to 11 | moves to 15, 14, 13, 12, 11, 10 | 15 to 10 | none: each value is below `s` = 16 | none |
| 12, at `T` + 200 ms | release | 10 | none | one write starts, with 10 |
| first frame at or after `T` + 600 ms | none | 10 | one, with 10 | none |

  - In that example, the server takes the last of the values 13 to 16 at each of its ticks
    during the drag (MENU-DIST-003). It sends the new columns. At its next tick after the
    `client_information` with 10, it sends `forget_level_chunk` for each column outside the view
    of `d` = 10. From frame 11 to that tick, the client draws only `r` = 10 and keeps the far
    columns.
  - When the release comes later than `T` + 600 ms, the value 10 goes before the release.
  - A drag from 12 to 16, then to 10 and then to 14 sends 13 to 16 as in the table. Then it
    sends 14 in the first frame at least 600 ms after the change to 14. It sends no 10.
  - A drag from 12 to 16, then to 10 and then to 18 sends 13 to 16 as in the table. Then it
    sends 17 and 18 in the frames of their change. Nothing goes later.
  - A drag from 12 to 10 and back to 12 sends nothing. It writes the options file one time, at
    the release.
- **Reason:** The render-distance fog hides the far
  columns at once, so the server can drop them later. A larger value must reach the server at
  once, so that the columns load while the slider moves. A drag that goes down and up again
  does not make the server drop and send the same columns again.
- **Visible to the client:** yes.
  - The drawn world and the fog follow the slider during a drag. In the reference, they change
    600 ms after the last move, or at "Done".
  - A server gets a value above `s` in the frame of the change, while the screen is open. A drag
    can send many `client_information`, at most one in each frame. The reference sends one, at
    a moment of MENU-SAVE-001.
  - A server gets a value below `s` 600 ms after the last change of `o`, also after the close of
    the screen.
  - In a local world, the server takes the stored `o` at the end of each tick (MENU-DIST-004).
    Thus each player of that world gets `set_chunk_cache_radius` for the values that `o` has at
    the ends of the ticks of a drag. A smaller `o` lowers `V`, and thus the view of the host, at
    the next tick. Section 10, item 1, asks if this is correct.
- **Test:** a differential test does not compare the images or the packets during a drag of
  Render Distance, and in the 600 ms after the last change of `o`. It compares the image and the
  view distance of the last `client_information` after that time. A conformance test of mcrs
  uses the moments of this entry and the example of the postconditions.

Provenance: `design`. Kind: semantic for the image, wire for `client_information`. Confidence:
high.

### MENU-DEV-015: Escape that closes the pause screen with no menu is a use of the debug modifier

- **Rule:** a press of Escape that opens the pause screen with no menu, or that closes it, while
  the debug modifier is down, counts as a use of the debug modifier. Thus the next release of
  the debug modifier does not show or hide the debug screen. MENU-PAUSE-007, step 4, and
  MENU-PAUSE-010, step 5, apply this rule.
- **Reference:** a press of Escape that the open screen takes is not a use of the debug
  modifier. The result depends on the release of the debug modifier between the open and the
  close:
  - The player holds the debug modifier, presses Escape two times, and then releases the debug
    modifier. The debug screen does not change, because the press that opened the screen counts.
  - The player opens the screen, releases the debug modifier, and then presses the debug
    modifier and Escape again. At the release after the close, the debug screen shows or hides.
- **Reason:** the same chord must give the same result. A player who closes the pause with the
  chord that opened it does not ask for the debug screen.
- **Visible to the client:** yes. In the second case, the debug screen keeps its state in mcrs.
  In the reference, it shows or hides.
- **Bug reference:** none.
- **Test:** a differential test does not compare the debug screen after a close with the debug
  modifier down.

---

## 10. Unresolved

1. **The dialog button of the pause screen** (MENU-PAUSE-006; `dialog.md`, DLG-TAG-001). The
   mcrs subset holds only the children 1, 6 and 8 of MENU-PAUSE-003. DLG-TAG-001 adds child 5,
   the button that opens a server dialog, to the vanilla grid. Does the mcrs subset show child 5
   when DLG-TAG-001 chooses a dialog? If it does, which row does it take, and which positions of
   the postconditions of MENU-PAUSE-006 change?
