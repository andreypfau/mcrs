# RFD 7: Crate map of the engine layer

- Authors: andreypfau
- State: prediscussion
- Labels: engine

This page proposes to split the crate `mcrs_minecraft_engine` into six crates and a facade. It
gives each module of the crate one target crate, the dependency graph between the new crates,
and the order of the moves. Read it before you add a module to the engine, or before you move
one out.

The maintainer chose the six crates and the job of each one. The maintainer also chose three
related splits of other engine crates. The rest of this page is the proposal of the author
of the text. The author checked the choice against the code at `main` and assigned each
module. The text marks with the words "the code says" each place where the code forced a change
to the first sketch. Section "Open questions" lists what the maintainer has not decided.

## The problem

`mcrs_minecraft_engine` holds the packet bus, the dimension cells of the host, the column
pipeline, the player flow, the block simulation and the network edge. These are six
abstractions in one crate. The crate breaks four rules of `CLAUDE.md` and of `rust-style`.

- **A crate is one abstraction.** A bot or a world viewer that needs only the column store
  must also take the player flow, the block simulation and the edge.
- **Flat `src/`.** `src/` holds 104 entries, and `src/muxer/` holds 23 more. The crate has
  two folders with submodules, `coordinator/` and `muxer/`.
- **No module cycle across abstractions.** One cycle of 34 modules runs through the column
  pipeline, the player flow, the block simulation and the host.
- **One public path per item.** Some modules are `pub`, and `lib.rs` also re-exports items of
  private modules at the root.

A fix inside the crate cannot remove the width. Only a split into crates removes it.

## What is known

| Fact | Source |
|---|---|
| 138 `.rs` files, 22,818 lines | `find crates/mcrs_minecraft_engine/src -name '*.rs' \| xargs wc -l` |
| 104 entries in `src/`, 23 in `src/muxer/`, 13 in `src/coordinator/` | `ls` of each folder |
| Module references | `crate::<module>` and `super::<module>` paths of each file, without `#[cfg(test)] mod tests` |
| One strongly connected set of 34 modules, and one of 5 modules in `muxer/` | Tarjan's algorithm over those references |
| 24 other crates import `mcrs_minecraft_engine::…` | `grep -rl 'mcrs_minecraft_engine::' crates` |
| The client imports `ability::PlayerOpLevel` and `coordinator::ops::{OpList, OpListEntry}` | `crates/mcrs_minecraft_client/src/local_server.rs`, lines 16 and 17 |
| The feature `world-access` gates items in `column_streams`, `cell_volume`, `coordinator/dim_cells`, `muxer` and `lib.rs` | `grep -rn 'cfg(feature' crates/mcrs_minecraft_engine/src` |
| The feature `telemetry-tracy` gates items in `drain_player_despawn`, `publish_player_tiles` and `muxer/bridge` | the same command |

The module graph is an import-level graph. It does not see a use through a full path inside an
expression that the regular expression misses. Each extraction checks the graph again with
`cargo check` on the new crate.

A run with the test modules included adds no edge that crosses two target crates in the wrong
direction.

## Determination

The maintainer decided the following.

1. The engine becomes six crates and a facade, with these jobs:
   - `mcrs_minecraft_engine_shared`: the time, the table of dimensions and the bus messages.
     It is the vocabulary of the others. The shared state and its edits are in
     `mcrs_engine_shared` (item 5).
   - `mcrs_minecraft_engine_host`: the dimension cells, the roster, the join placement, the world
     state and the autosave.
   - `mcrs_minecraft_engine_edge`: the network edge, today `src/muxer/`.
   - `mcrs_minecraft_engine_columns`: the column store, the cold and stored columns, the light
     codec and the heightmap.
   - `mcrs_minecraft_engine_player`: the player, its persistence, the teleport and the transfer
     between dimensions.
   - `mcrs_minecraft_engine_block`: the block simulation, the block break and the digs.
   - `mcrs_minecraft_engine` stays as the facade plugin.
