# Generation stages: neighbour needs and release of stage data

Version: see `assets/minecraft/version.json`.

This document states the statuses of world generation, the statuses that each step needs around
its column, and the columns that each step writes. It then states how long the stage data of a
column must stay, and what stays after a release. What each step computes is outside this
document. The save layout of a column is in `persistence.md`, SAVE-CHUNK-001. The noise biome
container is in `section-biomes.md`, BIO-SEC-001.

## 0. Conventions

### 0.1 Terms

- **Column**: the 16 × 16 block columns of one chunk, from the bottom to the top of the dimension.
- **Distance**: the distance between the columns `(x1, z1)` and `(x2, z2)` is
  `max(|x1 − x2|, |z1 − z2|)`. "Within `r` of a column" means at a distance of `r` or less. A
  column is within `0` of itself.
- **Status**: one of the ids of GEN-STG-001. "Status A is below status B" refers to the order of
  GEN-STG-001.
- **Step**: the generation work that takes a column from the status before a status `T` to the
  status `T`. "The step `T`" names the step by the status that it makes.
- **Reached status**: the last status whose step the world generator completed for a column. A
  column that the save holds as full has the reached status `minecraft:full`.
- **World generator**, **interest**: as `persistence.md`, section "Terms", defines them.
- **Saved column**: a column that the save holds at the status `minecraft:full`.
- **Target status**: the status that the world generator must make for a column (GEN-STG-004).
- **Demanded column**: a column that has a target status.
- **Stage data**: the data of a column that a step can read or write through a row of
  GEN-STG-002. "The stage data of `N` for `S`" is the data of `N` that a step reads when its row
  names the status `S`.
- **Release**: the world generator no longer holds stage data in a form that a step can read.
- **Content of a column**: the blocks, block entities, biomes, structures and heightmaps of a full
  column.

### 0.2 Provenance and confidence

The labels of `registry.md`, section 0.3, apply. The kinds of rule are those of `README.md`,
section "Semantics, not accidents".

### 0.3 ID prefixes

| Prefix | Subject |
|--------|---------|
| `GEN-STG` | statuses, neighbour needs, target statuses, release of stage data |
| `GEN-DEV` | intentional deviations of this document |

---

## 1. Statuses and steps

### GEN-STG-001: The statuses

- **Observer:** a save file. The key `status` of a column record holds one of these ids
  (`persistence.md`, SAVE-CHUNK-001).
- **Behavior:** world generation has these statuses, in this order:

| Index | Status |
|-------|--------|
| 0 | `minecraft:empty` |
| 1 | `minecraft:structure_starts` |
| 2 | `minecraft:structure_references` |
| 3 | `minecraft:noise_biomes` |
| 4 | `minecraft:biomes` |
| 5 | `minecraft:terrain` |
| 6 | `minecraft:features` |
| 7 | `minecraft:initialize_light` |
| 8 | `minecraft:light` |
| 9 | `minecraft:spawn` |
| 10 | `minecraft:full` |

- A column gets the statuses in this order. The step `T` starts only when the reached status of
  the column is the status before `T`.
- The status `minecraft:empty` holds no generated data.
- The world generator delivers a column to the world only at `minecraft:full`.

Provenance: `source_suggested_black_box_confirmed` for the ids and their order. The registry
`minecraft:chunk_status` of `assets/mcrs/reports/registries.json` gives these ids the protocol ids
0 to 10 in this order. `source_suggested` for the other items. Kind: semantic. Confidence: medium.

### GEN-STG-002: What each step needs from the columns around it

- **Observer:** a player and a save file. A result that crosses a column border is the same on
  both sides of the border. For example, a tree whose leaves cross a border is whole in both
  columns.
- **Behavior:** a step `T` of a column `C` has the rows of this table. Before the step starts,
  each column within `r` of `C` has the status `S` or a later status. The step reads the stage
  data of those columns for `S`.
- The step writes blocks only into the columns within its write radius.

