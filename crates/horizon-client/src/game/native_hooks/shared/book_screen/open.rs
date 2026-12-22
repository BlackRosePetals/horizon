use super::*;

/// Resolve a GUI sprite identifier (`minecraft:container/slot/helmet`,
/// `container/slot/helmet`, `mymod:container/slot/upgrade`, or a full
/// `gui/sprites/...` atlas key) against the client GUI atlas sprite map.
fn resolve_gui_sprite_key_in<V>(sprites: &HashMap<String, V>, id: &str) -> Option<String> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return None;
    }
    let key = match trimmed.split_once(':') {
        Some(("minecraft", path)) => {
            if path.is_empty() {
                return None;
            }
            if path.starts_with("gui/sprites/") {
                path.to_owned()
            } else {
                format!("gui/sprites/{path}")
            }
        }
        Some((namespace, path)) => {
            if namespace.is_empty() || path.is_empty() {
                return None;
            }
            if path.starts_with("gui/sprites/") {
                format!("{namespace}:{path}")
            } else {
                format!("{namespace}:gui/sprites/{path}")
            }
        }
        None => {
            if trimmed.starts_with("gui/sprites/") {
                trimmed.to_owned()
            } else {
                format!("gui/sprites/{trimmed}")
            }
        }
    };
    sprites.contains_key(&key).then_some(key)
}

/// Resolve the shown slots' icons (`ScreenExtras::slot_icons`) once on screen open.
/// Any unknown sprite id refuses the screen with a diagnostic before drawing.
pub(super) fn resolve_screen_slot_icons_in<V>(
    sprites: &HashMap<String, V>,
    menu: &str,
    screen: &mod_api::Screen,
    extras: &mod_api::ScreenExtras,
) -> Option<Vec<Option<String>>> {
    let mut icons = Vec::with_capacity(screen.slots.len());
    for (slot_index, slot) in screen.slots.iter().enumerate() {
        let declared = extras.slot_icons.get(slot_index).and_then(Option::as_deref);
        let icon = match declared.filter(|_| slot.is_some()) {
            Some(id) => {
                let Some(resolved) = resolve_gui_sprite_key_in(sprites, id) else {
                    log::warn!(
                        "Horizon: refusing screen for {menu}: slot {slot_index} icon {id:?} was not found in the GUI atlas"
                    );
                    return None;
                };
                Some(resolved)
            }
            None => None,
        };
        icons.push(icon);
    }
    Some(icons)
}

