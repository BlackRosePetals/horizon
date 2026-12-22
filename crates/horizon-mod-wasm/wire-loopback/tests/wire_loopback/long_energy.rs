use super::*;

#[test]
fn wire_loopback_long_energy_provider_carries_amounts_past_u32() {
    mod_api::__private::initialize().unwrap();
    let _phase = mod_api::__private::PhaseOwner::scope(mod_api::__private::ModPhase::World);
    use mod_api::{
        ItemCapabilityProvider, ItemProviderOf, LongEnergyHandler, ServerHost, Transaction,
    };
    const PAST_U32: u64 = u32::MAX as u64 + 5;
    struct Energy(u64);
    impl LongEnergyHandler for Energy {
        fn amount(&self, _: &mut dyn ServerHost) -> u64 {
            self.0
        }
        fn capacity(&self, _: &mut dyn ServerHost) -> u64 {
            u64::MAX
        }
        fn insert(&self, _: &mut dyn ServerHost, _: &Transaction, _: u64) -> u64 {
            0
        }
        fn extract(&self, _: &mut dyn ServerHost, _: &Transaction, _: u64) -> u64 {
            0
        }
    }
    struct World;
    impl mod_api::Host for World {}
    mod_api::impl_host_areas!(World);
    impl ServerHost for World {}
    mod_api::impl_server_host_areas!(World);
    let place = mod_api::ItemPlace::PlayerSlot {
        player: 19,
        slot: 3,
    };
    let provider: Arc<dyn ItemCapabilityProvider<dyn LongEnergyHandler>> = Arc::new(
        |_: &mut dyn ServerHost, place: &mod_api::ItemPlace| match place {
            mod_api::ItemPlace::PlayerSlot {
                player: 19,
                slot: 3,
            } => Some(Box::new(Energy(PAST_U32)) as Box<dyn LongEnergyHandler>),
            _ => None,
        },
    );
    let mut out = Writer::new();
    {
        let _scope = guest::resource_scope();
        out.put(&ItemProviderOf::LongEnergyHandler(provider));
    }
    let mut cx = boundary::Cx::default();
    let module = WasmMod {
        group: 0,
        subscribed: &[],
        listeners: &[],
        corrupt: false,
    };
    cx.module = &module;
    let decoded: ItemProviderOf = {
        let _scope = unsafe { boundary::resource_scope(&mut cx, true) };
        Reader::decode(out.bytes()).unwrap()
    };
    let ItemProviderOf::LongEnergyHandler(provider) = decoded else {
        panic!("wrong typed provider")
    };
    let energy = provider.provide(&mut World, &place).unwrap();
    assert_eq!(energy.amount(&mut World), PAST_U32);
    assert_eq!(energy.capacity(&mut World), u64::MAX);
}

/// The SDK of c666da0ce8, revision 3, has no `LongEnergyHandler`: its mod gets such a provider as
/// one of an unknown type, which its lookups pass over, and every other as before.
#[test]
fn an_older_mod_gets_a_long_energy_provider_as_an_unknown_one() {
    use mod_api::{EnergyHandler, ItemPlace, ItemProviderOf, LongEnergyHandler, ServerHost};
    let sent = |provider: ItemProviderOf| -> ItemProviderOf {
        let mut out = Writer::for_revision(3);
        {
            let _scope = guest::resource_scope();
            out.put(&provider);
        }
        assert!(out.error().is_none());
        let mut cx = boundary::Cx::default();
        let module = WasmMod::default();
        cx.module = &module;
        let _scope = unsafe { boundary::resource_scope(&mut cx, true) };
        Reader::for_revision(out.bytes(), 3).take().unwrap()
    };
    let long = |_: &mut dyn ServerHost, _: &ItemPlace| None::<Box<dyn LongEnergyHandler>>;
    let short = |_: &mut dyn ServerHost, _: &ItemPlace| None::<Box<dyn EnergyHandler>>;
    assert!(matches!(
        sent(ItemProviderOf::LongEnergyHandler(Arc::new(long))),
        ItemProviderOf::Own(_)
    ));
    assert!(matches!(
        sent(ItemProviderOf::EnergyHandler(Arc::new(short))),
        ItemProviderOf::EnergyHandler(_)
    ));
}