| Step `T` | Status `S` | Radius `r` | Block write radius |
|----------|------------|------------|--------------------|
| `minecraft:structure_starts` | none | none | none |
| `minecraft:structure_references` | `minecraft:structure_starts` | 8 | none |
| `minecraft:noise_biomes` | none | none | none |
| `minecraft:biomes` | `minecraft:noise_biomes` | 1 | none |
| `minecraft:terrain` | `minecraft:structure_starts` | 8 | 0 |
| `minecraft:features` | `minecraft:terrain` | 1 | 1 |
| `minecraft:features` | `minecraft:structure_starts` | 8 | 1 |
| `minecraft:initialize_light` | none | none | none |
| `minecraft:light` | `minecraft:initialize_light` | 1 | none |
| `minecraft:spawn` | `minecraft:features` | 1 | none |
| `minecraft:full` | none | none | none |

- Each step also reads the stage data of `C` itself for the status before `T`.
- A write radius of 0 means that the step writes blocks only into `C`. "None" means that the step
  writes no blocks.
- The step `minecraft:features` writes blocks into each column within 1 of `C`. Thus a column at
  `minecraft:terrain` can hold blocks from the step `minecraft:features` of a neighbour.
- The step `minecraft:noise_biomes` needs no column around it. GEN-DEV-003 records the difference
  from the game.
- GEN-STG-009 states which content of a neighbour a step reads.
- The step `minecraft:light` changes light, not blocks. It can change the light of each column
  within 1 of `C`.
- The noise biomes of a column stay until its own step `minecraft:features` (BIO-SEC-001). At that
  time, each column within 1 of it is at `minecraft:terrain` or later. Thus each of them completed
  its step `minecraft:biomes`.

Provenance: `source_suggested_black_box_confirmed` by GEN-E1 (section "Experiments") for the rows
of the steps `minecraft:structure_references`, `minecraft:biomes` and `minecraft:light`, and for
the row of `minecraft:features` with the status `minecraft:terrain`. A change of one of these rows
changes the ring of GEN-STG-003. GEN-E1 also confirms that a column at `minecraft:terrain` holds
blocks from the step `minecraft:features` of a neighbour. `source_suggested` for the other rows,
because GEN-E1 gives the same ring with other values there. `source_suggested` for the block write
radius. Kind: semantic. Confidence: medium.

### GEN-STG-003: The ring around a full column

- **Observer:** a save file of the game. The game makes some columns full and generates the
  columns around them. Let `d` be the distance of a column record to the nearest full column. Then
  the record holds the status of this table for `d`, or a later status.
- **Behavior:** a column reaches `minecraft:full` only when each column at the distance `d` has
  the status of this table or a later status. A column farther than 11 needs no status.

| Distance `d` | Least status |
|--------------|--------------|
| 1 | `minecraft:initialize_light` |
| 2 | `minecraft:terrain` |
| 3 | `minecraft:noise_biomes` |
| 4 to 11 | `minecraft:structure_starts` |

- The table follows from GEN-STG-002 and GEN-STG-004. It has no data of its own. A conflict
  between this table and GEN-STG-002 is a defect of this table.

Provenance: `source_suggested_black_box_confirmed` by GEN-E1 (section "Experiments"). Kind:
semantic. Confidence: high.

### GEN-STG-004: Target statuses

- **Observer:** a user of the library. The world generator makes a column to its target status.
- **Behavior:** the target status of a column is the highest status that these items give it:
  1. The world generator answers a read of a column (`persistence.md`, SAVE-COLUMN-005). When the
     save has no saved column at that position, the column gets the target `minecraft:full`.
  2. A column `C` has the target `T`. Let `U` be a step up to `T`, with a row `(S, r)` in
     GEN-STG-002. Then each column within `r` of `C` gets the target `S`.
- A column with no target status is not a demanded column.
- A saved column has the reached status `minecraft:full`. Item 2 never makes the world generator
  run a step of a saved column.
- The target status of a column can go up when the interest grows. It can go down when the
  interest shrinks.

Provenance: `source_suggested_black_box_confirmed` by GEN-E1 (section "Experiments") for item 2.
In GEN-E1, each record holds the status that item 2 gives it from the full columns. `design` for
item 1, because it follows from the persistence rules of mcrs. Kind: semantic. Confidence: medium.

### GEN-STG-005: A saved column beside a new column

