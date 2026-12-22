//! Wrapper adapters over a [`ResourceHandler`]: restricted views a mod hands out instead of
//! its whole handler, as Fabric's `InsertionOnlyStorage` and `ExtractionOnlyStorage` wrap a
//! storage. A wrapper delegates exactly, reads and the direction it allows alike, and refuses
//! the direction it restricts with 0 in any transaction; there is no simulate flag to pass
//! through, since simulation here is a transaction the caller aborts, and the wrapper hands
//! the transaction it was given to the handler inside unchanged. A wrapper never extends what
//! the handler inside allows: it does not reconfigure it either, so
//! [`set_max_stack_size`](ResourceHandler::set_max_stack_size) is refused. Wrappers compose:
//! over each other, and over a boxed handler, which is itself a handler.
//! Several handlers also combine into one with [`CombinedResourceHandler`]: indices are
//! concatenated in declaration order, as Fabric's `CombinedStorage` composes storages, reads
//! and writes route to the part owning the index, and the any-walks visit parts in declaration
//! order, keeping each part's own any-order inside it. An empty list is a legal size 0 handler.
use crate::{ResourceHandler, ServerHost, StorageSlot, Transaction};

/// A handler that only takes in: inserts and reads delegate, extraction always answers 0,
/// as Fabric's `InsertionOnlyStorage`. A machine exposing only insertion to pipes wraps its
/// handler in this and keeps extraction internal.
// no wire: a mod-side handler, invoked where it was built; never crosses the boundary.
// exhaustive: its fields are private, so mods cannot build or destructure it
#[derive(Clone)]
pub struct InsertionOnly<H> {
    handler: H,
}

impl<H> InsertionOnly<H> {
    /// `handler`, reachable for insertion and reads only.
    pub fn new(handler: H) -> Self {
        Self { handler }
    }
    /// The handler inside, unrestricted again.
    pub fn into_inner(self) -> H {
        self.handler
    }
}

impl<R, H: ResourceHandler<R>> ResourceHandler<R> for InsertionOnly<H> {
    fn backing(&self, host: &mut dyn ServerHost, index: usize) -> Option<StorageSlot> {
        self.handler.backing(host, index)
    }
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        self.handler.size(host)
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<R> {
        self.handler.resource(host, index)
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.handler.amount(host, index)
    }
    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &R) -> u32 {
        self.handler.capacity(host, index, resource)
    }
    fn is_valid(&self, host: &mut dyn ServerHost, index: usize, resource: &R) -> bool {
        self.handler.is_valid(host, index, resource)
    }
    fn insert(
        &self,
        host: &mut dyn ServerHost,
        tx: &Transaction,
        index: usize,
        resource: &R,
        amount: u32,
    ) -> u32 {
        self.handler.insert(host, tx, index, resource, amount)
    }
    fn extract(
        &self,
        _host: &mut dyn ServerHost,
        _tx: &Transaction,
        _index: usize,
        _resource: &R,
        _amount: u32,
    ) -> u32 {
        0
    }
    fn insert_any(
        &self,
        host: &mut dyn ServerHost,
        tx: &Transaction,
        resource: &R,
        amount: u32,
    ) -> u32 {
        self.handler.insert_any(host, tx, resource, amount)
    }
    fn extract_any(
        &self,
        _host: &mut dyn ServerHost,
        _tx: &Transaction,
        _resource: &R,
        _amount: u32,
    ) -> u32 {
        0
    }
}

/// A handler that only gives out: extraction and reads delegate, insertion always answers 0
/// and nothing is valid to insert, as Fabric's `ExtractionOnlyStorage`. Capacity still
/// delegates: it is the physical limit of an index, not permission to insert.
// no wire: a mod-side handler, invoked where it was built; never crosses the boundary.
// exhaustive: its fields are private, so mods cannot build or destructure it
#[derive(Clone)]
pub struct ExtractionOnly<H> {
    handler: H,
}

impl<H> ExtractionOnly<H> {
    /// `handler`, reachable for extraction and reads only.
    pub fn new(handler: H) -> Self {
        Self { handler }
    }
    /// The handler inside, unrestricted again.
    pub fn into_inner(self) -> H {
        self.handler
    }
}

impl<R, H: ResourceHandler<R>> ResourceHandler<R> for ExtractionOnly<H> {
    fn backing(&self, host: &mut dyn ServerHost, index: usize) -> Option<StorageSlot> {
        self.handler.backing(host, index)
    }
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        self.handler.size(host)
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<R> {
        self.handler.resource(host, index)
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.handler.amount(host, index)
    }
    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &R) -> u32 {
        self.handler.capacity(host, index, resource)
    }
    fn is_valid(&self, _host: &mut dyn ServerHost, _index: usize, _resource: &R) -> bool {
        false
    }
    fn insert(
        &self,
        _host: &mut dyn ServerHost,
        _tx: &Transaction,
        _index: usize,
        _resource: &R,
        _amount: u32,
    ) -> u32 {
        0
    }
    fn extract(
        &self,
        host: &mut dyn ServerHost,
        tx: &Transaction,
        index: usize,
        resource: &R,
        amount: u32,
    ) -> u32 {
        self.handler.extract(host, tx, index, resource, amount)
    }
    fn insert_any(
        &self,
        _host: &mut dyn ServerHost,
        _tx: &Transaction,
        _resource: &R,
        _amount: u32,
    ) -> u32 {
        0
    }
    fn extract_any(
        &self,
        host: &mut dyn ServerHost,
        tx: &Transaction,
        resource: &R,
        amount: u32,
    ) -> u32 {
        self.handler.extract_any(host, tx, resource, amount)
    }
}

