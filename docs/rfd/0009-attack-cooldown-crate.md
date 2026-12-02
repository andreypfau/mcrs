# RFD 9: The attack cooldown crate

- Authors: andreypfau
- State: published
- Labels: crate, combat

This RFD adds the crate `mcrs_minecraft_attack_cooldown`. The crate holds the attack counter of a
player and the charge that it gives. Read it before you change where the attack timing lives.

## Problem

`mcrs_minecraft_damage` holds the hit procedure of a living entity. It also holds `AttackCounter`,
`AttackCounter::strength` and `attack_delay`. These items are not part of a hit. They describe the
time since the last swing of a player.

Two groups of users read them. The server attack in `mcrs_minecraft_vanilla_player_attack` uses
them to scale the damage. The client uses them in `mcrs_minecraft_client_world` (the counter
plugin, block breaking and the player) and in `mcrs_minecraft_client_gui` (the attack indicator and
the crosshair). A client crate that needs only the charge depends on the whole hit procedure.

## Proposal

Add the crate `mcrs_minecraft_attack_cooldown`:

- Layer 3, a rules crate without Bevy.
- `#![no_std]`. The crate needs no allocation and no dependency that requires `std`.
- It has no dependency except an optional `bevy_ecs` behind the feature `bevy`. The feature adds
  the `Component` derive of `AttackCounter` and nothing else.
- Public items: `AttackCounter` with the field `reset_at`, `AttackCounter::strength` and
  `attack_delay`.
- The crate does not depend on `mcrs_minecraft_damage`, and `mcrs_minecraft_damage` does not
  depend on it.

The behaviour of the items does not change. Their tests move with them.

## Migration

One pull request moves the three items from `mcrs_minecraft_damage` to the new crate. The same
pull request updates each user and its `Cargo.toml`, and drops the dependency on
`mcrs_minecraft_damage` from a crate that no longer uses it. `mcrs_minecraft_damage` leaves no
re-export behind. The row of the crate map in `docs/crates.md` changes in the same pull request.

## Options not chosen

- Keep the items in `mcrs_minecraft_damage`. This leaves the dependency of the client on the hit
  procedure for the sake of one counter.
- Put the items in a client crate. The server attack uses them too, so the server would depend on
  a client crate.

## Determination

The maintainer approved this design. The decision is open again if the counter gains a
dependency that forces `std`, or if a second user of the hit procedure needs the counter inside
`mcrs_minecraft_damage`.
