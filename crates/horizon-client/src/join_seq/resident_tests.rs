use super::{JoinSeq, Joined, ResidentList, ResidentSlot};

#[derive(Clone, Debug)]
struct Numbered {
    value: i32,
    join: JoinSeq,
}
impl Numbered {
    fn new(value: i32) -> Self {
        Self {
            value,
            join: JoinSeq::UNJOINED,
        }
    }
}
crate::impl_joined!(Numbered);

use std::{cell::Cell, rc::Rc};

#[test]
fn joined_lift_leaves_a_spawn_buffer_and_keeps_the_original_numbers() {
    fn check<const DIRECT: bool>() {
        let mut owners: super::JoinList<_, DIRECT> = (1..=2).map(Numbered::new).collect();
        let joins: Vec<_> = owners.iter().map(Joined::join_seq).collect();
        let taken = owners.lift();
        assert!(owners.is_empty());
        assert_eq!(taken.iter().map(|e| e.value).collect::<Vec<_>>(), [1, 2]);
        owners.push(Numbered::new(3));
        let spawned = owners[0].join;
        assert!(spawned > joins[1]);
        owners.restore(taken, super::RestoreOrder::SurvivorsFirst);
        assert_eq!(
            owners.iter().map(|e| e.value).collect::<Vec<_>>(),
            [1, 2, 3]
        );
        for (index, join) in joins.into_iter().chain([spawned]).enumerate() {
            assert_eq!(owners.locate(join), Some(index));
        }
    }
    check::<true>();
    check::<false>();
}

#[test]
fn restore_respects_both_pass_orders_with_and_without_spawns() {
    for (order, expected) in [
        (super::RestoreOrder::SurvivorsFirst, [1, 2, 3]),
        (super::RestoreOrder::SpawnsFirst, [3, 1, 2]),
    ] {
        let mut owners: super::JoinList<_> = (1..=2).map(Numbered::new).collect();
        let joins: Vec<_> = owners.iter().map(Joined::join_seq).collect();
        let taken = owners.lift();
        owners.push(Numbered::new(3));
        owners.restore(taken, order);
        assert_eq!(owners.iter().map(|e| e.value).collect::<Vec<_>>(), expected);
        for join in joins {
            assert!(owners.locate(join).is_some());
        }
        let taken = owners.lift();
        owners.restore(taken, order);
        assert_eq!(owners.iter().map(|e| e.value).collect::<Vec<_>>(), expected);
    }
}

#[test]
fn extraction_keeps_identity_and_restores_the_original_position() {
    let mut list: super::JoinList<_> = (1..=3).map(Numbered::new).collect();
    let joins: Vec<_> = list.iter().map(Joined::join_seq).collect();
    assert!(list.extract(JoinSeq::UNJOINED).is_none());
    let mut owner = list.extract(joins[1]).unwrap();
    assert_eq!(owner.value, 2);
    assert_eq!(list.locate(joins[1]), None);
    assert_eq!(list.iter().map(|e| e.value).collect::<Vec<_>>(), [1, 3]);
    owner.value = 20;
    list.put_back(1, owner);
    assert_eq!(list.iter().map(|e| e.value).collect::<Vec<_>>(), [1, 20, 3]);
    for (index, join) in joins.into_iter().enumerate() {
        assert_eq!(list.locate(join), Some(index));
    }
}

#[test]
fn put_back_clamps_a_position_invalidated_by_other_removals() {
    let mut list: super::JoinList<_> = (1..=3).map(Numbered::new).collect();
    let join = list[2].join;
    let owner = list.extract(join).unwrap();
    list.remove(0);
    list.put_back(2, owner);
    assert_eq!(list.iter().map(|e| e.value).collect::<Vec<_>>(), [2, 3]);
    assert_eq!(list.locate(join), Some(1));
    let owner = list.extract(join).unwrap();
    list.clear();
    list.put_back(usize::MAX, owner);
    assert_eq!(list.locate(join), Some(0));
}