/// One index of a handler as a handler of size 1: index 0 here is `index` inside, and every
/// other index is empty, invalid and immovable. A tank exposing one slot of a larger handler
/// wraps it in this. `insert_any` and `extract_any` reach that one index only, never the
/// handler's other indices.
// no wire: a mod-side handler, invoked where it was built; never crosses the boundary.
// exhaustive: its fields are private, so mods cannot build or destructure it
#[derive(Clone)]
pub struct SingleIndex<H> {
    handler: H,
    index: usize,
}

impl<H> SingleIndex<H> {
    /// Index `index` of `handler`, as a handler of size 1. An `index` the handler does not
    /// have makes an empty handler: reads answer nothing and writes move nothing, exactly as
    /// the handler inside answers for that index.
    pub fn new(handler: H, index: usize) -> Self {
        Self { handler, index }
    }
    /// The index inside this view exposes.
    pub fn index(&self) -> usize {
        self.index
    }
    /// The handler inside, unrestricted again.
    pub fn into_inner(self) -> H {
        self.handler
    }
    /// The index inside that `index` here maps to: only 0 maps anywhere.
    fn at(&self, index: usize) -> Option<usize> {
        (index == 0).then_some(self.index)
    }
}

impl<R, H: ResourceHandler<R>> ResourceHandler<R> for SingleIndex<H> {
    fn backing(&self, host: &mut dyn ServerHost, index: usize) -> Option<StorageSlot> {
        self.handler.backing(host, self.at(index)?)
    }
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        1
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<R> {
        self.handler.resource(host, self.at(index)?)
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.at(index)
            .map_or(0, |index| self.handler.amount(host, index))
    }
    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &R) -> u32 {
        self.at(index)
            .map_or(0, |index| self.handler.capacity(host, index, resource))
    }
    fn is_valid(&self, host: &mut dyn ServerHost, index: usize, resource: &R) -> bool {
        self.at(index)
            .is_some_and(|index| self.handler.is_valid(host, index, resource))
    }
    fn insert(
        &self,
        host: &mut dyn ServerHost,
        tx: &Transaction,
        index: usize,
        resource: &R,
        amount: u32,
    ) -> u32 {
        self.at(index).map_or(0, |index| {
            self.handler.insert(host, tx, index, resource, amount)
        })
    }
    fn extract(
        &self,
        host: &mut dyn ServerHost,
        tx: &Transaction,
        index: usize,
        resource: &R,
        amount: u32,
    ) -> u32 {
        self.at(index).map_or(0, |index| {
            self.handler.extract(host, tx, index, resource, amount)
        })
    }
    fn insert_any(
        &self,
        host: &mut dyn ServerHost,
        tx: &Transaction,
        resource: &R,
        amount: u32,
    ) -> u32 {
        self.handler.insert(host, tx, self.index, resource, amount)
    }
    fn extract_any(
        &self,
        host: &mut dyn ServerHost,
        tx: &Transaction,
        resource: &R,
        amount: u32,
    ) -> u32 {
        self.handler.extract(host, tx, self.index, resource, amount)
    }
}

/// Several handlers as one: indices concatenated in declaration order, as Fabric's
/// `CombinedStorage` composes storages. Reads and writes route to the part owning the
/// index; the any-walks visit parts in declaration order. The combined size saturates
/// at `usize::MAX`: when the parts' sizes sum past it, indexed access is truncated at
/// that cap and slots past it are not reachable by index through this handler, so keep
/// the total at or below `usize::MAX` when every slot must be index-addressable.
// no wire: a mod-side handler, invoked where it was built; never crosses the boundary.
// exhaustive: its fields are private, so mods cannot build or destructure it
#[derive(Clone)]
pub struct CombinedResourceHandler<H> {
    handlers: Vec<H>,
}

impl<H> CombinedResourceHandler<H> {
    /// `handlers` as one handler, indices concatenated in declaration order: the first
    /// handler's indices first, then the second's, and so on. An empty list is a handler
    /// of size 0.
    pub fn new(handlers: Vec<H>) -> Self {
        Self { handlers }
    }
    /// The handlers inside, in declaration order.
    pub fn handlers(&self) -> &[H] {
        &self.handlers
    }
    /// The handlers inside, in declaration order, unrestricted again.
    pub fn into_inner(self) -> Vec<H> {
        self.handlers
    }
    /// The part owning `index` and the index inside it, from the parts' current sizes:
    /// no offsets are cached, so a part that changed size since the last call routes by
    /// its size now. A part of size 0 owns no index. Routing stops at the same cap
    /// `size` saturates at: index `usize::MAX` owns nothing, even when the parts hold
    /// more slots past it.
    fn locate<R>(&self, host: &mut dyn ServerHost, index: usize) -> Option<(&H, usize)>
    where
        H: ResourceHandler<R>,
    {
        if index == usize::MAX {
            return None;
        }
        let mut rest = index;
        for handler in &self.handlers {
            let size = handler.size(host);
            if rest < size {
                return Some((handler, rest));
            }
            rest -= size;
        }
        None
    }
}