- **Observer:** a player. A tree of a new column at the border of a saved column can place leaves
  in the saved column.
- **Behavior:** a saved column `N` is within `r` of a column `C` that the world generator makes.
  - For each row of GEN-STG-002, the stage data of `N` is the current content of `N`.
  - The step `minecraft:features` of `C` writes blocks into `N` when `N` is within 1 of `C`.
  - A write into `N` changes the content of `N`. The world then holds `N` as a changed column.
- This document releases no data of a saved column. `persistence.md` states when a saved column
  leaves memory.
- A column that the world generator makes again beside a saved column is the case of
  `persistence.md`, SAVE-COLUMN-006, item 3. This document does not change that case. GEN-STG-010
  states its writes into a full column: the world generator drops them.

Provenance: `source_suggested`. Kind: semantic. Confidence: medium.

### GEN-STG-009: The content that a step reads

- **Observer:** a player and a save file. The content of each full column depends only on the
  seed, the data pack and the position of the column. The order of the steps of two columns does
  not change it.
- **Behavior:** a step reads the stage data of a neighbour `N` for the status `S` of its row. That
  stage data is the content of `N` when `N` reached `S`. It holds no result of a later step.
- The step `minecraft:features` runs in four phases. A decoration step of the biome field
  `features`, and a structure by its field `step`, belong to one phase:

| Phase | Decoration steps |
|-------|------------------|
| 1 | `raw_generation`, `lakes`, `local_modifications`, `underground_structures`, `surface_structures`, `strongholds` |
| 2 | `underground_ores`, `underground_decoration`, `fluid_springs` |
| 3 | `vegetal_decoration` |
| 4 | `top_layer_modification` |

- **Base content:** the base content of a column for phase 1 is its content at
  `minecraft:terrain`. For each later phase, it is the content after the merge of the phase before.
- **Read:** a phase of a column `C` reads a block at the position `p` as follows:
  1. When the same phase of `C` wrote `p` before, the read gives the last such write.
  2. Otherwise, the read gives the block of the base content of the column that holds `p`.
- **Heightmaps:** the heightmaps of `C` follow the writes of the phase of `C`. The heightmaps of
  another column are those of its base content.
- **Rank:** the rank of the column `(x, z)` is `(x mod 3) · 3 + (z mod 3)`. Both remainders are
  Euclidean, from 0 to 2.
- **Merge:** the merge of a phase for a column `N` starts from the base content of `N`. Then it
  applies the writes of that phase from each column within 1 of `N`, `N` included. The writes of
  a column with a lower rank apply first. The writes of one column apply in the order that it
  made them. When two writes reach one position, the last write stays.
- The stage data of a column for `minecraft:features` is its content after the merge of phase 4.

Results:

- Two runs generate the same area in two orders, for example along two paths of a player. Each
  full column has the same content in both runs.

Provenance: `design`. Kind: semantic. Confidence: medium. GEN-DEV-004 records the difference from
the game.

## 2. Release of stage data

### GEN-STG-006: When stage data can go

- **Observer:** a user of the library and a save file. The content of each full column that the
  world generator delivers is the same with and without a release.
- **Behavior:** let a row of GEN-STG-002 have the step `T`, the status `S` and the radius `r`. The
  row makes the stage data of a column `N` for `S` needed in each of these cases:
  1. A column within `r` of `N` has not completed its step `T`. This includes `N` itself and a
     column that is not demanded.
  2. The step `T` of a column within `r` of `N` runs now.
- The stage data of `N` for its reached status is also needed while `N` has not completed its
  next step. This applies at each reached status below `minecraft:full`.
- The world generator can release the stage data of `N` for `S` when nothing makes it needed. It
  must not release stage data that is needed.
- A release must not change the content of a column.
- Example: the stage data of `N` for `minecraft:terrain` stays until each column within 1 of `N`
  completed `minecraft:features`. The stage data of `N` for `minecraft:noise_biomes` stays until
  each column within 1 of `N` completed `minecraft:biomes`.
- Example: a column at the edge of the demanded area keeps its stage data. A column outside the
  demanded area has not completed the step that needs it.

Results:

