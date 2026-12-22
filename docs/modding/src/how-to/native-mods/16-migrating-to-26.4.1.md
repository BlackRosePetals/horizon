# Migrating a native mod from 26.3 to 26.4.1

A native mod is built against one exact game build ([The native route](../../concepts/native-route.md#it-is-tied-to-one-game-build)),
so moving from the 26.3 builds to 26.4.1 means rebuilding it against a build of the new game. This page lists the
mod API changes that make a 26.3-era mod fail to build, with the old code, the new code and why each changed.
A trial build of all 289 native mods in the registry against 26.4.1 failed on these. The count after each heading
is the number of mods that hit it.

Each change below also has a note in the game's `crates/horizon-mod-vocab/changes/` folder, and
`cargo horizon-mod update --horizon <commit>` prints what moving the pin breaks in your own mod, line by line, and
then moves the pin.

A mod with a `[[native.bridge]]`, `[[native.module]]` or `[[native.state]]` table is made for exactly one build.
`update` prints no changes for it and `fits` says it doesn't apply (exit status 2). Compare the builds with
`cargo horizon-mod sdk diff <old> <new>`, reread the game code your tables name, and build through the launcher.

## Checklist

1. Before you change the pin, run `cargo horizon-mod fits --build <commit>` ([Checking a mod against a build](14-checking-a-mod-against-a-build.md)).
   Once the manifest names the new build, `fits` has nothing left to compare. It is conservative: a mod it says
   does not fit may still compile, but is left out of the launcher's build until you publish a version with the
   new pin.
2. Move the pin: set `game = "26.4.1"` and set `horizon` and `mixins` to the commits of the build you target
   ([The `[native]` table](../../concepts/native-route.md#the-native-table)), or run
   `cargo horizon-mod update --horizon <commit>` to see what breaks while it moves the pin.
3. Fix the errors below, then rebuild with `cargo horizon-mod build`. A mod with a `[[native.mixin]]` row cannot
   be built that way: use the launcher's **Build** or `horizon-launcher native-build path/to/mod --trust-native-code`
   ([Building](../../concepts/native-route.md#building)).

A mod that hits none of these only needs step 1 and a rebuild.

## Mods already changed for a build of 17 to 22 December 2026

Some builds of those days needed changes that later builds take back, so 26.3-era code compiles unchanged. If you
made them, undo them:

- `ModContainer` and `ModEnergyBuffer` have no `facing`. Delete it from the literal. A machine whose sides turn with
  the block calls `r.block_container_facing(&block, "facing")` for its item slots and
  `r.block_energy_facing(&block, "facing")` for its energy.
- `Screen.slots` holds `Option<[f32; 2]>` again, and `ScreenSlot` is gone: `Some(ScreenSlot { position, .. })` is
  `Some(position)`. `Screen` has no `armor_x`, `armor_y`, `offhand_x` and `offhand_y`. Icons for empty slots and the
  player's equipment slots go in `r.menu_screen_extras(menu, ScreenExtras::new()...)`.
- A capability closure that ends in `offer` goes to `r.block_capability_offer` or `r.block_entity_capability_offer`
  (each also with `_before_game`). The names without `offer` take the 26.3 closure that returns the handler.
- `BlockPart::neighbor_changed` with a `&mut dyn LevelWriteHost` is `neighbor_changed_v2` with a
  `NeighborChangedV2Event`. `neighbor_changed` takes a `&mut dyn LevelTicksHost`.
- `ItemPart::use_animation` with a `&dyn Host` is `use_animation_v2` with a `UseAnimationV2Event`. `use_animation`
  takes a `&dyn ClientHost` and runs on the client only.

`PlacementContext` has `yaw`, `pitch` and `sneaking` beside `source`. They repeat what `source` says, so change it
with `set_source`. A changed `yaw`, `pitch` or `sneaking` wins over `source`, as in 26.3-era code. Read `placer()` to
tell a player from a dispenser.

## `living_breathe` is server-side with a mutable host (1 mod)

**What changed.** The hook moved from the loop `context` and a flat id, type name and air pair to the owning
`&mut dyn ServerHost` and a `LivingRef`. A listener reads the entity's air through the host and can inspect
equipment and blocks and edit items, with its writes and answers applied in one transaction (#22776,
`a345373788c`; hook version 3). Because the host is `&mut`, the old `&dyn LoopContext` does not match.
`LivingBreatheEvent` lost its lifetime parameter, so `LivingBreatheEvent<'_>` is an error
("struct takes 0 lifetime arguments").

Old:

```rust
fn living_breathe(&self, _: &dyn LoopContext, event: &mut LivingBreatheEvent<'_>) {
    if event.kind == "minecraft:zombie" { event.can_breathe = true; }
}
```

New:

```rust
fn living_breathe(&self, host: &mut dyn ServerHost, event: &mut LivingBreatheEvent) {
    let entity = event.entity.entity();
    let air = entity.air_supply(host);
    let max_air = entity.max_air_supply(host);
    // `event.entity.id()` is the old numeric `entity`. The old `kind` string is the entity's type key:
    let is_zombie = host
        .entity_kind(event.entity.entity())
        .is_some_and(|key| host.entity_type_key_id(key) == "minecraft:zombie");
    if is_zombie {
        event.can_breathe = true;
    }
}
```

`can_breathe`, `consume` and `refill` are still set on the event. Implement `living_breathe` in your `Hooks`
impl as above. A named hook is a `Hooks` method, and the manifest schema rejects a `hook_version` key.