impl<R, H: ResourceHandler<R>> ResourceHandler<R> for CombinedResourceHandler<H> {
    // No `set_max_stack_size`: reconfiguring several handlers as one is not one limit, so
    // the default refusal stands, as the wrappers refuse it.
    fn backing(&self, host: &mut dyn ServerHost, index: usize) -> Option<StorageSlot> {
        let (handler, index) = self.locate::<R>(host, index)?;
        handler.backing(host, index)
    }
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        self.handlers.iter().fold(0usize, |total, handler| {
            total.saturating_add(handler.size(host))
        })
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<R> {
        let (handler, index) = self.locate::<R>(host, index)?;
        handler.resource(host, index)
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        self.locate::<R>(host, index)
            .map_or(0, |(handler, index)| handler.amount(host, index))
    }
    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &R) -> u32 {
        self.locate::<R>(host, index).map_or(0, |(handler, index)| {
            handler.capacity(host, index, resource)
        })
    }
    fn is_valid(&self, host: &mut dyn ServerHost, index: usize, resource: &R) -> bool {
        self.locate::<R>(host, index)
            .is_some_and(|(handler, index)| handler.is_valid(host, index, resource))
    }
    fn insert(
        &self,
        host: &mut dyn ServerHost,
        tx: &Transaction,
        index: usize,
        resource: &R,
        amount: u32,
    ) -> u32 {
        self.locate::<R>(host, index).map_or(0, |(handler, index)| {
            handler.insert(host, tx, index, resource, amount)
        })
    }
    fn extract(
        &self,
        host: &mut dyn ServerHost,
        tx: &Transaction,
        index: usize,
        resource: &R,
        amount: u32,
    ) -> u32 {
        self.locate::<R>(host, index).map_or(0, |(handler, index)| {
            handler.extract(host, tx, index, resource, amount)
        })
    }
    fn insert_any(
        &self,
        host: &mut dyn ServerHost,
        tx: &Transaction,
        resource: &R,
        amount: u32,
    ) -> u32 {
        let mut went = 0u32;
        for handler in &self.handlers {
            if went >= amount {
                break;
            }
            went = went.saturating_add(handler.insert_any(host, tx, resource, amount - went));
        }
        went
    }
    fn extract_any(
        &self,
        host: &mut dyn ServerHost,
        tx: &Transaction,
        resource: &R,
        amount: u32,
    ) -> u32 {
        let mut came = 0u32;
        for handler in &self.handlers {
            if came >= amount {
                break;
            }
            came = came.saturating_add(handler.extract_any(host, tx, resource, amount - came));
        }
        came
    }
}