- A differential run generates the same area two times. One run makes each allowed release, and
  the other run makes no release. Each full column has the same content in both runs.
- No step reads stage data after its release.

Provenance: `design`. Kind: semantic. Confidence: medium. GEN-DEV-001 records the difference from
the game.

### GEN-STG-007: The reached status stays after a release

- **Observer:** a user of the library and a player.
- **Behavior:** a release keeps the reached status of the column.
  - While a column stays demanded, its reached status never goes down.
  - While a column stays demanded, the world generator does not make the column again. A release
    of its stage data does not change this.
  - The world generator delivers a full column one time while the column stays in interest
    (`persistence.md`, SAVE-COLUMN-005).
- A column that is not a saved column can lose its target status. Then the world generator can
  forget its reached status and its stage data. A later demand makes the column again from the
  seed (`persistence.md`, SAVE-COLUMN-006, item 3).

Results:

- A library user sees one delivery of each full column while the column stays in interest. This
  is also true when the world generator released the stage data of the columns around it.
- The blocks that the step `minecraft:features` of a neighbour wrote into a column stay in that
  column. No such block is missing, and no such block is placed two times.

Provenance: `source_suggested_black_box_confirmed` by GEN-E2 (section "Experiments") for the
reached status. GEN-E2 shows that the game continues a column from its reached status, and does
not make the column again. In GEN-E2, the column went through a save and a restart (GEN-DEV-002).
`design` for the release. Kind: semantic. Confidence: medium.

### GEN-STG-008: Released stage data that a step needs again

- **Observer:** a user of the library and a player.
- **Behavior:** a step can need released stage data again. This occurs when a column `P` within
  `r` of `N` has not completed its step `T`, after the release. For example:
  1. `P` completed `minecraft:features`. Then `P` was no longer demanded, and the world generator
     forgot it (GEN-STG-007).
  2. `N` stayed demanded. Its stage data for `minecraft:terrain` was released.
  3. The interest grows, and `P` becomes demanded again.
  4. The step `minecraft:features` of `P` needs the stage data of `N` for `minecraft:terrain`. It
     also writes blocks into `N`.
- In this case, these results must be true:
  - The reached status of `N` does not change.
  - The content of `N` is the same as with no release. The blocks from the first step
    `minecraft:features` of `P` are not placed two times.
  - The content of `P` is the same as the content of `P` from its first generation.
- GEN-STG-010 states how the world generator gets the stage data of `N` back.

Provenance: `design`. Kind: semantic. Confidence: low. GEN-DEV-002 records the difference from the
game.

### GEN-STG-010: A step made again

- **Observer:** a user of the library and a player.
- **Behavior:** the world generator does not store released stage data. When a step needs it
  again, the world generator makes it again from the seed.
  - The stage data made again is equal to the released stage data. GEN-STG-009 makes each step a
    function of the seed, the data pack and the position.
  - A step of a column `P` that the world generator makes again gives the same result as the first
    step of `P`. This includes the writes of each phase of `minecraft:features` into other columns.
- A repeated phase of `P` writes into another column `N` only in this case: `N` has not completed
  the merge of that phase. Otherwise, the world generator drops each write of that phase of `P`
  into `N`.
- Thus a repeated step never writes into a column at `minecraft:full`. Each write into a column
  applies one time.

Results:

- A column at `minecraft:full` keeps its content when a column within 1 of it is made again.
- No block of a neighbour is placed two times in a column.

Provenance: `design`. Kind: semantic. Confidence: medium. In normal play, the game does not make a
step again (GEN-DEV-002). GEN-DEV-002 also records the result of the game when it makes a column
again. This rule keeps the result of normal play: each write into a column applies one time.

---

## Experiments

Each experiment starts the server jar that `tools/vanilla-server/run.sh fetch` gets, with
commands on its standard input. The world has the seed `42`, and no player joins. Each run stops
the server with `save-all flush` and then `stop`. A script outside the repository reads the region
files, and in GEN-E2 it also edits them. The column `(496, 496)` is far from the spawn
of the world.