2. `mcrs_engine_muxer` splits off `mcrs_engine_tile`.
3. `mcrs_minecraft_engine_server` splits off `mcrs_minecraft_engine_login` after #1111.
4. `mcrs_minecraft_engine_world` splits into a tick crate, a world crate and a session crate
   after the GUI rewrite (#1159) merges.
5. The code says that one shared crate cannot hold both the shared state and the vocabulary.
   The author chose two crates from the code:
   - `mcrs_engine_shared`: `Shared`, `Edit`, `SharedSet` and the datum trait. It holds no game
     type and depends only on `bevy_ecs`. It sits below `mcrs_minecraft_engine_world`.
   - `mcrs_minecraft_engine_shared`: the vocabulary of item 1. It sits above
     `mcrs_minecraft_engine_world` and depends on `mcrs_engine_shared`.

   `TickPace` and `BirthClock` stay in `mcrs_minecraft_engine_world`, and go to its tick crate
   after its split. Section "The shared crate above `mcrs_minecraft_engine_world`" gives the
   facts. RFD 6 states the same map.

## Proposal

### Layers and names

All seven crates are in layer 4, Engine. Each one uses Bevy. None of them adds vanilla
behaviour.

| Crate | Layer | Files | Lines | Job |
|---|---|---|---|---|
| `mcrs_minecraft_engine_shared` | 4 | 25 | 2,528 | Vocabulary: messages, shared values, game time, dimension table |
| `mcrs_minecraft_engine_columns` | 4 | 25 | 4,034 | Column store, cold and stored columns, column streams, light codec, heightmap |
| `mcrs_minecraft_engine_player` | 4 | 38 | 5,992 | Player spawn and despawn, persistence, movement, teleport, transfer, player tiles |
| `mcrs_minecraft_engine_block` | 4 | 13 | 2,248 | Block simulation, block updates, block break, digs |
| `mcrs_minecraft_engine_host` | 4 | 25 | 3,860 | Dimension cells, sub-app builder, roster, join placement, world state, autosave, host plugins of the shared lists |
| `mcrs_minecraft_engine_edge` | 4 | 26 | 3,884 | The bridge, sessions, dimension inputs and outputs, entity replication, column views |
| `mcrs_minecraft_engine` | 4 | 3 | 35 | `EnginePlugin` and the code between two ticks |

The counts come from `wc -l` of the files that move. "About" marks a crate that also takes a
part of a file that splits (section "Cuts").

Each new crate has private modules and re-exports its public items at the root, as
`rust-style` prefers. Each new crate starts with `src/` flat. `heightmap/tests.rs` becomes the
inline test module of `heightmap.rs` or a flat file `heightmap_tests.rs`.

### Dependency graph

An arrow points from a crate to a crate it depends on.

```text
mcrs_minecraft_engine  ->  edge, host, block, player, columns, shared
edge                   ->  host, player, shared
host                   ->  block, player, columns, shared
block                  ->  player, columns, shared
player                 ->  columns, shared
columns                ->  shared
shared                 ->  mcrs_minecraft_engine_world, mcrs_engine_shared, and crates of layers 1 to 3
mcrs_minecraft_engine_world  ->  mcrs_engine_shared
```

`mcrs_engine_shared` is the generic crate of RFD 6. It is not one of the seven crates of this
page, and it depends on no crate of this page.

The graph is acyclic. A topological order is shared, columns, player, block, host, edge, facade.
The code says that this order holds only after the cuts of section "Cuts". Without them, nine
module references go in the wrong direction.

The code says that the edge depends on the host. The edge reads the channel types between the
host and the dimensions (`channel_types`, `to_muxer`, `to_coordinator`) and the schedule of
`dim_tick`. These types carry `Departure`, `PlayerTransfer` and `OrderedPlayer` of the player
crate. So they cannot go down to the shared crate without those types. After cut 2, no module
of the host reads a module of the edge. So the direction from the edge to the host is resolved
for this map. Open question 2 keeps only the later move of the edge beside the host.

### What each crate holds

A module name is the file name in `crates/mcrs_minecraft_engine/src/` today.

**`mcrs_minecraft_engine_shared`** (25 modules):
`ability`, `background_writer`, `banlist`, `block_action_ack`, `bus`, `column_change`,
`column_request`, `column_version`, `dim_inbox_drain`, `dimension_generators`, `game_profile`,
`json_list`, `persisted_registry`, `player_view`, `replicated`, `saved_spawn`, `server_edit`,
`spawn_override`, `tile_events`, `whitelist`, `coordinator/clock`,
`coordinator/default_game_mode`, `coordinator/dimension_order`, `coordinator/ops`,
`coordinator/running_dimensions`. Cuts 1 and 4 made `dim_inbox_drain` and `saved_spawn`.
The host plugins of `banlist`, `whitelist`, `coordinator/ops`, `coordinator/clock` and
`server_edit` do not stay here. They move to the host (cut 2).
`persisted_registry` holds `PersistedSnapshot` with its methods that use only shared types and
`PlayerDat`. The methods that read player types are in `PersistedSnapshotExt` and in six
crate-private functions, in `persistence` (cut 8).

**`mcrs_minecraft_engine_columns`** (25 modules): `advance_production`, `block_entity_packet`,
`cold_columns`, `cold_light_edit`, `column_asks`, `column_generation`, `column_light`,
`column_packet`, `column_production`, `column_snapshot`, `column_store`, `column_store_mail`,
`column_streams`, `column_ticks`, `column_ticks_answer`, `column_ticks_ask`,
`column_ticks_exchange`, `foreign_views`, `heightmap`, `held_light`, `hot_ticket`,
`light_codec`, `stored_column`, `stored_columns_landing`, `wanted_column`.
Cut 6 made `column_store_mail`. Cut 7 made the three files of the tick exchange.

**`mcrs_minecraft_engine_player`** (38 modules): `carried_attributes`, `cell_crossing`,
`client_info`, `client_on_ground`, `client_view_distance`, `consume_inbound_player_spawn`,
`departure`, `despawn_inbound_player`, `dim_player_plugin`, `dimension_change`,
`drain_player_despawn`, `enter_level_packets`, `game_mode`, `loaded_client`, `max_health`,
`minecraft_entity`, `movement`, `network_id`, `op_level`, `persistence`,
`persistence_fixture`, `player_bundle`,
`player_dimension_change`, `player_dimensions`, `player_order`, `player_signal`,
`player_sprinting`, `player_state`, `player_tracker`, `pose_systems`, `publish_player_tiles`,
`publish_pose`, `respawn_packet`, `send_own_attributes`, `shift_key`, `swing`, `teleport`,
`transform_serde`.
The autosave part of `persistence` moves to the host (cut 3).
The test helpers of `persistence` move to the file `persistence_fixture`. The feature `test-support`
exposes them to a test of the facade.

**`mcrs_minecraft_engine_block`** (13 modules): `advance_digs`, `block_break`,
`block_break_plugin`, `block_mail`,
`block_simulation`, `block_update`, `break_session`, `cell_volume`, `dig_rate`, `diggers`,
`random_tick_speed`, `use_item_on_request`, `world_kinds`.
Cut 6 made `block_mail`.

**`mcrs_minecraft_engine_host`** (25 modules):
`assign_global_entity_id`, `autosave`, `cell_mail`, `channel_types`, `command_handoff`,
`dim_mail`, `dim_tick`, `held_joins`, `player_roster`, `to_coordinator`, `to_muxer`,
`world_state`, `coordinator/ban_list_host_plugin`, `coordinator/birth_clock`,
`coordinator/coordinator_plugin`, `coordinator/dim`, `coordinator/dim_cells`,
`coordinator/entity_id_ranges`, `coordinator/join`, `coordinator/op_list_host_plugin`,
`coordinator/roster`, `coordinator/server_state_host_plugin`, `coordinator/sub_app_builder`,
`coordinator/whitelist_host_plugin`, `coordinator/world_clock_host_plugin`. Cut 2 made the five
host plugins, and cut 3 made `autosave`. The files lose the prefix `coordinator/`.

**`mcrs_minecraft_engine_edge`** (26 modules): the 23 files of `muxer/`, `view_radius`,
`packet_delivery` and `forward_latency`. The files lose the prefix `muxer/`.

**`mcrs_minecraft_engine`** (facade): `engine_plugin` with `EnginePlugin`, and `between_ticks`.
The modules are private, and `lib.rs` re-exports their items.
`between_ticks` stays in the facade because it calls the host and the edge. `coordinator.rs`
and `muxer.rs` hold only `mod` lines, so they go away.

Each of the 152 files has one target crate. Section "Open questions" lists the assignments
that are a choice and not a consequence of the graph.

### Features

A crate that holds a gated item gets its own feature of the same name. The facade forwards its
feature to each of them.

| Feature | Crates |
|---|---|
| `world-access` | columns, block, host, edge, facade |
| `telemetry-tracy` | player, edge |
| `test-support` | shared, player; the engine crates take it as a dev-dependency feature |

### Shared state of RFD 6

RFD 6, the boundary between the host and the dimensions, is drafted in parallel as
`docs/rfd/0006-host-dimension-boundary.md`. It adds `Shared`, `Edit` and `SharedSet`. These
types land in `mcrs_engine_shared`, and step 2 of RFD 6 creates that crate. No other crate holds
a copy of them. Either step 1 of RFD 6 or step 8 below creates `mcrs_minecraft_engine_shared`,
whichever merges first.

### The shared crate above `mcrs_minecraft_engine_world`

The first sketch placed the shared crate below `mcrs_minecraft_engine_world`. The code says
that this does not hold. The shared modules use these items of `mcrs_minecraft_engine_world`:

| Item | Used by | Part of `engine_world` after its split |
|---|---|---|
| `session::PlayerSession` | `bus`, `ability`, `block_action_ack`, `column_change`, `player_view` | session |
| `entity::player::chunk_view::ChunkTrackingView` | `player_view` | session |
| `tick_pace::{TickPace, tick_runs_normally}` | `server_edit` | tick |
| `game_rules::GameRules` | `server_edit` | session |
| `world::dimension_list::DimensionList` | `dimension_generators` | world |
| `world::sub_app::AddDimensionPlugins` | `persisted_registry` | world |

The code also says that `mcrs_minecraft_engine_world` reads `TickPace` and `BirthClock` itself,
in `server_loop` and `entity_births`. A crate above it cannot hold them.

So `mcrs_minecraft_engine_shared` sits above `mcrs_minecraft_engine_world`. `TickPace` and
`BirthClock` stay in `mcrs_minecraft_engine_world`, and go to its tick crate after its split.
`GameTime` moves to the vocabulary, because no crate below it reads `GameTime`. The table of
dimensions of RFD 6 replaces `DimensionList` in the vocabulary, because no module of
`mcrs_minecraft_engine_world` reads `DimensionList`. Only the generic part, `Shared` and `Edit`,
sits below `mcrs_minecraft_engine_world`, in `mcrs_engine_shared`.

## Cuts

A cut is a refactor inside `mcrs_minecraft_engine`. It removes a reference in the wrong
direction, or it splits a file whose parts go to two crates. A cut changes no behaviour. Each
cut is one pull request and lands before the extraction that needs it.

| Cut | Reference it removes | Change | Needed by |
|---|---|---|---|
| 1 | `cell_mail`, `dim_player_plugin`, `minecraft_entity`, `player_tracker` to `dim_tick` | `DimInboxDrain` moves to a file of its own and becomes a set with ordered variants: before the drain, the drain, after the drain. The four modules order against a variant, never against the function `drain_dim_inbox`. | player |
| 2 | `server_edit` to `muxer/online_count` | The plugins `WorldClockHostPlugin`, `OpListHostPlugin`, `BanListHostPlugin`, `WhitelistHostPlugin` and `ServerStateHostPlugin` leave the files of their values. Each goes to a file named after it, for the host. The order of `announce_tick_state` after `send_online_count` moves to the edge plugin. | shared |
| 3 | none. The determination puts the autosave in the host. | `AUTOSAVE_INTERVAL`, `AutosaveCadence`, `advance_autosave_cadence`, `autosave_due` and `AutosavePlugin` move from `persistence` to `autosave`. `autosave_players` stays in `persistence`. | host |
| 4 | `consume_inbound_player_spawn` to `world_state` | `SavedSpawn` moves to a file of its own. | shared |
| 5 | `dim_player_plugin` to `block_break` | The host adds `BlockBreakPlugin` to the dimension sub-app. `DimPlayerPlugin` stops adding it. | player |
| 6 | `block_simulation` and `column_store` to `cell_mail` | The block simulation and the column store each own the type of their part of the mail. `CellMail` holds the parts. | columns, block |
| 7 | `cold_columns` to `block_simulation` | The columns side writes a `ColumnTicksAsk` for each cooling column and for each column of a save request. The block side answers each ask with a `ColumnTicksAnswer` in its system `hand_over_column_ticks`, which lives in `block_simulation`. `write_cold_columns` and the two save systems drain the asks and the answers. | columns |
| 8 | `persistence` to `persisted_registry` (E0116) | `from_dat` moves into `persisted_registry`. The methods of `PersistedSnapshot` that read player types move to the extension trait `PersistedSnapshotExt` (public) and to six crate-private functions in `persistence`. Callers of the trait change only an import line. | shared |
| 9 | `persistence` to `persisted_registry` (E0117) | The form of `AttributeInstances` in the save becomes the local newtype `SavedPlayerAttributes` over `SavedAttributes`. The newtype is transparent to serde, so the saved bytes do not change. | shared |

Cut 7 is the only cut that changes the shape of a system. Section "The tick exchange of cut 7" describes it.

### The tick exchange of cut 7

The first form of cut 7 was a generic cold system over a small trait. The linter does not follow
a trait method, so the allocations of a take and a copy were not in the reach of any system.
The cut now uses messages, and each allocation is in the reach of a system of its own crate.

The set `ColumnTicksExchange` of the columns crate has three ordered variants: `Ask`, `Answer`
and `Use`. The columns plugin configures the set in `FixedUpdate`, inside `ColumnCoolSet`, and
in `Last`, after `update_column_heightmaps`. One tick holds the three steps in this order:

1. `ask_cold_column_ticks` and `ask_saved_column_ticks` write a `ColumnTicksAsk` with the column,
   its entity, its section rows and the handoff, `Take` or `Copy`. The hold report of a cooling
   column stays in the ask step.
2. `hand_over_column_ticks` in `block_simulation` of the block crate takes or copies the ticks of each ask from
   `BlockSimulation`. It writes one `ColumnTicksAnswer` for each ask, in the order of the asks.
3. `write_cold_columns`, `save_dirty_loaded_columns` and `save_all_loaded_columns` drain the
   asks and the answers. An answer carries the entity of its ask and pairs with the ask of the same entity. A column without an
   answer keeps empty ticks, so a dimension without a block simulation needs no empty host.

The consumer drains both buffers, so no reader sees an ask or an answer of an earlier step.
The take happens in the same tick, before the check of the origin of the column, as before the
cut.

The cuts also widen visibility. A module of one target crate imports 21 private modules and
about 10 `pub(crate)` items of another target crate. Each one becomes `pub` in the extraction
that splits them, and so becomes a commitment of layer 4. The count does not include a
`pub(crate)` field that a module of another target crate reads. The cuts remove most of those
reads, and each extraction lists the rest.

## Module cycles

Today one cycle of 34 modules crosses four target crates: 13 player modules, 10 column modules,
7 host modules and 4 block modules. A second cycle of 5 modules lies in `muxer/`.

After cuts 1 to 7, the graph has no cycle that crosses two target crates. The extraction left
cycles inside the block, host and edge crates, and later refactors removed them. Two cycles
stay, each inside one target crate. A module cycle inside one crate compiles. The map does not
remove these, and this RFD does not claim to:

| Crate | Modules |
|---|---|
| columns | `advance_production`, `cold_columns`, `column_asks`, `column_production`, `column_snapshot`, `column_store`, `column_store_mail`, `column_streams`, `stored_column`, `stored_columns_landing`, `wanted_column` |
| player | `cell_crossing`, `consume_inbound_player_spawn`, `despawn_inbound_player`, `dim_player_plugin`, `minecraft_entity`, `player_dimension_change`, `publish_player_tiles` |

Each of these is a refactor inside its crate.

## Migration

Each step is one pull request. A cut changes code and no behaviour. An extraction moves files
with no edit besides `use` paths, visibility, `mod` lines and `Cargo.toml`. Each step leaves
`main` green. The step that moves the last caller of a path deletes the path.

| Step | Kind | Content | Deletes |
|---|---|---|---|
| 1 | cut | Cut 1 | the references to `drain_dim_inbox` in `cell_mail` and `dim_player_plugin` |
| 2 | cut | Cut 2 | the host plugins from the files of their values |
| 3 | cut | Cut 3 | the autosave items in `persistence.rs` |
| 4 | cut | Cut 4 | `SavedSpawn` in `world_state.rs` |
| 5 | cut | Cut 5 | `BlockBreakPlugin` in `DimPlayerPlugin` |
| 6 | cut | Cut 6 | the access of `block_simulation` and `column_store` to the fields of `CellMail` |
| 7 | cut | Cut 7 | the import of `BlockSimulation` in `cold_columns.rs`, `ColumnTickHolder`, `NoColumnTicks` and `CopiedTicks` |
| 7a | cut | Cut 8 | the inherent methods of `PersistedSnapshot` in `persistence.rs` |
| 7b | cut | Cut 9 | the impl of `PersistedForm` for `SavedAttributes` in `persistence.rs` |
| 8 | extraction | Add `mcrs_minecraft_engine_shared` | the 25 shared files and the moved items from the engine crate |
| 9 | extraction | Add `mcrs_minecraft_engine_columns` | the 24 column files and `src/heightmap/` |
| 10 | extraction | Add `mcrs_minecraft_engine_player` | the 36 player files |
| 11 | extraction | Add `mcrs_minecraft_engine_block` | the 12 block files |
| 12 | extraction | Add `mcrs_minecraft_engine_host` | the host files, `src/coordinator/` and `coordinator.rs` |
| 13 | extraction | Add `mcrs_minecraft_engine_edge` | `src/muxer/`, `muxer.rs` and `view_radius.rs` |
| 14 | cleanup | Regenerate `docs/crates.md` with `cargo run -p xtask -- crate-map` | the old description of `mcrs_minecraft_engine` |

Steps 1 to 7b can land in any order. Step 8 needs steps 2, 4, 7a and 7b. Step 9 needs steps 6 and 7.
Step 10 needs steps 1 and 5. Each extraction needs the extractions before it in the table,
because each new crate depends only on crates that exist.

Each extraction changes the `use` lines of every caller in the same pull request. No re-export
stays in the facade, because a re-export is a second path to the same item. Step 8 changes two
lines in `mcrs_minecraft_client/src/local_server.rs`, so it needs a run of `run-client` with
the feature `singleplayer`. An extraction crosses crate groups through these `use` lines.
Open question 3 asks for that waiver.

Steps 9, 10, 12 and 13 move more than 3,000 lines. Open question 5 asks how a move counts
against the limit.

### Where the map does not fix the width

The player crate has 36 files. That is wider than the rest, and it holds two jobs: the flow
of a player and the replication of a player. The replication modules are `publish_player_tiles`,
`publish_pose`, `player_signal`, `player_tracker`, `send_own_attributes`, `swing` and
`despawn_inbound_player`. One of them is in a cycle with the flow modules. Open question 6 asks
whether a seventh crate takes them.

## Related splits

These splits are part of the determination. Each one is its own pull request and touches one
crate group.

- **`mcrs_engine_tile`** from `mcrs_engine_muxer`. It takes the value types and the tile
  arithmetic: `tile_blob`, `tile_delta`, `tile_grid`, `tile_radius`, `tile_reach`,
  `tile_stream`, `tier`, `view`, `entity_event`, `entity_id`. `mcrs_engine_muxer` keeps
  `muxer`, `muxers`, `viewer`, `planner`, `subscription`, `chunk_stream`, `replication_codec`
  and `viewer_bytes`. Both crates are in layer 4 and use no Bevy. This split can land at any
  time.
- **`mcrs_minecraft_engine_login`** from `mcrs_minecraft_engine_server`, after #1111. It takes
  `login`, `configuration`, `keep_alive`, `status`, `shutdown`, `loopback_ops` and
  `server_network_plugin`. #1111 can move the listener, so the list is final only after it.
- **`mcrs_minecraft_engine_world`** into three crates, after #1159 merges:
  - a tick crate: `tick`, `tick_pace`, `server_loop`, `birth_clock`;
  - a world crate: `world/`, `owned_columns`, `world_cells`, `world_placement`, `world_seed`,
    `palette`, flat;
  - a session crate: `session/`, `aoi/`, `entity/`, `entity_ids`, `entity_births`,
    `block_drops`, `block_update`, `voxel_update`, `game_rules`.

  The client and the GUI import paths of `mcrs_minecraft_engine_world`, so this split waits for
  the GUI rewrite. The order of the three crates is not checked. `world/lifecycle` reads
  `Player` and `Transform` of the session part, and the session part reads `InDimension`.

## Options

- **Keep one crate and flatten it.** It removes the folders, but `src/` keeps more than 130
  entries and the cycle of 34 modules stays. Turned down: only a split removes the width.
- **The edge beside the host.** The channel types and `Departure`, `PlayerTransfer` and
  `OrderedPlayer` move to the shared crate. The edge then depends on the shared crate and the
  player crate, and not on the host. It is cleaner, but `Departure` uses `Transform`, `Player`
  and the teleport. Open question 2.
- **Re-exports in the facade.** Each extraction keeps the old paths with `pub use`, and a last
  step deletes them. It keeps each pull request inside one crate group. Turned down for now: it
  opens a second path for each moved item, for the length of the migration.
- **One shared crate for the state and the vocabulary.** `Shared`, `Edit`, the time and the
  bus messages are in one crate. Turned down from the code: the vocabulary needs
  `PlayerSession`, `DimensionList` and `AddDimensionPlugins` of `mcrs_minecraft_engine_world`,
  so the crate sits above it. `mcrs_minecraft_engine_world` then cannot read `Shared`.
- **The vocabulary below `mcrs_minecraft_engine_world`.** It is the first sketch, and RFD 6
  had it. Turned down from the code: `PlayerSession` and the two dimension items must move down
  first, and `TickPace` and `BirthClock` are read inside `mcrs_minecraft_engine_world`.
- **Fewer crates.** For example, columns and block in one crate. `rust-style` says to split a
  crate only when a dependency forces it. Turned down by the maintainer's choice of six crates.

## Open questions

1. **Resolved: the shared crate and `mcrs_minecraft_engine_world`.** The vocabulary sits
   above `mcrs_minecraft_engine_world`, and the generic shared state sits below it in
   `mcrs_engine_shared` (determination 5). The dimension table of the vocabulary takes
   `DimensionList` with #154.
2. **Resolved for this map: the edge on the host.** The code shows the edge on the host and no
   reference back after cut 2. Open: should a later step move the edge beside the host? That
   step moves player types into the vocabulary.
3. **Crate groups.** May an extraction change the `use` lines of callers in other crate groups?
   Recommendation: yes, for `use` lines only, as RFD 5 allowed for its step 2.
4. **Resolved: cut 7.** The seam is a pair of messages and an ordered set, not a trait.
   Section "The tick exchange of cut 7" gives the design.
5. **The 3,000-line limit for a move.** Recommendation: count the lines that `git diff -M` shows
   as changed. A rename with only `use` edits then counts as small.
6. **The width of the player crate.** Should the replication of a player be a seventh crate?
7. **Assignments that are a choice.**
   - `banlist`, `whitelist`, `json_list` and the values of `coordinator/ops`: they go to the
     shared crate because the player crate reads the op list. #1110 moves the concrete lists to
     a vanilla crate later.
   - `background_writer`: a file writer on the task pool, used by the player crate and the
     host. It can be a generic crate of its own.
   - `hot_ticket`: the tickets of a column across cells. The player crate reads it, so it is in
     the columns crate and not in the host.
   - `persisted_registry`: the registry of saved forms. The bus carries `PersistedSnapshot`, so
     it is in the shared crate.
   - `command_handoff`: only the host reads it, so it is in the host.
   - `dimension_generators`: no module of the engine reads it. It is in the shared crate as a
     part of the dimension table.

## What would reopen this

- An extraction finds an edge in the wrong direction that this graph does not show, and no cut
  removes it.
- A user of the engine needs one of the crates without a crate that this graph puts below it.
- The compile time of the engine crates grows after the split. Measure it with
  `cargo build --timings` before step 8 and after step 13.

## Objections

The review pass has not run yet.

## References

- RFD 1: Requests for Discussion.
- RFD 5: Split the client GUI into crates by screen. The migration table follows its shape.
- RFD 6: The boundary between the host and the dimensions.
- `CLAUDE.md`, sections "Layers" and "Rust style and comments".
- The style skill `rust-style`, section "Crates and modules".
- #566, #1110, #1111, #1115, #154, #1159.