/// A boxed handler is a handler, delegating every call including
/// [`set_max_stack_size`](ResourceHandler::set_max_stack_size): what lets a wrapper wrap a
/// `Box<dyn ResourceHandler<R>>` from a capability lookup, and a wrapper be boxed as one.
impl<R, H: ResourceHandler<R> + ?Sized> ResourceHandler<R> for Box<H> {
    fn set_max_stack_size(&self, host: &mut dyn ServerHost, tx: &Transaction, limit: u32) -> bool {
        (**self).set_max_stack_size(host, tx, limit)
    }
    fn backing(&self, host: &mut dyn ServerHost, index: usize) -> Option<StorageSlot> {
        (**self).backing(host, index)
    }
    fn size(&self, host: &mut dyn ServerHost) -> usize {
        (**self).size(host)
    }
    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<R> {
        (**self).resource(host, index)
    }
    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        (**self).amount(host, index)
    }
    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &R) -> u32 {
        (**self).capacity(host, index, resource)
    }
    fn is_valid(&self, host: &mut dyn ServerHost, index: usize, resource: &R) -> bool {
        (**self).is_valid(host, index, resource)
    }
    fn insert(
        &self,
        host: &mut dyn ServerHost,
        tx: &Transaction,
        index: usize,
        resource: &R,
        amount: u32,
    ) -> u32 {
        (**self).insert(host, tx, index, resource, amount)
    }
    fn extract(
        &self,
        host: &mut dyn ServerHost,
        tx: &Transaction,
        index: usize,
        resource: &R,
        amount: u32,
    ) -> u32 {
        (**self).extract(host, tx, index, resource, amount)
    }
    fn insert_any(
        &self,
        host: &mut dyn ServerHost,
        tx: &Transaction,
        resource: &R,
        amount: u32,
    ) -> u32 {
        (**self).insert_any(host, tx, resource, amount)
    }
    fn extract_any(
        &self,
        host: &mut dyn ServerHost,
        tx: &Transaction,
        resource: &R,
        amount: u32,
    ) -> u32 {
        (**self).extract_any(host, tx, resource, amount)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::entities::EntitiesHost;
    use crate::{HostTransaction, testing::FakeHost};
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    struct State {
        slots: RefCell<Vec<Option<(u32, u32)>>>,
        max_stack_set: Cell<bool>,
        seen_txs: RefCell<Vec<u64>>,
    }

    #[derive(Clone)]
    struct Slots {
        state: Rc<State>,
    }

    impl Slots {
        fn new(slots: Vec<Option<(u32, u32)>>) -> Self {
            Self {
                state: Rc::new(State {
                    slots: RefCell::new(slots),
                    max_stack_set: Cell::new(false),
                    seen_txs: RefCell::new(Vec::new()),
                }),
            }
        }

        fn max_stack_set(&self) -> bool {
            self.state.max_stack_set.get()
        }

        fn seen_txs(&self) -> Vec<u64> {
            self.state.seen_txs.borrow().clone()
        }

        fn amounts(&self) -> Vec<u32> {
            self.state
                .slots
                .borrow()
                .iter()
                .map(|slot| slot.map_or(0, |(_, amount)| amount))
                .collect()
        }

        fn insert_at(&self, index: usize, resource: u32, amount: u32) -> u32 {
            let mut slots = self.state.slots.borrow_mut();
            let Some(slot) = slots.get_mut(index) else {
                return 0;
            };
            match slot {
                Some((held, held_amount)) if *held == resource => {
                    let room = 10u32.saturating_sub(*held_amount);
                    let went = amount.min(room);
                    *held_amount += went;
                    went
                }
                None => {
                    let went = amount.min(10);
                    *slot = Some((resource, went));
                    went
                }
                Some(_) => 0,
            }
        }

        fn extract_at(&self, index: usize, resource: u32, amount: u32) -> u32 {
            let mut slots = self.state.slots.borrow_mut();
            let Some(slot) = slots.get_mut(index) else {
                return 0;
            };
            match slot {
                Some((held, held_amount)) if *held == resource => {
                    let came = amount.min(*held_amount);
                    *held_amount -= came;
                    if *held_amount == 0 {
                        *slot = None;
                    }
                    came
                }
                _ => 0,
            }
        }
    }

    impl ResourceHandler<u32> for Slots {
        fn set_max_stack_size(
            &self,
            _host: &mut dyn ServerHost,
            _tx: &Transaction,
            _limit: u32,
        ) -> bool {
            self.state.max_stack_set.set(true);
            true
        }
        fn backing(&self, host: &mut dyn ServerHost, index: usize) -> Option<StorageSlot> {
            if index >= self.state.slots.borrow().len() {
                return None;
            }
            Some(StorageSlot {
                level: host.level("minecraft:overworld").unwrap(),
                pos: [1, 2, 3],
                slot: index,
            })
        }
        fn size(&self, _host: &mut dyn ServerHost) -> usize {
            self.state.slots.borrow().len()
        }
        fn resource(&self, _host: &mut dyn ServerHost, index: usize) -> Option<u32> {
            self.state
                .slots
                .borrow()
                .get(index)
                .and_then(|slot| slot.map(|(resource, _)| resource))
        }
        fn amount(&self, _host: &mut dyn ServerHost, index: usize) -> u32 {
            self.state
                .slots
                .borrow()
                .get(index)
                .and_then(|slot| slot.map(|(_, amount)| amount))
                .unwrap_or(0)
        }
        fn capacity(&self, _host: &mut dyn ServerHost, index: usize, _resource: &u32) -> u32 {
            if index < self.state.slots.borrow().len() {
                10
            } else {
                0
            }
        }
        fn is_valid(&self, _host: &mut dyn ServerHost, index: usize, resource: &u32) -> bool {
            index < self.state.slots.borrow().len() && *resource != 99
        }
        fn insert(
            &self,
            _host: &mut dyn ServerHost,
            tx: &Transaction,
            index: usize,
            resource: &u32,
            amount: u32,
        ) -> u32 {
            self.state.seen_txs.borrow_mut().push(tx.0);
            self.insert_at(index, *resource, amount)
        }
        fn extract(
            &self,
            _host: &mut dyn ServerHost,
            tx: &Transaction,
            index: usize,
            resource: &u32,
            amount: u32,
        ) -> u32 {
            self.state.seen_txs.borrow_mut().push(tx.0);
            self.extract_at(index, *resource, amount)
        }
        fn insert_any(
            &self,
            _host: &mut dyn ServerHost,
            tx: &Transaction,
            resource: &u32,
            amount: u32,
        ) -> u32 {
            self.state.seen_txs.borrow_mut().push(tx.0);
            let mut went = 0;
            let len = self.state.slots.borrow().len();
            for index in (0..len).rev() {
                if went >= amount {
                    break;
                }
                went += self.insert_at(index, *resource, amount - went);
            }
            went
        }
        fn extract_any(
            &self,
            _host: &mut dyn ServerHost,
            tx: &Transaction,
            resource: &u32,
            amount: u32,
        ) -> u32 {
            self.state.seen_txs.borrow_mut().push(tx.0);
            let mut came = 0;
            let len = self.state.slots.borrow().len();
            for index in (0..len).rev() {
                if came >= amount {
                    break;
                }
                came += self.extract_at(index, *resource, amount - came);
            }
            came
        }
    }

    #[test]
    fn insertion_only_inserts_and_refuses_extraction() {
        let mut host = FakeHost::new();
        let slots = Slots::new(vec![Some((7, 4)), Some((7, 5)), None]);
        let view = InsertionOnly::new(slots.clone());

        assert_eq!(view.size(&mut host), 3);
        assert_eq!(view.resource(&mut host, 0), Some(7));
        assert_eq!(view.amount(&mut host, 0), 4);
        assert_eq!(view.capacity(&mut host, 1, &7), 10);
        assert!(view.is_valid(&mut host, 1, &7));
        assert_eq!(
            view.backing(&mut host, 2),
            Some(StorageSlot {
                level: host.level("minecraft:overworld").unwrap(),
                pos: [1, 2, 3],
                slot: 2,
            })
        );

        let capped = host.transaction(|host, tx| Ok::<_, ()>(view.insert(host, tx, 1, &7, 15)));
        assert_eq!(capped, Ok(5));
        assert_eq!(slots.amounts(), vec![4, 10, 0]);

        let filled = host.transaction(|host, tx| Ok::<_, ()>(view.insert_any(host, tx, &7, 12)));
        assert_eq!(filled, Ok(12));
        assert_eq!(slots.amounts(), vec![6, 10, 10]);
        assert_eq!(view.amount(&mut host, 2), 10);
        assert_eq!(view.amount(&mut host, 1), 10);

        let before = slots.amounts();
        let refused = host.transaction(|host, tx| {
            let direct = view.extract(host, tx, 0, &7, 4);
            let any = view.extract_any(host, tx, &7, 4);
            assert_eq!(direct, 0);
            assert_eq!(any, 0);
            Err::<(), _>(())
        });
        assert_eq!(refused, Err(()));
        assert_eq!(slots.amounts(), before);

        let max = host.transaction(|host, tx| Ok::<_, ()>(view.set_max_stack_size(host, tx, 16)));
        assert_eq!(max, Ok(false));
        assert!(!slots.max_stack_set());
    }

    #[test]
    fn extraction_only_extracts_and_refuses_insertion() {
        let mut host = FakeHost::new();
        let slots = Slots::new(vec![Some((7, 5)), None, Some((7, 6)), Some((8, 2))]);
        let view = ExtractionOnly::new(slots.clone());

        assert_eq!(view.size(&mut host), 4);
        assert_eq!(view.resource(&mut host, 0), Some(7));
        assert_eq!(view.amount(&mut host, 2), 6);
        assert_eq!(view.capacity(&mut host, 1, &7), 10);
        assert!(!view.is_valid(&mut host, 1, &7));

        let before = slots.amounts();
        let refused = host.transaction(|host, tx| {
            let direct = view.insert(host, tx, 0, &7, 5);
            let any = view.insert_any(host, tx, &7, 5);
            assert_eq!(direct, 0);
            assert_eq!(any, 0);
            Ok::<_, ()>(())
        });
        assert_eq!(refused, Ok(()));
        assert_eq!(slots.amounts(), before);

        let took = host.transaction(|host, tx| {
            let same = view.extract(host, tx, 0, &7, 2);
            let other = view.extract(host, tx, 3, &7, 2);
            assert_eq!(same, 2);
            assert_eq!(other, 0);
            Ok::<_, ()>(same + other)
        });
        assert_eq!(took, Ok(2));
        assert_eq!(slots.amounts(), vec![3, 0, 6, 2]);

        let drained = host.transaction(|host, tx| Ok::<_, ()>(view.extract_any(host, tx, &7, 4)));
        assert_eq!(drained, Ok(4));
        assert_eq!(slots.amounts(), vec![3, 0, 2, 2]);

        let rest = host.transaction(|host, tx| Ok::<_, ()>(view.extract_any(host, tx, &7, 10)));
        assert_eq!(rest, Ok(5));
        assert_eq!(slots.amounts(), vec![0, 0, 0, 2]);

        let max = host.transaction(|host, tx| Ok::<_, ()>(view.set_max_stack_size(host, tx, 16)));
        assert_eq!(max, Ok(false));
        assert!(!slots.max_stack_set());
    }

    #[test]
    fn single_index_maps_one_index() {
        let mut host = FakeHost::new();
        let slots = Slots::new(vec![None, Some((7, 10)), Some((8, 1))]);
        let view = SingleIndex::new(slots.clone(), 1);

        assert_eq!(view.size(&mut host), 1);
        assert_eq!(view.index(), 1);
        assert_eq!(view.resource(&mut host, 0), Some(7));
        assert_eq!(view.amount(&mut host, 0), 10);
        assert_eq!(view.capacity(&mut host, 0, &7), 10);
        assert!(!view.is_valid(&mut host, 0, &99));
        assert_eq!(
            view.backing(&mut host, 0),
            Some(StorageSlot {
                level: host.level("minecraft:overworld").unwrap(),
                pos: [1, 2, 3],
                slot: 1,
            })
        );

        assert_eq!(view.resource(&mut host, 1), None);
        assert_eq!(view.amount(&mut host, 1), 0);
        assert_eq!(view.capacity(&mut host, 1, &7), 0);
        assert!(!view.is_valid(&mut host, 1, &7));
        assert_eq!(view.backing(&mut host, 1), None);
        let out_of_range = host.transaction(|host, tx| {
            let inserted = view.insert(host, tx, 1, &7, 5);
            let extracted = view.extract(host, tx, 1, &7, 5);
            assert_eq!(inserted, 0);
            assert_eq!(extracted, 0);
            Ok::<_, ()>(())
        });
        assert_eq!(out_of_range, Ok(()));

        let filled = host.transaction(|host, tx| Ok::<_, ()>(view.insert_any(host, tx, &9, 5)));
        assert_eq!(filled, Ok(0));
        assert_eq!(slots.amounts(), vec![0, 10, 1]);

        let drained = host.transaction(|host, tx| Ok::<_, ()>(view.extract_any(host, tx, &7, 10)));
        assert_eq!(drained, Ok(10));
        assert_eq!(slots.amounts(), vec![0, 0, 1]);

        let inserted = host.transaction(|host, tx| Ok::<_, ()>(view.insert(host, tx, 0, &9, 4)));
        assert_eq!(inserted, Ok(4));
        assert_eq!(slots.amounts(), vec![0, 4, 1]);

        let inner = view.into_inner();
        assert_eq!(inner.resource(&mut host, 0), None);
        assert_eq!(inner.resource(&mut host, 1), Some(9));
        assert_eq!(inner.amount(&mut host, 1), 4);
        assert_eq!(inner.resource(&mut host, 2), Some(8));
        assert_eq!(inner.amount(&mut host, 2), 1);
    }

    #[test]
    fn wrappers_compose_over_a_boxed_handler() {
        let mut host = FakeHost::new();

        let inner = Slots::new(vec![None, None]);
        let boxed: Box<dyn ResourceHandler<u32>> = Box::new(inner.clone());
        let insertion = InsertionOnly::new(boxed);
        let inserted =
            host.transaction(|host, tx| Ok::<_, ()>(insertion.insert(host, tx, 0, &7, 5)));
        assert_eq!(inserted, Ok(5));
        assert_eq!(inner.amount(&mut host, 0), 5);
        let extracted = host.transaction(|host, tx| {
            let direct = insertion.extract(host, tx, 0, &7, 5);
            let any = insertion.extract_any(host, tx, &7, 5);
            assert_eq!(direct, 0);
            assert_eq!(any, 0);
            Ok::<_, ()>(())
        });
        assert_eq!(extracted, Ok(()));
        assert_eq!(inner.amount(&mut host, 0), 5);

        let extract_slots = Slots::new(vec![Some((7, 4))]);
        let extraction: Box<dyn ResourceHandler<u32>> =
            Box::new(ExtractionOnly::new(extract_slots.clone()));
        let took = host.transaction(|host, tx| Ok::<_, ()>(extraction.extract(host, tx, 0, &7, 2)));
        assert_eq!(took, Ok(2));
        assert_eq!(extract_slots.amount(&mut host, 0), 2);
        let refused = host.transaction(|host, tx| {
            let inserted = extraction.insert(host, tx, 0, &7, 5);
            let any = extraction.insert_any(host, tx, &7, 5);
            assert_eq!(inserted, 0);
            assert_eq!(any, 0);
            Ok::<_, ()>(())
        });
        assert_eq!(refused, Ok(()));
        assert_eq!(extract_slots.amount(&mut host, 0), 2);

        let plain_slots = Slots::new(vec![None]);
        let plain: Box<dyn ResourceHandler<u32>> = Box::new(plain_slots.clone());
        let set = host.transaction(|host, tx| Ok::<_, ()>(plain.set_max_stack_size(host, tx, 16)));
        assert_eq!(set, Ok(true));
        assert!(plain_slots.max_stack_set());

        let nested_slots = Slots::new(vec![None, None]);
        let nested = SingleIndex::new(InsertionOnly::new(nested_slots.clone()), 1);
        let landed = host.transaction(|host, tx| Ok::<_, ()>(nested.insert_any(host, tx, &7, 5)));
        assert_eq!(landed, Ok(5));
        assert_eq!(nested.amount(&mut host, 0), 5);
        assert_eq!(nested_slots.amount(&mut host, 0), 0);
        assert_eq!(nested_slots.amount(&mut host, 1), 5);
        let refused = host.transaction(|host, tx| {
            let any = nested.extract_any(host, tx, &7, 5);
            assert_eq!(any, 0);
            Ok::<_, ()>(())
        });
        assert_eq!(refused, Ok(()));
        assert_eq!(nested_slots.amount(&mut host, 1), 5);
    }

    #[test]
    fn combined_routes_indices_across_the_seam() {
        let mut host = FakeHost::new();
        let first = Slots::new(vec![Some((7, 4)), None]);
        let second = Slots::new(vec![Some((8, 3)), Some((7, 2)), None]);
        let combined = CombinedResourceHandler::new(vec![first.clone(), second.clone()]);

        assert_eq!(combined.size(&mut host), 5);
        assert_eq!(combined.handlers().len(), 2);
        let resources: Vec<Option<u32>> = (0..5).map(|i| combined.resource(&mut host, i)).collect();
        assert_eq!(resources, vec![Some(7), None, Some(8), Some(7), None]);
        let amounts: Vec<u32> = (0..5).map(|i| combined.amount(&mut host, i)).collect();
        assert_eq!(amounts, vec![4, 0, 3, 2, 0]);
        assert_eq!(combined.capacity(&mut host, 1, &7), 10);
        assert_eq!(combined.capacity(&mut host, 2, &8), 10);
        assert!(combined.is_valid(&mut host, 1, &7));
        assert!(!combined.is_valid(&mut host, 2, &99));
        // Backing answers from the owning part, with that part's local slot.
        assert_eq!(
            combined.backing(&mut host, 3),
            Some(StorageSlot {
                level: host.level("minecraft:overworld").unwrap(),
                pos: [1, 2, 3],
                slot: 1,
            })
        );

        assert_eq!(combined.resource(&mut host, 5), None);
        assert_eq!(combined.amount(&mut host, 5), 0);
        assert_eq!(combined.capacity(&mut host, 5, &7), 0);
        assert!(!combined.is_valid(&mut host, 5, &7));
        assert_eq!(combined.backing(&mut host, 5), None);
        let out_of_range = host.transaction(|host, tx| {
            let inserted = combined.insert(host, tx, 5, &7, 5);
            let extracted = combined.extract(host, tx, 5, &7, 5);
            Ok::<_, ()>((inserted, extracted))
        });
        assert_eq!(out_of_range, Ok((0, 0)));

        // Indexed writes land in the owning part only.
        let wrote = host.transaction(|host, tx| {
            let inserted = combined.insert(host, tx, 2, &8, 5);
            let extracted = combined.extract(host, tx, 0, &7, 3);
            Ok::<_, ()>((inserted, extracted))
        });
        assert_eq!(wrote, Ok((5, 3)));
        assert_eq!(first.amounts(), vec![1, 0]);
        assert_eq!(second.amounts(), vec![8, 2, 0]);

        let parts = combined.into_inner();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[1].amounts(), vec![8, 2, 0]);
    }

    #[test]
    fn combined_any_walks_parts_in_declaration_order() {
        let mut host = FakeHost::new();
        let first = Slots::new(vec![None, None]);
        let second = Slots::new(vec![None, None]);
        let combined = CombinedResourceHandler::new(vec![first.clone(), second.clone()]);

        // The first part fills completely before the second part sees any; inside a part
        // its own reverse any-order still applies, so the second part's 5 land in slot 1.
        let filled =
            host.transaction(|host, tx| Ok::<_, ()>(combined.insert_any(host, tx, &7, 25)));
        assert_eq!(filled, Ok(25));
        assert_eq!(first.amounts(), vec![10, 10]);
        assert_eq!(second.amounts(), vec![0, 5]);

        // Extraction also drains the first part first: 10 from its slot 1, then 2 from
        // slot 0, and the second part is untouched.
        let drained =
            host.transaction(|host, tx| Ok::<_, ()>(combined.extract_any(host, tx, &7, 12)));
        assert_eq!(drained, Ok(12));
        assert_eq!(first.amounts(), vec![8, 0]);
        assert_eq!(second.amounts(), vec![0, 5]);

        let rest = host.transaction(|host, tx| Ok::<_, ()>(combined.extract_any(host, tx, &7, 99)));
        assert_eq!(rest, Ok(13));
        assert_eq!(first.amounts(), vec![0, 0]);
        assert_eq!(second.amounts(), vec![0, 0]);
    }

    #[test]
    fn combined_empty_and_zero_size_parts() {
        let mut host = FakeHost::new();
        let empty = CombinedResourceHandler::<Slots>::new(vec![]);
        assert_eq!(empty.size(&mut host), 0);
        assert_eq!(empty.resource(&mut host, 0), None);
        assert_eq!(empty.amount(&mut host, 0), 0);
        assert_eq!(empty.capacity(&mut host, 0, &7), 0);
        assert!(!empty.is_valid(&mut host, 0, &7));
        assert_eq!(empty.backing(&mut host, 0), None);
        let refused = host.transaction(|host, tx| {
            let inserted = empty.insert_any(host, tx, &7, 5);
            let extracted = empty.extract_any(host, tx, &7, 5);
            let capped = empty.set_max_stack_size(host, tx, 16);
            Ok::<_, ()>((inserted, extracted, capped))
        });
        assert_eq!(refused, Ok((0, 0, false)));

        let middle = Slots::new(vec![Some((7, 3))]);
        let combined = CombinedResourceHandler::new(vec![
            Slots::new(vec![]),
            middle.clone(),
            Slots::new(vec![]),
        ]);
        assert_eq!(combined.size(&mut host), 1);
        assert_eq!(combined.resource(&mut host, 0), Some(7));
        assert_eq!(combined.amount(&mut host, 0), 3);
        let filled = host.transaction(|host, tx| Ok::<_, ()>(combined.insert_any(host, tx, &7, 4)));
        assert_eq!(filled, Ok(4));
        assert_eq!(middle.amounts(), vec![7]);
    }

    #[test]
    fn combined_hands_the_same_transaction_to_every_part() {
        let mut host = FakeHost::new();
        let first = Slots::new(vec![None]);
        let second = Slots::new(vec![None]);
        let combined = CombinedResourceHandler::new(vec![first.clone(), second.clone()]);

        // One transaction reaches both parts unchanged, so the game's journal rolls both
        // back together on abort; the adapter opens no transaction of its own.
        let aborted = host.transaction(|host, tx| {
            let went = combined.insert_any(host, tx, &7, 15);
            assert_eq!(went, 15);
            assert_eq!(first.seen_txs(), vec![tx.0]);
            assert_eq!(second.seen_txs(), vec![tx.0]);
            Err::<(), _>(())
        });
        assert_eq!(aborted, Err(()));
        assert_eq!(first.seen_txs(), second.seen_txs());

        let capped =
            host.transaction(|host, tx| Ok::<_, ()>(combined.set_max_stack_size(host, tx, 16)));
        assert_eq!(capped, Ok(false));
        assert!(!first.max_stack_set());
        assert!(!second.max_stack_set());
    }

    #[test]
    fn combined_composes_with_insertion_only_and_storage_views() {
        let mut host = FakeHost::new();
        let first = Slots::new(vec![None, None]);
        let second = Slots::new(vec![Some((7, 6))]);
        let combined = CombinedResourceHandler::new(vec![
            InsertionOnly::new(first.clone()),
            InsertionOnly::new(second.clone()),
        ]);

        let filled =
            host.transaction(|host, tx| Ok::<_, ()>(combined.insert_any(host, tx, &7, 12)));
        assert_eq!(filled, Ok(12));
        assert_eq!(first.amounts(), vec![2, 10]);
        assert_eq!(second.amounts(), vec![6]);

        let refused = host.transaction(|host, tx| {
            let direct = combined.extract(host, tx, 2, &7, 6);
            let any = combined.extract_any(host, tx, &7, 6);
            Ok::<_, ()>((direct, any))
        });
        assert_eq!(refused, Ok((0, 0)));
        assert_eq!(second.amounts(), vec![6]);

        // A storage view walk over the combined handler visits every index once, in order.
        let views: Vec<_> =
            crate::content::storage_view::storage_views(&mut host, &combined).collect();
        let indices: Vec<usize> = views.iter().map(|view| view.index()).collect();
        assert_eq!(indices, vec![0, 1, 2]);
        let amounts: Vec<u32> = views.iter().map(|view| view.amount(&mut host)).collect();
        assert_eq!(amounts, vec![2, 10, 6]);
    }

    #[test]
    fn combined_size_saturates_and_index_routing_stops_at_the_cap() {
        let mut host = FakeHost::new();

        // A minimal huge handler that reports near-maximum size and holds one item at its last index.
        struct NearMaxHandler {
            size: usize,
            resource: u32,
            amount: Cell<u32>,
        }

        impl ResourceHandler<u32> for NearMaxHandler {
            fn size(&self, _host: &mut dyn ServerHost) -> usize {
                self.size
            }
            fn resource(&self, _host: &mut dyn ServerHost, index: usize) -> Option<u32> {
                (index == self.size - 1).then_some(self.resource)
            }
            fn amount(&self, _host: &mut dyn ServerHost, index: usize) -> u32 {
                if index == self.size - 1 {
                    self.amount.get()
                } else {
                    0
                }
            }
            fn capacity(&self, _host: &mut dyn ServerHost, index: usize, _resource: &u32) -> u32 {
                if index < self.size { 10 } else { 0 }
            }
            fn is_valid(&self, _host: &mut dyn ServerHost, index: usize, resource: &u32) -> bool {
                index == self.size - 1 && *resource == self.resource
            }
            fn insert(
                &self,
                _host: &mut dyn ServerHost,
                _tx: &Transaction,
                index: usize,
                resource: &u32,
                amount: u32,
            ) -> u32 {
                if index == self.size - 1 && *resource == self.resource {
                    let went = amount.min(10u32.saturating_sub(self.amount.get()));
                    self.amount.set(self.amount.get() + went);
                    went
                } else {
                    0
                }
            }
            fn extract(
                &self,
                _host: &mut dyn ServerHost,
                _tx: &Transaction,
                index: usize,
                resource: &u32,
                amount: u32,
            ) -> u32 {
                if index == self.size - 1 && *resource == self.resource {
                    let came = amount.min(self.amount.get());
                    self.amount.set(self.amount.get() - came);
                    came
                } else {
                    0
                }
            }
            fn insert_any(
                &self,
                host: &mut dyn ServerHost,
                tx: &Transaction,
                resource: &u32,
                amount: u32,
            ) -> u32 {
                self.insert(host, tx, self.size - 1, resource, amount)
            }
            fn extract_any(
                &self,
                host: &mut dyn ServerHost,
                tx: &Transaction,
                resource: &u32,
                amount: u32,
            ) -> u32 {
                self.extract(host, tx, self.size - 1, resource, amount)
            }
        }

        let huge = NearMaxHandler {
            size: usize::MAX - 1,
            resource: 7,
            amount: Cell::new(5),
        };
        let second = Slots::new(vec![Some((7, 3)), Some((8, 4))]);
        let combined: CombinedResourceHandler<Box<dyn ResourceHandler<u32>>> =
            CombinedResourceHandler::new(vec![Box::new(huge), Box::new(second.clone())]);
        let check = second.clone();

        // combined.size() saturates at usize::MAX
        assert_eq!(combined.size(&mut host), usize::MAX);

        // index usize::MAX - 2 routes to the huge part's last index (usize::MAX - 2)
        assert_eq!(combined.resource(&mut host, usize::MAX - 2), Some(7));
        assert_eq!(combined.amount(&mut host, usize::MAX - 2), 5);

        // Indexed insert at usize::MAX - 2 moves the amount
        let inserted = host
            .transaction(|host, tx| Ok::<_, ()>(combined.insert(host, tx, usize::MAX - 2, &7, 3)));
        assert_eq!(inserted, Ok(3));
        assert_eq!(combined.amount(&mut host, usize::MAX - 2), 8);

        // index usize::MAX - 1 routes to the second part's slot 0
        assert_eq!(combined.resource(&mut host, usize::MAX - 1), Some(7));
        assert_eq!(combined.amount(&mut host, usize::MAX - 1), 3);

        // Indexed insert at usize::MAX - 1 lands there
        let inserted = host
            .transaction(|host, tx| Ok::<_, ()>(combined.insert(host, tx, usize::MAX - 1, &7, 2)));
        assert_eq!(inserted, Ok(2));
        assert_eq!(combined.amount(&mut host, usize::MAX - 1), 5);

        // Index usize::MAX answers empty
        assert_eq!(combined.resource(&mut host, usize::MAX), None);
        assert_eq!(combined.amount(&mut host, usize::MAX), 0);
        assert_eq!(combined.capacity(&mut host, usize::MAX, &7), 0);
        assert!(!combined.is_valid(&mut host, usize::MAX, &7));
        assert_eq!(combined.backing(&mut host, usize::MAX), None);

        // Indexed insert at usize::MAX does nothing
        let inserted =
            host.transaction(|host, tx| Ok::<_, ()>(combined.insert(host, tx, usize::MAX, &7, 5)));
        assert_eq!(inserted, Ok(0));

        // Indexed extract at usize::MAX returns 0
        let extracted =
            host.transaction(|host, tx| Ok::<_, ()>(combined.extract(host, tx, usize::MAX, &7, 3)));
        assert_eq!(extracted, Ok(0));

        // Second part's slot 1, past the cap, is untouched.
        assert_eq!(check.amounts(), vec![5, 4]);
    }
}