#[test]
fn resident_lookup_tracks_numbered_owners_across_membership_changes() {
    let mut list: ResidentList<_> = (1..=3).map(Numbered::new).collect();
    let joins: Vec<_> = list.iter().map(Joined::join_seq).collect();
    assert!(joins.iter().all(|join| join.is_joined()));
    assert!(joins.windows(2).all(|pair| pair[0] < pair[1]));
    for (index, &join) in joins.iter().enumerate() {
        assert_eq!(list.locate(join), Some(index));
    }
    let removed = list.remove(0);
    assert_eq!(list.locate(joins[0]), None);
    list.retain(|entity| entity.value != 2);
    assert_eq!(list.locate(joins[1]), None);
    assert_eq!(list.locate(joins[2]), Some(0));
    let taken = list.lift();
    list.push(Numbered::new(4));
    let spawned = list[0].join;
    assert!(spawned > joins[2]);
    assert_eq!(list.locate(joins[2]), None);
    list.restore(taken, super::RestoreOrder::SurvivorsFirst);
    assert_eq!(list.locate(joins[2]), Some(0));
    assert_eq!(list.locate(spawned), Some(1));
    list.push(removed);
    assert_eq!(list.locate(joins[0]), Some(2));
    list.clear();
    for join in joins.into_iter().chain([spawned]) {
        assert_eq!(list.locate(join), None);
    }
}

#[test]
fn singleton_lookup_survives_extract_and_rejects_replaced_owners() {
    let mut slot = ResidentSlot::default();
    slot.install(Numbered::new(1)).unwrap();
    let join = slot.as_ref().unwrap().join;
    assert!(join.is_joined());
    assert_eq!(slot.locate(join), Some(0));
    let owner = slot.extract().unwrap();
    assert_eq!(slot.locate(join), None);
    slot.install(owner).unwrap();
    assert_eq!(slot.as_ref().unwrap().join, join);
    assert_eq!(slot.locate(join), Some(0));
    slot.replace(Numbered::new(2));
    let replacement = slot.as_ref().unwrap().join;
    assert!(replacement > join);
    assert_eq!(slot.locate(join), None);
    assert_eq!(slot.locate(replacement), Some(0));
    slot.discard();
    assert_eq!(slot.locate(replacement), None);
}

#[test]
fn resident_restore_keeps_spawn_buffer_and_snapshot_order() {
    let mut list = ResidentList::default();
    for value in [1, 2, 3] {
        list.push(Numbered::new(value));
    }
    let snapshot = list.to_vec();
    let mut taken = list.lift();
    list.push(Numbered::new(4));
    taken.retain_mut(|value| {
        value.value *= 10;
        value.value != 20
    });
    list.restore(taken, super::RestoreOrder::SurvivorsFirst);
    assert_eq!(
        list.iter().map(|e| e.value).collect::<Vec<_>>(),
        [10, 30, 4]
    );
    assert_eq!(
        snapshot.iter().map(|e| e.value).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert_eq!(list.remove(1).value, 30);
    assert_eq!(list.drain(..1).map(|e| e.value).collect::<Vec<_>>(), [10]);
    assert_eq!(list[0].value, 4);
}

#[test]
fn resident_append_preserves_spawn_buffer_before_survivors() {
    let mut list: ResidentList<_> = [1, 2].into_iter().map(Numbered::new).collect();
    let mut taken = list.lift();
    list.push(Numbered::new(3));
    taken.retain(|e| e.value != 1);
    list.append(&mut taken);
    assert_eq!(list.iter().map(|e| e.value).collect::<Vec<_>>(), [3, 2]);
    assert!(taken.is_empty());
}

#[test]
fn resident_owners_drop_only_on_discard() {
    struct Owner(Rc<Cell<usize>>, JoinSeq);
    impl Joined for Owner {
        fn join_seq(&self) -> JoinSeq {
            self.1
        }
        fn set_join_seq(&mut self, join: JoinSeq) {
            self.1 = join;
        }
    }
    impl Drop for Owner {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }
    let dropped = Rc::new(Cell::new(0));
    let mut list = ResidentList::default();
    for _ in 0..3 {
        list.push(Owner(dropped.clone(), JoinSeq::UNJOINED));
    }
    let taken = list.lift();
    list.push(Owner(dropped.clone(), JoinSeq::UNJOINED));
    assert_eq!(dropped.get(), 0);
    list.restore(taken, super::RestoreOrder::SurvivorsFirst);
    assert_eq!(dropped.get(), 0);
    list.clear();
    assert_eq!(dropped.get(), 4);
    list.push(Owner(dropped.clone(), JoinSeq::UNJOINED));
    drop(list);
    assert_eq!(dropped.get(), 5);
}
