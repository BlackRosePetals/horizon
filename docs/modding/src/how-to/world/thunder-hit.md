# Thunder-hit one entity

`EntityRef::thunder_hit(host, burn)` exposes vanilla `Entity.thunderHit` for one
entity without spawning a lightning bolt. It asks `entity_struck_by_lightning`
first with the target entity and a synthetic visual-only bolt handle; no bolt
entity is added to the level, and nothing flashes, sounds or strikes nearby
entities.

If the hook does not cancel, the target's vanilla lightning effect runs: pigs,
villagers, mooshrooms, creepers, turtles and copper golems follow their
overrides, and the base hit adds 8 seconds of fire and 5 lightning damage.
Dropped items, boats, minecarts, experience orbs and cushions take their
vanilla hit as well. With `burn` false, the entity's fire ticks are put back as
they were before the hit, so a conversion does not leave it burning; true keeps
the hit's fire ticks.

The method returns `None` for a stale or unsupported handle, `Some(false)` when
`entity_struck_by_lightning` cancelled the hit, and `Some(true)` when the
target's `thunderHit` ran. To strike a position with a real bolt and its box
effect, use `LevelRef::strike_lightning(host, at, visual_only)` instead.