| Experiment | Rules | Steps | Result |
|------------|-------|-------|--------|
| GEN-E1 | GEN-STG-002, GEN-STG-003, GEN-STG-004 | Start with no world. Force-load the column `(496, 496)`. Wait 60 seconds, and stop the server. For each record below full, find the distance to the nearest full column. | The columns within 2 of `(496, 496)` are full. Each record at a distance from 1 to 11 holds the status of the table of GEN-STG-003 for its distance, and no later status. No record is farther than 11. The columns at `minecraft:terrain` hold leaves and grass. The columns at `minecraft:noise_biomes` hold only air. |
| GEN-E2 | GEN-STG-007 | Keep the world of GEN-E1. In the record of the column `(492, 496)` at `minecraft:terrain`, change `minecraft:stone` in the palette of one section to `minecraft:diamond_block`. Start the server, and force-load the column `(492, 496)`. Stop the server, and read the record. | The record holds `minecraft:full`. The section holds the same number of `minecraft:diamond_block` blocks as after the edit, and no `minecraft:stone`. The log of the server has no error. |

## Unresolved

None.

## Intentional deviations

### GEN-DEV-001: Stage data goes before the column goes

- **Rule:** GEN-STG-006.
- **Reference:** the game holds a column below full as one copy. It keeps that copy in memory
  while the column is in its load range, or while a generation in progress needs it. The game
  removes one part earlier: the noise biomes, at the step `minecraft:features` of the column
  (BIO-SEC-001). It removes no other stage data before the column leaves memory.
- **Reason:** stage data that no step can read again has no observer. mcrs releases it when the
  last step that needs it completes.
- **Visible to the client:** no. The content of each column is the same.
- **Bug reference:** `none`.
- **Test:** a differential test compares the content of each full column, not the time of a
  release.

### GEN-DEV-002: A column below full is not stored for a later read

- **Rule:** GEN-STG-007 and GEN-STG-008.
- **Reference:** when a column below full leaves memory, the game writes it to the save at its
  reached status. A later need reads it back at that status, and the game continues from there.
  The game never runs a step again for a status that a stored column reached. In a run of the
  server jar that `tools/vanilla-server/run.sh fetch` gets, a script removed the records of
  columns at `minecraft:initialize_light` beside full columns. The game then made these columns
  again from the seed. A full neighbour got new blocks at the border. Each column made again
  differed from its first content.
- **Reason:** mcrs reads no column below full and writes none (`persistence.md`, SAVE-VERSION-001,
  SAVE-IO-010 and SAVE-DEV-019). The world generator makes such a column again from the seed.
- **Visible to the client:** no, when GEN-STG-008 holds. The content of each column is the same.
- **Bug reference:** `none`.
- **Test:** a differential test of region files does not compare a column below full. It compares
  the content of each full column.

### GEN-DEV-003: No column around a column at `minecraft:noise_biomes`

- **Rule:** GEN-STG-002.
- **Reference:** the step `minecraft:noise_biomes` needs each column within 8 at
  `minecraft:empty`. It reads there only the blending data of old terrain (`persistence.md`,
  SAVE-CHUNK-001, key `blending_data`).
- **Reason:** the world generator of mcrs does not blend new terrain with old terrain. Thus the
  step reads nothing around its column.
- **Visible to the client:** yes, only beside a saved column with `blending_data`. There the
  new terrain does not blend with the old terrain.
- **Bug reference:** `none`.
- **Test:** a differential test does not compare new columns within 8 of a saved column with
  `blending_data`.

### GEN-DEV-004: A step reads a fixed content of a neighbour

- **Rule:** GEN-STG-009.
- **Reference:** a step that reads a neighbour at the status `S` reads the latest content of that
  neighbour. That content can hold results of later steps of the neighbour and of other columns.
  Thus the order of the steps of two columns can change the result where their writes meet.
- **Reason:** the content of a column must depend only on the seed, the data pack and the
  position. `persistence.md`, SAVE-COLUMN-006, item 3, and GEN-STG-010 depend on this.
- **Visible to the client:** yes, at column borders. Where two features meet, the result can
  differ from the result of the game. The game itself has no fixed result there.
- **Bug reference:** `none`.
- **Test:** a differential test does not compare blocks that the step `minecraft:features` of two
  or more columns wrote.
