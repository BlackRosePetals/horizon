use super::*;

pub(super) struct RenderNonLivingHooks;
impl RenderNonLivingHooks {
    pub(super) fn render_non_living_pre(
        &self,
        _: &dyn mod_api::ClientHost,
        event: &mut mod_api::RenderNonLivingPreEvent<'_>,
    ) -> mod_api::Flow {
        event.draw.set_light(event.entity.id);
        if event.kind == "minecraft:oak_boat" {
            mod_api::Flow::Cancel
        } else {
            mod_api::Flow::Continue
        }
    }
    pub(super) fn render_non_living_post(
        &self,
        _: &dyn mod_api::ClientHost,
        event: &mut mod_api::RenderNonLivingPostEvent<'_>,
    ) {
        event.draw.set_light(event.entity.id + 1);
    }
}

/// A wasm mod reads the entity's type and state, draws, and cancels, across the wire.
#[test]
fn a_wasm_mod_hides_an_entity_and_draws_beside_another() {
    mod_api::__private::initialize().unwrap();
    let _phase = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
    struct Client;
    impl mod_api::Host for Client {}
    mod_api::impl_host_areas!(Client);
    impl mod_api::ClientHost for Client {}
    mod_api::impl_client_host_areas!(Client);
    struct Draw(u32);
    impl mod_api::BlockEntityDrawContext for Draw {
        fn set_light(&mut self, value: u32) {
            self.0 = value;
        }
    }
    install_counter();
    let module = WasmMod::default();
    let entity: mod_api::EntityRenderState = mod_api::__private::built::EntityRenderState {
        id: 7,
        partial: 0.5,
        age: 1.0,
        yaw: 90.0,
        pitch: 0.0,
        living: None,
        item: None,
        values: Default::default(),
    }
    .into();
    for (kind, hidden) in [("minecraft:oak_boat", true), ("minecraft:item", false)] {
        let mut draw = Draw(0);
        let flow = module.render_non_living_pre(
            &Client,
            &mut mod_api::RenderNonLivingPreEvent {
                kind,
                entity: &entity,
                draw: &mut draw,
                cancelled: false,
            },
        );
        assert_eq!(flow == mod_api::Flow::Cancel, hidden, "{kind}");
        assert_eq!(draw.0, 7);
    }
    let mut draw = Draw(0);
    module.render_non_living_post(
        &Client,
        &mut mod_api::RenderNonLivingPostEvent {
            kind: "minecraft:item",
            entity: &entity,
            draw: &mut draw,
        },
    );
    assert_eq!(draw.0, 8);
}