impl Game<'_> {
    /// The container slots (of `size`) that the mod's screen for the block at
    /// `pos` does not show: the server's menu does not have them either, so a
    /// shift-click never moves an item where the player cannot see it.
    pub(in crate::game) fn native_hidden_slots(&self, pos: Pos, size: usize) -> Vec<usize> {
        let Some(menu) = self.mod_menu_at(pos) else {
            return Vec::new();
        };
        let block = self
            .res
            .facts()
            .get(self.world.block(pos.0, pos.1, pos.2))
            .name
            .to_string();
        let mut screen = mod_api::RecipeBookLayout::registered_screen(menu);
        if screen.is_none() {
            self.native_screen(&block, &mut screen);
        }
        let Some(screen) = screen else {
            return Vec::new();
        };
        (0..size)
            .filter(|&i| screen.slots.get(i).is_none_or(Option::is_none))
            .collect()
    }
    /// Resolve a mod block only if its container opens this exact menu type.
    /// A clicked target may be left over from a previous interaction.
    fn screen_block_for_menu(&self, target: Pos, menu: &str) -> Option<String> {
        let block = &self
            .res
            .facts()
            .get(self.world.block(target.0, target.1, target.2))
            .name;
        if block.starts_with("minecraft:") {
            return None;
        }
        let mut container = None;
        self.native_block_entity_container(block, &mut container);
        let opens = container.and_then(|c| mod_menu(c.menu.as_deref()?).map(|(id, _)| id));
        (opens == Some(menu)).then(|| block.to_string())
    }

    /// Container slots (of `size`) omitted by a registered recipe-book screen for `menu`.
    pub(in crate::game) fn registered_menu_hidden_slots(menu: &str, size: usize) -> Vec<usize> {
        let Some(screen) = mod_api::RecipeBookLayout::registered_screen(menu) else {
            return Vec::new();
        };
        (0..size)
            .filter(|&i| screen.slots.get(i).is_none_or(Option::is_none))
            .collect()
    }

    /// The client layout for a content menu that has no matching block
    /// container. Every declared slot needs a finite coordinate pair.
    fn blockless_menu_screen(&self, menu: &str) -> Option<mod_api::Screen> {
        let menu_type = horizon_client::containers::mod_menu_type(menu)?;
        let mut screen = None;
        self.native_menu_screen(mod_api::__private::MenuScreenCall {
            menu,
            screen: &mut screen,
        });
        let screen = screen?;
        if screen.slots.len() != menu_type.slots
            || screen.slots.iter().any(|slot| {
                slot.as_ref()
                    .is_none_or(|slot| slot.iter().any(|coord| !coord.is_finite()))
            })
            || ![screen.width, screen.height]
                .into_iter()
                .all(|size| size.is_finite() && size > 0.0)
            || ![screen.inventory_x, screen.inventory_y]
                .into_iter()
                .all(f32::is_finite)
        {
            log::warn!(
                "Horizon: menu_screen for {menu} must have finite geometry and place all {} container slots",
                menu_type.slots
            );
            return None;
        }
        Some(screen)
    }

    /// Open the matching block's screen or the content menu type's layout.
    /// `extra` is what the server sent for this window first.
    pub(in crate::game) fn open_native_screen(
        &mut self,
        key: Pos,
        target: Option<Pos>,
        window: i32,
        menu: &str,
        extra: Option<horizon_protocol::menu_extra::Message>,
    ) -> Result<(), ()> {
        self.clear_mod_book_placement_screen();
        self.mod_screen = None;
        let block = target.and_then(|pos| self.screen_block_for_menu(pos, menu));
        let (screen, answered_extras) = mod_api::wire::published::answered_screen(|| {
            mod_api::RecipeBookLayout::registered_screen(menu).or_else(|| match &block {
                Some(block) => {
                    let mut screen = None;
                    self.native_screen(block, &mut screen);
                    screen
                }
                None => self.blockless_menu_screen(menu),
            })
        });
        if let Some(screen) = screen {
            let player_equipment =
                horizon_client::containers::mod_menu_type(menu).is_some_and(|t| t.player_equipment);
            let extras = answered_extras.unwrap_or_else(|| {
                mod_api::__private::parts_installation::menu_screen_extras(menu)
            });
            // A registration is checked when it is made; an answer comes as the mod sent it.
            let equipment = [extras.armor, extras.offhand];
            if player_equipment && !equipment.as_flattened().iter().all(|at| at.is_finite()) {
                log::warn!(
                    "Horizon: screen for {menu} must have finite armor and offhand coordinates"
                );
                return Ok(());
            }
            let sprites = &self.gui.atlas.sprites;
            let slot_icons =
                resolve_screen_slot_icons_in(sprites, menu, &screen, &extras).ok_or(())?;
            self.mod_screen = Some(OpenNativeScreen {
                layout_revision: {
                    static NEXT: std::sync::atomic::AtomicU64 =
                        std::sync::atomic::AtomicU64::new(1);
                    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                },
                key,
                window,
                block_origin: block.as_ref().and(target),
                block,
                screen,
                equipment: player_equipment.then_some(equipment),
                slot_icons,
                data: Vec::new(),
                extra,
            });
            self.begin_mod_book_placement();
            self.ensure_mod_book_catalog();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_icon_resolution_accepts_gui_sprite_ids_and_refuses_unknown_or_internal_keys() {
        let mut sprites = HashMap::new();
        sprites.insert("gui/sprites/container/slot/helmet".into(), ());
        sprites.insert("demo:gui/sprites/container/slot/upgrade".into(), ());
        sprites.insert("white".into(), ());

        assert_eq!(
            resolve_gui_sprite_key_in(&sprites, "minecraft:container/slot/helmet").as_deref(),
            Some("gui/sprites/container/slot/helmet")
        );
        assert_eq!(
            resolve_gui_sprite_key_in(&sprites, "container/slot/helmet").as_deref(),
            Some("gui/sprites/container/slot/helmet")
        );
        assert_eq!(
            resolve_gui_sprite_key_in(&sprites, "gui/sprites/container/slot/helmet").as_deref(),
            Some("gui/sprites/container/slot/helmet")
        );
        assert_eq!(
            resolve_gui_sprite_key_in(&sprites, "demo:container/slot/upgrade").as_deref(),
            Some("demo:gui/sprites/container/slot/upgrade")
        );
        assert_eq!(
            resolve_gui_sprite_key_in(&sprites, "demo:gui/sprites/container/slot/upgrade")
                .as_deref(),
            Some("demo:gui/sprites/container/slot/upgrade")
        );
        assert_eq!(resolve_gui_sprite_key_in(&sprites, "white"), None);
        assert_eq!(
            resolve_gui_sprite_key_in(&sprites, "demo:container/slot/missing"),
            None
        );
        assert_eq!(resolve_gui_sprite_key_in(&sprites, ""), None);
        assert_eq!(resolve_gui_sprite_key_in(&sprites, ":helmet"), None);
        assert_eq!(resolve_gui_sprite_key_in(&sprites, "demo:"), None);

        let valid = mod_api::Screen {
            width: 176.0,
            height: 166.0,
            slots: vec![Some([8.0, 18.0]), None, Some([26.0, 18.0])],
            ..Default::default()
        };
        let icons = |slot, id: &str| mod_api::ScreenExtras::new().slot_icon(slot, id);
        assert_eq!(
            resolve_screen_slot_icons_in(
                &sprites,
                "demo:menu",
                &valid,
                &icons(0, "minecraft:container/slot/helmet")
            ),
            Some(vec![
                Some("gui/sprites/container/slot/helmet".into()),
                None,
                None,
            ])
        );

        let unknown = "demo:container/slot/unknown";
        assert_eq!(
            resolve_screen_slot_icons_in(&sprites, "demo:menu", &valid, &icons(0, unknown)),
            None
        );
        // A hidden slot shows no icon, known or not.
        assert_eq!(
            resolve_screen_slot_icons_in(&sprites, "demo:menu", &valid, &icons(1, unknown)),
            Some(vec![None, None, None])
        );
    }

    #[test]
    fn mod_screen_pos_tracks_block_and_positionless_menus() {
        let base = OpenNativeScreen {
            layout_revision: 0,
            key: (i32::MIN, 0, 0),
            block_origin: Some((4, 65, -2)),
            window: 1,
            block: Some("demo:press".into()),
            screen: mod_api::Screen::default(),
            equipment: None,
            slot_icons: Vec::new(),
            data: Vec::new(),
            extra: None,
        };
        assert_eq!(base.pos(), Some([4, 65, -2]));

        let with_extra_pos = OpenNativeScreen {
            extra: Some(horizon_protocol::menu_extra::Message {
                window: 1,
                pos: Some([10, 70, 20]),
                data: Vec::new(),
            }),
            ..base
        };
        assert_eq!(with_extra_pos.pos(), Some([10, 70, 20]));

        let positionless = OpenNativeScreen {
            extra: Some(horizon_protocol::menu_extra::Message {
                window: 1,
                pos: None,
                data: Vec::new(),
            }),
            ..with_extra_pos
        };
        assert_eq!(positionless.pos(), None);
    }
}
