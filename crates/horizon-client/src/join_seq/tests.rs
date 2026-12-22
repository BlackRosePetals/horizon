use super::*;

#[derive(Clone, Debug)]
struct Entity {
    join: JoinSeq,
    value: u32,
}
crate::impl_joined!(Entity);
#[derive(Debug)]
struct E {
    join: JoinSeq,
}
crate::impl_joined!(E);

/// A numbered entity put back lands by its join number; a new one goes last.
#[test]
fn put_back_keeps_the_join_order() {
    let mut list: JoinList<E> = JoinList::default();
    for _ in 0..3 {
        list.push(E {
            join: JoinSeq::UNJOINED,
        });
    }
    let first = list.remove(0);
    let first_seq = first.join;
    list.put_back(0, first);
    assert_eq!(list[0].join, first_seq, "back before the later joins");
    list.push(E {
        join: JoinSeq::UNJOINED,
    });
    let seqs: Vec<_> = list.iter().map(|e| e.join).collect();
    assert!(seqs.windows(2).all(|w| w[0] < w[1]), "{seqs:?}");
    assert_eq!(seqs.len(), 4);
}

fn entity(value: u32) -> Entity {
    Entity {
        join: JoinSeq::UNJOINED,
        value,
    }
}

#[test]
fn stamps_track_every_mutable_boundary_and_preserve_reads() {
    let writes: &[fn(&mut JoinList<Entity>)] = &[
        |l| {
            l[0].value += 1;
        },
        |l| {
            l.get_mut(0);
        },
        |l| {
            l.last_mut();
        },
        |l| {
            l.get_disjoint_mut([0, 1]).unwrap();
        },
        |l| {
            l.iter_mut();
        },
        |l| {
            for _ in &mut *l {}
        },
        |l| {
            l.update(0, |_| ());
        },
        |l| {
            l.for_each_mut(|_| ());
        },
        |l| {
            l.retain(|_| true);
        },
        |l| {
            l.retain_mut(|_| true);
        },
        |l| {
            l.extract_if(|_| false);
        },
        |l| {
            l.drain(0..0);
        },
        |l| {
            l.swap(0, 0);
        },
        |l| {
            l.remove(0);
        },
        |l| {
            l.swap_remove(0);
        },
        |l| {
            l.pop();
        },
        |l| {
            l.truncate(100);
        },
        |l| {
            l.clear();
        },
        |l| {
            l.push(entity(9));
        },
        |l| {
            l.insert(0, entity(9));
        },
        |l| {
            l.extend([]);
        },
        |l| {
            l.extract(JoinSeq::UNJOINED);
        },
        |l| {
            l.put_back(0, entity(9));
        },
        |l| {
            l.append(&mut JoinList::default());
        },
        |l| {
            l.restore(JoinList::default(), RestoreOrder::SpawnsFirst);
        },
    ];
    for write in writes {
        let mut list: JoinList<_> = (1..=3).map(entity).collect();
        let stamp = list.stamp();
        let _ = (list.len(), list[0].value, list.iter().count());
        for _ in &list {}
        assert_eq!(list.stamp(), stamp);
        write(&mut list);
        assert_ne!(list.stamp(), stamp);
    }
    let mut list: JoinList<_> = (1..=3).map(entity).collect();
    let stamp = list.stamp();
    assert_ne!(list.clone().stamp(), stamp);
    assert_ne!(JoinList::<Entity>::default().stamp(), stamp);
    let mut target = JoinList::default();
    target.append(&mut list);
    assert_ne!(list.stamp(), stamp);
    for order in [RestoreOrder::SurvivorsFirst, RestoreOrder::SpawnsFirst] {
        let stamp = target.stamp();
        let pass = target.lift();
        assert_ne!(target.stamp(), stamp);
        assert_ne!(pass.stamp(), stamp);
        target.restore(pass, order);
        assert_ne!(target.stamp(), stamp);
    }
}

#[test]
fn restricted_state_edits_and_store_back_invalidate_stamps() {
    let mut list = JoinList::<_, false>::default();
    list.push(Bound {
        join: JoinSeq::UNJOINED,
        lifetime: Default::default(),
    });
    let stamp = list.stamp();
    list.update(0, |_| ());
    assert_ne!(list.stamp(), stamp);
    let stamp = list.stamp();
    list.for_each_mut(|_| ());
    assert_ne!(list.stamp(), stamp);
    let stamp = list.stamp();
    assert!(list.store_back(0, list[0].clone()));
    assert_ne!(list.stamp(), stamp);
}

fn snapshot(list: &JoinList<Entity>) -> Vec<(u32, JoinSeq)> {
    list.iter().map(|e| (e.value, e.join)).collect()
}

#[test]
fn locate_finds_ordered_reordered_and_temporarily_absent_owners() {
    let mut list = JoinList::<Entity>::default();
    assert_eq!(list.locate(JoinSeq::UNJOINED), None);
    list.extend((0..5).map(entity));
    let joins: Vec<_> = list.iter().map(Joined::join_seq).collect();
    for (i, &join) in joins.iter().enumerate() {
        assert_eq!(list.locate(join), Some(i));
    }
    list.swap(0, 4);
    list.swap(1, 3);
    for (i, owner) in list.iter().enumerate() {
        assert_eq!(list.locate(owner.join), Some(i));
    }
    let taken = list.remove(2);
    assert_eq!(list.locate(taken.join), None);
    let join = taken.join;
    list.insert(2, taken);
    assert_eq!(list.locate(join), Some(2));
    let mut taken = std::mem::take(&mut list);
    assert_eq!(list.locate(join), None);
    list.push(entity(99));
    list.append(&mut taken);
    assert_eq!(list.locate(join), Some(3));
}

#[test]
fn min_join_and_missing_locate_follow_every_reordering() {
    let mut list: JoinList<Entity> = JoinList::default();
    assert_eq!(list.min_join(), None);
    list.extend((0..5).map(entity));
    let joins: Vec<_> = list.iter().map(Joined::join_seq).collect();
    assert_eq!(list.min_join(), Some(joins[0]));
    // A join below the resident minimum and one past the end are absent.
    assert_eq!(list.locate(JoinSeq(joins[0].get() - 1)), None);
    assert_eq!(list.locate(JoinSeq::MAX), None);
    // Out-of-order storage still answers both questions by scan.
    list.swap(0, 4);
    assert_eq!(list.min_join(), Some(joins[0]));
    for (i, owner) in list.iter().enumerate() {
        assert_eq!(list.locate(owner.join), Some(i));
    }
    // An old join put back at the front, and a restore with spawns first,
    // reorder storage without losing either answer.
    let front = list.remove(4);
    list.put_back(0, front);
    assert_eq!(list.min_join(), Some(joins[0]));
    assert_eq!(list.locate(joins[0]), Some(0));
    let taken = list.lift();
    list.push(entity(99));
    list.restore(taken, RestoreOrder::SpawnsFirst);
    assert_eq!(list.min_join(), Some(joins[0]));
    for owner in list.iter() {
        assert!(list.locate(owner.join).is_some());
    }
    assert_eq!(list.locate(JoinSeq(joins[0].get() - 1)), None);
    // Survivors-first restore of an in-order pass stays answerable.
    let taken = list.lift();
    list.restore(taken, RestoreOrder::SurvivorsFirst);
    assert_eq!(list.min_join(), Some(joins[0]));
    // A state edit that renumbers a row of a fresh ordered list drops the
    // fast path without losing either answer.
    let mut renumbered: JoinList<Entity> = (0..5).map(entity).collect();
    let second = renumbered[1].join;
    renumbered.update(0, |e| e.join = JoinSeq::MAX);
    assert_eq!(renumbered.min_join(), Some(second));
    assert_eq!(renumbered.locate(JoinSeq::MAX), Some(0));
}

#[test]
fn min_join_and_locate_follow_the_append_seam_from_ordered_lists() {
    // A fresh batch appended before a larger older batch breaks the seam
    // even though both halves are join-ordered on their own: the minimum
    // is the older batch's first row, not this list's first row.
    let mut older: JoinList<Entity> = (1..=4).map(entity).collect();
    let older_joins: Vec<_> = older.iter().map(Joined::join_seq).collect();
    let mut fresh: JoinList<Entity> = (5..=6).map(entity).collect();
    fresh.append(&mut older);
    assert_eq!(fresh.min_join(), Some(older_joins[0]));
    for (index, owner) in fresh.iter().enumerate() {
        assert_eq!(fresh.locate(owner.join), Some(index));
    }
    assert_eq!(fresh.locate(JoinSeq::MAX), None);
    // The production shape of that seam is a spawns-first restore of a
    // bound pass: a bound list reads the seam through its binding.
    let journal = residency::Journal::default();
    let mut list: JoinList<Entity> = (1..=4).map(entity).collect();
    list.bind_residency(&journal, journal_owner(), |e| (e.value, e.join));
    let older_joins: Vec<_> = list.iter().map(Joined::join_seq).collect();
    let taken = list.lift();
    list.push(entity(5));
    list.push(entity(6));
    list.restore(taken, RestoreOrder::SpawnsFirst);
    assert_eq!(list.min_join(), Some(older_joins[0]));
    for (index, owner) in list.iter().enumerate() {
        assert_eq!(list.locate(owner.join), Some(index));
    }
    assert_eq!(list.locate(JoinSeq::MAX), None);
}

#[test]
fn min_join_and_locate_follow_put_back_and_insert_from_ordered_lists() {
    // An old join put back out of place clears the fast path on its own;
    // starting from an already swapped list would leave it already clear.
    let mut list: JoinList<Entity> = (0..5).map(entity).collect();
    let joins: Vec<_> = list.iter().map(Joined::join_seq).collect();
    let front = list.remove(0);
    list.put_back(3, front);
    assert_eq!(list.min_join(), Some(joins[0]));
    for (index, owner) in list.iter().enumerate() {
        assert_eq!(list.locate(owner.join), Some(index));
    }
    // The same out-of-place placement through insert.
    let mut list: JoinList<Entity> = (0..5).map(entity).collect();
    let joins: Vec<_> = list.iter().map(Joined::join_seq).collect();
    let front = list.remove(0);
    list.insert(3, front);
    assert_eq!(list.min_join(), Some(joins[0]));
    for (index, owner) in list.iter().enumerate() {
        assert_eq!(list.locate(owner.join), Some(index));
    }
}

#[test]
fn locate_keeps_binary_hit_selection_for_duplicate_joins() {
    let mut list: JoinList<_> = (0..16).map(entity).collect();
    let duplicate = list[13].clone();
    list[14] = duplicate;
    // Preserve the old helper's binary hit, not the linear first match.
    assert_eq!(list.locate(list[13].join), Some(14));
}

#[test]
fn store_back_uses_its_supplied_slot_without_searching() {
    use horizon_mod_runtime::attachments::{AttachmentLifetime, HasAttachmentLifetime};
    use std::cell::Cell;
    #[derive(Clone, Default)]
    struct Counted {
        join: JoinSeq,
        reads: Cell<usize>,
        lifetime: AttachmentLifetime,
    }
    impl Joined for Counted {
        fn join_seq(&self) -> JoinSeq {
            self.reads.set(self.reads.get() + 1);
            self.join
        }
        fn set_join_seq(&mut self, join: JoinSeq) {
            self.join = join;
        }
    }
    impl HasAttachmentLifetime for Counted {
        fn attachment_lifetime(&mut self) -> &mut AttachmentLifetime {
            &mut self.lifetime
        }
    }
    let mut list: JoinList<_, false> = (0..16).map(|_| Counted::default()).collect();
    for owner in &list {
        owner.reads.set(0);
    }
    let clone = list[7].clone();
    assert!(list.store_back(7, clone));
    // The clone's key is read once. The direct candidate is checked once;
    // replacement stores the clone's count, and no peers are consulted.
    assert_eq!(list[7].reads.get(), 1);
    assert!(
        list.iter()
            .enumerate()
            .all(|(i, owner)| i == 7 || owner.reads.get() == 0)
    );
}

#[derive(Clone)]
struct Bound {
    join: JoinSeq,
    lifetime: horizon_mod_runtime::attachments::AttachmentLifetime,
}
crate::impl_joined!(Bound);
impl horizon_mod_runtime::attachments::HasAttachmentLifetime for Bound {
    fn attachment_lifetime(&mut self) -> &mut horizon_mod_runtime::attachments::AttachmentLifetime {
        &mut self.lifetime
    }
}

#[test]
fn store_back_preserves_join_and_registration_after_reordering() {
    use horizon_mod_runtime::attachments::{
        AttachmentLifetime, Attachments, index::AttachmentIndex,
    };
    use std::sync::{Arc, Mutex};
    let index = Arc::new(Mutex::new(AttachmentIndex::default()));
    let mut map = Attachments::default();
    let lifetime = AttachmentLifetime::new(map.bind_index(&index, 1u32));
    let registration = lifetime.registration().unwrap();
    let mut list = JoinList::<_, false>::default();
    list.push(Bound {
        join: JoinSeq::UNJOINED,
        lifetime,
    });
    list.push(Bound {
        join: JoinSeq::UNJOINED,
        lifetime: AttachmentLifetime::default(),
    });
    let join = list[0].join;
    let other = list[1].join;
    assert_ne!(join, other);
    let tick_clone = list[0].clone();
    list.swap(0, 1);
    assert!(list.store_back(0, tick_clone));
    assert_eq!(list.locate(join), Some(1));
    assert_eq!(list[0].join, other);
    assert!(registration.same_registration(&list[1].lifetime.registration().unwrap()));
    let mut gone = list.remove(1).clone();
    assert_eq!(list.locate(join), None);
    assert!(!list.store_back(0, gone.clone()));
    gone.join = JoinSeq::UNJOINED;
    list.push(gone);
    assert_ne!(list[1].join, join);
    assert_eq!(list.locate(join), None);
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "entity edit overwrote its registration")]
fn bound_update_rejects_whole_entity_overwrite() {
    use horizon_mod_runtime::attachments::{
        AttachmentLifetime, Attachments, index::AttachmentIndex,
    };
    use std::sync::{Arc, Mutex};
    let index = Arc::new(Mutex::new(AttachmentIndex::default()));
    let mut map = Attachments::default();
    let mut list = JoinList::<_, false>::default();
    list.push(Bound {
        join: JoinSeq::UNJOINED,
        lifetime: AttachmentLifetime::new(map.bind_index(&index, 1u32)),
    });
    list.update(0, |owner| *owner = owner.clone());
}

#[test]
fn scoped_edits_preserve_order_and_keep_results_local_to_each_entity() {
    let mut list: JoinList<_> = (1..=3).map(entity).collect();
    let joins: Vec<_> = list.iter().map(Joined::join_seq).collect();
    assert_eq!(
        list.update(1, |e| {
            e.value += 10;
            e.value
        }),
        12
    );
    let mut visited = Vec::new();
    list.for_each_mut(|e| {
        if e.value == 12 {
            return;
        }
        visited.push(e.value);
        e.value *= 2;
    });
    assert_eq!(visited, [1, 3]);
    assert_eq!(
        snapshot(&list),
        [(2, joins[0]), (12, joins[1]), (6, joins[2])]
    );
}

#[test]
fn collection_insert_and_extend_only_number_new_entities() {
    let old = JoinSeq::next();
    let another = JoinSeq::next();
    let mut list: JoinList<_> = [
        entity(1),
        Entity {
            join: old,
            value: 2,
        },
    ]
    .into_iter()
    .collect();
    let first = list[0].join;
    list.insert(1, entity(3));
    let inserted = list[1].join;
    list.extend([
        entity(4),
        Entity {
            join: another,
            value: 5,
        },
    ]);
    assert!(old < first && first < inserted && inserted < list[3].join);
    assert_eq!(
        snapshot(&list),
        [
            (1, first),
            (3, inserted),
            (2, old),
            (4, list[3].join),
            (5, another)
        ]
    );
}

#[test]
fn scoped_edits_exclude_mutated_elements_and_preserve_order() {
    let mut list: JoinList<_> = (0..5).map(entity).collect();
    let stamp = list.stamp();
    list.with_one_and_rest(2, |at, before, after| {
        assert_eq!(before.iter().map(|x| x.value).collect::<Vec<_>>(), [0, 1]);
        assert_eq!(after.iter().map(|x| x.value).collect::<Vec<_>>(), [3, 4]);
        at.value = 20;
    })
    .unwrap();
    assert_ne!(list.stamp(), stamp);

    list.with_two_and_rest(3, 1, |first, second, before, between, after| {
        assert_eq!((first.value, second.value), (3, 1));
        assert_eq!(before.iter().map(|x| x.value).collect::<Vec<_>>(), [0]);
        assert_eq!(between.iter().map(|x| x.value).collect::<Vec<_>>(), [20]);
        assert_eq!(after.iter().map(|x| x.value).collect::<Vec<_>>(), [4]);
        first.value = 30;
        second.value = 10;
    })
    .unwrap();
    assert_eq!(
        list.iter().map(|x| x.value).collect::<Vec<_>>(),
        [0, 10, 20, 30, 4]
    );
    let stamp = list.stamp();
    assert!(list.with_one_and_rest(5, |_, _, _| ()).is_none());
    assert!(list.with_two_and_rest(2, 2, |_, _, _, _, _| ()).is_none());
    assert!(list.with_two_and_rest(0, 5, |_, _, _, _, _| ()).is_none());
    assert_eq!(list.stamp(), stamp);
}

#[test]
fn removals_and_retention_preserve_survivor_numbers_and_order() {
    let mut list: JoinList<_> = (1..=7).map(entity).collect();
    let before = snapshot(&list);
    assert_eq!(list.remove(1).value, 2);
    assert_eq!(list.swap_remove(1).value, 3);
    list.retain(|e| e.value != 4);
    list.retain_mut(|e| {
        e.value *= 10;
        e.value != 50
    });
    assert_eq!(
        snapshot(&list),
        [(10, before[0].1), (70, before[6].1), (60, before[5].1)]
    );
    let [first, last] = list.get_disjoint_mut([0, 2]).unwrap();
    first.value += 1;
    last.value += 1;
    assert_eq!(
        snapshot(&list),
        [(11, before[0].1), (70, before[6].1), (61, before[5].1)]
    );
}

#[test]
fn partial_drain_and_swap_keep_the_remaining_joins() {
    let mut list: JoinList<_> = (1..=6).map(entity).collect();
    let before = snapshot(&list);
    {
        let mut drain = list.drain(1..4);
        assert_eq!(drain.next().unwrap().join, before[1].1);
        // Dropping a partially consumed drain still removes its whole range.
    }
    list.swap(0, 2);
    assert_eq!(snapshot(&list), [before[5], before[4], before[0]]);
    assert_eq!(list.pop().unwrap().join, before[0].1);
    list.truncate(1);
    assert_eq!(snapshot(&list), [before[5]]);
    list.clear();
    assert!(list.is_empty());
}

#[test]
fn append_preserves_batch_numbers_and_receiver_order() {
    let mut list = JoinList::<Entity>::default();
    for value in 1..=2 {
        list.push(Entity {
            join: JoinSeq::UNJOINED,
            value,
        });
    }
    let joins: Vec<_> = list.iter().map(Joined::join_seq).collect();
    let mut taken = std::mem::take(&mut list);
    list.push(Entity {
        join: JoinSeq::UNJOINED,
        value: 3,
    });
    let fresh = list[0].join;
    list.append(&mut taken);
    assert!(taken.is_empty());
    assert_eq!(list.iter().map(|e| e.value).collect::<Vec<_>>(), [3, 1, 2]);
    assert_eq!(
        list.iter().map(Joined::join_seq).collect::<Vec<_>>(),
        [fresh, joins[0], joins[1]]
    );
    assert!(joins.into_iter().all(|join| join < fresh));
}

fn journal_list() -> (JoinList<Entity>, residency::Journal) {
    let journal = residency::Journal::default();
    let mut list: JoinList<_> = (1..=3).map(entity).collect();
    list.bind_residency(&journal, journal_owner(), |e| (e.value, e.join));
    (list, journal)
}
fn journal_owner() -> residency::Owner {
    residency::Owner {
        dimension: mod_api::DimensionKey::OVERWORLD,
        kind: residency::Kind::Mob,
    }
}
fn key(entity: &Entity) -> residency::Identity {
    residency::Identity::new(entity.value, entity.join).unwrap()
}
fn changes(journal: &residency::Journal) -> Vec<residency::Change> {
    let mut events = Vec::new();
    journal.drain_into(&mut events);
    events
        .into_iter()
        .map(|e| {
            assert_eq!(e.owner, journal_owner());
            e.change
        })
        .collect()
}

#[test]
fn journal_owned_pass_handoff_closes_each_lift_exactly_once() {
    use residency::Change::{Lifted, Restored};
    let (mut list, journal) = journal_list();
    let original: Vec<_> = list.iter().map(key).collect();
    changes(&journal);
    let mut pass = list.lift();
    list.restore(pass.take_owned_pass(), RestoreOrder::SurvivorsFirst);
    assert!(pass.is_empty());
    let next = list.lift();
    list.restore(next, RestoreOrder::SurvivorsFirst);
    drop(pass);
    assert_eq!(list.iter().map(key).collect::<Vec<_>>(), original);
    assert_eq!(changes(&journal), [Lifted, Restored, Lifted, Restored]);
}

#[test]
fn journal_records_every_permanent_list_operation_and_only_removed_owners() {
    use residency::Change::{Install, Remove};
    let (mut list, journal) = journal_list();
    let keys: Vec<_> = list.iter().map(key).collect();
    assert_eq!(
        changes(&journal),
        keys.iter().copied().map(Install).collect::<Vec<_>>()
    );
    list.insert(1, entity(4));
    let inserted = key(&list[1]);
    assert_eq!(list.remove(1).value, 4);
    assert_eq!(list.swap_remove(1).value, 2);
    assert_eq!(list.pop().unwrap().value, 3);
    list.truncate(100);
    list.clear();
    assert!(list.pop().is_none());
    assert_eq!(
        changes(&journal),
        [
            Install(inserted),
            Remove(inserted),
            Remove(keys[1]),
            Remove(keys[2]),
            Remove(keys[0])
        ]
    );
    list.extend((5..=8).map(entity));
    let keys: Vec<_> = list.iter().map(key).collect();
    changes(&journal);
    list.retain_mut(|e| e.value != 6);
    assert_eq!(list.extract_if(|e| e.value == 7).next().unwrap().value, 7);
    drop(list.drain(..1));
    list.retain(|_| false);
    assert!(list.is_empty());
    assert_eq!(
        changes(&journal),
        [
            Remove(keys[1]),
            Remove(keys[2]),
            Remove(keys[0]),
            Remove(keys[3])
        ]
    );
    list.push(entity(9));
    let last = key(&list[0]);
    assert_eq!(list.into_iter().next().unwrap().value, 9);
    assert_eq!(changes(&journal), [Install(last), Remove(last)]);
    let (list, journal) = journal_list();
    let keys: Vec<_> = list.iter().map(key).collect();
    changes(&journal);
    drop(list);
    assert_eq!(
        changes(&journal),
        keys.into_iter().map(Remove).collect::<Vec<_>>()
    );
    for id in [0, 7] {
        let mut list = JoinList::default();
        list.push(entity(id));
        list.bind_residency(&journal, journal_owner(), |e| (e.value, e.join));
        let expected: Vec<_> = residency::Identity::new(id, list[0].join)
            .map(Remove)
            .into_iter()
            .collect();
        changes(&journal);
        list.retain_mut(|e| {
            e.value = 70;
            e.join = JoinSeq::next();
            false
        });
        assert_eq!(changes(&journal), expected);
    }
}

#[test]
fn lazy_mutable_extraction_keeps_unvisited_rows_and_original_identity() {
    let (mut list, journal) = journal_list();
    let keys: Vec<_> = list.iter().map(key).collect();
    changes(&journal);
    let mut visited = Vec::new();
    {
        let mut extracted = list.extract_if_mut(|row| {
            visited.push(row.value);
            row.value += 10;
            row.join = JoinSeq::next();
            true
        });
        assert_eq!(extracted.next().unwrap().value, 11);
    }
    assert_eq!(visited, [1]);
    assert_eq!(changes(&journal), [residency::Change::Remove(keys[0])]);
    assert_eq!(list.iter().map(key).collect::<Vec<_>>(), keys[1..]);
}

#[test]
fn lazy_mutable_extraction_panics_without_retiring_current_edits() {
    let (mut list, journal) = journal_list();
    let keys: Vec<_> = list.iter().map(key).collect();
    changes(&journal);
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut iter = list.extract_if_mut(|row| {
            let value = row.value;
            row.value += 10;
            // Binding access during a predicate must not hold a journal lock.
            assert!(changes(&journal).is_empty());
            assert_ne!(value, 2, "predicate panic");
            true
        });
        assert_eq!(iter.next().unwrap().value, 11);
        assert_eq!(changes(&journal), [residency::Change::Remove(keys[0])]);
        iter.next();
    }));
    assert!(panic.is_err());
    assert!(changes(&journal).is_empty());
    assert_eq!(
        list.iter().map(|row| row.join).collect::<Vec<_>>(),
        keys[1..].iter().map(|key| key.join).collect::<Vec<_>>()
    );
    assert_eq!(
        list.iter().map(|row| row.value).collect::<Vec<_>>(),
        [12, 3]
    );
}

#[test]
fn journal_panicking_extract_if_keeps_events_and_survivors_in_sync() {
    let (mut list, journal) = journal_list();
    let keys: Vec<_> = list.iter().map(key).collect();
    changes(&journal);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        list.extract_if(|e| {
            assert_ne!(e.value, 2, "predicate panic");
            true
        });
    }));
    assert!(result.is_err());
    assert_eq!(changes(&journal), [residency::Change::Remove(keys[0])]);
    assert_eq!(list.iter().map(key).collect::<Vec<_>>(), keys[1..]);
}

#[test]
fn journal_forgotten_drain_preserves_the_undrained_owner() {
    let (mut list, journal) = journal_list();
    list.truncate(1);
    let survivor = key(&list[0]);
    changes(&journal);
    std::mem::forget(list.drain(0..0));
    assert_eq!(list.iter().map(key).collect::<Vec<_>>(), [survivor]);
    assert!(changes(&journal).is_empty());
}

#[test]
fn journal_forgotten_extract_if_preserves_the_unselected_owner() {
    let (mut list, journal) = journal_list();
    list.truncate(1);
    let survivor = key(&list[0]);
    changes(&journal);
    std::mem::forget(list.extract_if(|_| false));
    assert_eq!(list.iter().map(key).collect::<Vec<_>>(), [survivor]);
    assert!(changes(&journal).is_empty());
}

#[test]
fn journal_extraction_has_distinct_put_back_and_retirement_terminals() {
    use residency::Change::{Extract, PutBack, Remove};
    let (mut list, journal) = journal_list();
    let keys: Vec<_> = list.iter().map(key).collect();
    changes(&journal);
    let first = list.extract(keys[0].join).unwrap();
    assert_eq!(list.locate(keys[0].join), None);
    list.put_back(0, first);
    assert_eq!(
        snapshot(&list).iter().map(|e| e.0).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    let _ = list.extract(keys[1].join).unwrap();
    list.retire_extracted(2, keys[1].join);
    assert_eq!(
        changes(&journal),
        [
            Extract(keys[0]),
            PutBack(keys[0]),
            Extract(keys[1]),
            Remove(keys[1])
        ]
    );
    assert_eq!(list.locate(keys[1].join), None);
}

#[test]
fn journal_lift_and_both_restore_orders_never_reinstall_survivors() {
    use residency::Change::{Install, Lifted, Remove, Restored};
    for (order, expected) in [
        (RestoreOrder::SurvivorsFirst, [1, 3, 4]),
        (RestoreOrder::SpawnsFirst, [4, 1, 3]),
    ] {
        let (mut list, journal) = journal_list();
        let removed = key(&list[1]);
        changes(&journal);
        let mut taken = list.lift();
        list.push(entity(4));
        let spawned = key(&list[0]);
        let _ = taken.remove(1);
        list.restore(taken, order);
        assert_eq!(
            changes(&journal),
            [Lifted, Install(spawned), Remove(removed), Restored]
        );
        assert_eq!(list.iter().map(|e| e.value).collect::<Vec<_>>(), expected);
    }
}

#[test]
fn journal_restore_admits_an_unbound_batch_without_reinstalling_the_spawn_buffer() {
    use residency::Change::Install;
    for (order, expected) in [
        (RestoreOrder::SurvivorsFirst, [4, 5, 1, 2, 3]),
        (RestoreOrder::SpawnsFirst, [1, 2, 3, 4, 5]),
    ] {
        let (mut list, journal) = journal_list();
        changes(&journal);
        let staged: JoinList<_> = (4..=5).map(entity).collect();
        let admitted: Vec<_> = staged.iter().map(key).collect();
        list.restore(staged, order);
        assert_eq!(
            changes(&journal),
            [Install(admitted[0]), Install(admitted[1])]
        );
        assert_eq!(list.iter().map(|e| e.value).collect::<Vec<_>>(), expected);
    }
}

#[test]
fn journal_unbound_admission_preserves_an_enclosing_lift() {
    use residency::Change::{Install, Lifted, Restored};
    for order in [RestoreOrder::SurvivorsFirst, RestoreOrder::SpawnsFirst] {
        let (mut list, journal) = journal_list();
        let original = snapshot(&list);
        changes(&journal);
        let outer = list.lift();
        assert_eq!(changes(&journal), [Lifted]);
        let staged: JoinList<_> = [entity(4)].into_iter().collect();
        let admitted = key(&staged[0]);
        list.restore(staged, order);
        assert_eq!(changes(&journal), [Install(admitted)]);
        assert_eq!(list.locate(original[0].1), None);
        assert_eq!(snapshot(&outer), original);
        let inner = list.lift();
        list.restore(inner, order);
        assert_eq!(changes(&journal), [Lifted, Restored]);
        list.restore(outer, order);
        assert_eq!(changes(&journal), [Restored]);
        let mut expected = original;
        let added = (admitted.id.get(), admitted.join);
        match order {
            RestoreOrder::SurvivorsFirst => expected.push(added),
            RestoreOrder::SpawnsFirst => expected.insert(0, added),
        }
        assert_eq!(snapshot(&list), expected);
    }
}

#[test]
fn journal_snapshots_are_detached_and_delayed_ids_install_only_after_assignment() {
    use residency::Change::{Install, Remove};
    let (mut list, journal) = journal_list();
    changes(&journal);
    let mut snapshot = list.clone();
    snapshot.clear();
    snapshot.push(entity(99));
    drop(snapshot.into_iter());
    assert!(changes(&journal).is_empty());
    list.clear();
    changes(&journal);
    list.push(entity(0));
    let join = list[0].join;
    assert!(changes(&journal).is_empty());
    list.update(0, |e| e.value = 7);
    list.id_assigned(0);
    let assigned = residency::Identity::new(7, join).unwrap();
    list.clear();
    assert_eq!(changes(&journal), [Install(assigned), Remove(assigned)]);
}

#[test]
fn journal_epoch_rebind_reinstalls_live_members_and_updates_the_producer() {
    use residency::Change::Install;
    let (mut list, mut journal) = journal_list();
    let stale = journal.clone();
    journal.reset_epoch();
    list.push(entity(4));
    assert!(changes(&journal).is_empty());
    assert!(changes(&stale).is_empty());
    let keys: Vec<_> = list.iter().map(key).collect();
    list.bind_residency(&journal, journal_owner(), |e| (e.value, e.join));
    assert_eq!(
        changes(&journal),
        keys.into_iter().map(Install).collect::<Vec<_>>()
    );
    assert!(changes(&stale).is_empty());
    list.push(entity(5));
    assert_eq!(changes(&journal), [Install(key(&list[4]))]);
}

#[test]
fn journal_singleton_replacement_and_extraction_have_distinct_terminals() {
    use residency::Change::{Extract, Install, PutBack, Remove};
    let journal = residency::Journal::default();
    let mut slot = super::ResidentSlot::default();
    slot.bind_residency(&journal, journal_owner(), |e: &Entity| (e.value, e.join));
    slot.install(entity(1)).unwrap();
    let first = key(slot.as_ref().unwrap());
    assert!(!slot.install(entity(99)).unwrap_err().join.is_joined());
    assert_eq!(changes(&journal), [Install(first)]);
    let held = slot.extract().unwrap();
    assert_eq!(slot.locate(first.join), None);
    slot.replace(entity(2));
    let nested = key(slot.as_ref().unwrap());
    slot.put_back(held);
    assert_eq!(key(slot.as_ref().unwrap()), first);
    assert_eq!(
        changes(&journal),
        [
            Extract(first),
            Install(nested),
            Remove(nested),
            PutBack(first)
        ]
    );
    slot.replace(entity(4));
    let replacement = key(slot.as_ref().unwrap());
    assert_eq!(changes(&journal), [Remove(first), Install(replacement)]);
    assert_eq!(slot.locate(first.join), None);
    let _ = slot.extract().unwrap();
    slot.retire_extracted(4, replacement.join);
    slot.discard();
    assert_eq!(
        changes(&journal),
        [Extract(replacement), Remove(replacement)]
    );
    slot.replace(entity(3));
    let last = key(slot.as_ref().unwrap());
    assert_eq!(changes(&journal), [Install(last)]);
    drop(slot);
    assert_eq!(changes(&journal), [Remove(last)]);
}

#[test]
fn journal_singleton_delayed_id_and_rebind_report_the_actual_owner() {
    use residency::{
        Change::{Install, Remove},
        Event, Kind, Owner,
    };
    let journal = residency::Journal::default();
    let home = Owner {
        kind: Kind::Dragon,
        ..journal_owner()
    };
    let away = Owner {
        dimension: mod_api::DimensionKey::NETHER,
        ..home
    };
    let mut slot = super::ResidentSlot::default();
    slot.replace(entity(0));
    slot.bind_residency(&journal, home, |e| (e.value, e.join));
    assert!(changes(&journal).is_empty());
    let join = slot.as_ref().unwrap().join;
    slot.as_mut().unwrap().value = 7;
    slot.id_assigned();
    let identity = residency::Identity::new(7, join).unwrap();
    let mut events = Vec::new();
    journal.drain_into(&mut events);
    assert_eq!(
        events,
        [Event {
            owner: home,
            change: Install(identity)
        }]
    );
    events.clear();
    slot.bind_residency(&journal, away, |e| (e.value, e.join));
    journal.drain_into(&mut events);
    assert_eq!(
        events,
        [
            Event {
                owner: home,
                change: Remove(identity)
            },
            Event {
                owner: away,
                change: Install(identity)
            }
        ]
    );
    events.clear();
    slot.discard();
    drop(slot);
    journal.drain_into(&mut events);
    assert_eq!(
        events,
        [Event {
            owner: away,
            change: Remove(identity)
        }]
    );
}

#[test]
fn journal_resident_wrapper_shares_lift_and_delayed_assignment_protocol() {
    use residency::Change::{Install, Lifted, Remove, Restored};
    let journal = residency::Journal::default();
    let mut list: super::ResidentList<_> = (1..=2).map(entity).collect();
    list.bind_residency(&journal, journal_owner(), |e| (e.value, e.join));
    let original: Vec<_> = list.iter().map(key).collect();
    assert_eq!(
        changes(&journal),
        original.into_iter().map(Install).collect::<Vec<_>>()
    );
    let taken = list.lift();
    list.push(entity(3));
    let spawned = key(&list[0]);
    list.restore(taken, super::RestoreOrder::SurvivorsFirst);
    assert_eq!(list.iter().map(|e| e.value).collect::<Vec<_>>(), [1, 2, 3]);
    assert_eq!(changes(&journal), [Lifted, Install(spawned), Restored]);
    list.clear();
    changes(&journal);
    list.push(entity(0));
    let join = list[0].join;
    list.update(0, |e| e.value = 7);
    list.id_assigned(0);
    list.clear();
    let assigned = residency::Identity::new(7, join).unwrap();
    assert_eq!(changes(&journal), [Install(assigned), Remove(assigned)]);
}

const SINGLETON_OWNER: residency::Owner = residency::Owner {
    dimension: mod_api::DimensionKey::OVERWORLD,
    kind: residency::Kind::Dragon,
};

fn slot_lookup(
    table: &mut residency::table::EntityTable,
    slot: &super::ResidentSlot<Entity>,
    id: u32,
) -> residency::table::EntityLookup<u32> {
    table.entity_lookup(&SINGLETON_OWNER.dimension, id, |at| {
        if at.owner != SINGLETON_OWNER {
            return None;
        }
        slot.locate(at.join).map(|_| {
            let entity = slot.as_ref().unwrap();
            residency::table::SourceEntity {
                id: entity.value,
                value: entity.value,
            }
        })
    })
}

#[test]
fn journal_singleton_table_keeps_extraction_and_intervening_replacement_distinct() {
    use residency::table::{EntityLookup, EntityTable};
    let journal = residency::Journal::default();
    let mut table = EntityTable::new(journal.clone());
    let mut slot = super::ResidentSlot::default();
    slot.bind_residency(&journal, SINGLETON_OWNER, |e: &Entity| (e.value, e.join));
    slot.replace(entity(7));
    assert!(matches!(
        slot_lookup(&mut table, &slot, 7),
        EntityLookup::Found { value: 7, .. }
    ));
    let held = slot.extract().unwrap();
    assert_eq!(slot_lookup(&mut table, &slot, 7), EntityLookup::Taken);
    slot.replace(entity(8));
    assert!(matches!(
        slot_lookup(&mut table, &slot, 8),
        EntityLookup::Found { value: 8, .. }
    ));
    slot.put_back(held);
    assert_eq!(slot_lookup(&mut table, &slot, 8), EntityLookup::Missing);
    assert!(matches!(
        slot_lookup(&mut table, &slot, 7),
        EntityLookup::Found { value: 7, .. }
    ));
    slot.discard();
    assert_eq!(slot_lookup(&mut table, &slot, 7), EntityLookup::Missing);
    table.end_tick().unwrap();
}

#[test]
fn journal_singleton_epoch_rebind_replaces_the_retired_producer() {
    use residency::table::{EntityLookup, EntityTable};
    let journal = residency::Journal::default();
    let mut table = EntityTable::new(journal.clone());
    let mut slot = super::ResidentSlot::default();
    slot.bind_residency(&journal, SINGLETON_OWNER, |e: &Entity| (e.value, e.join));
    slot.replace(entity(7));
    assert!(matches!(
        slot_lookup(&mut table, &slot, 7),
        EntityLookup::Found { .. }
    ));
    table.reset();
    slot.replace(entity(8));
    assert_eq!(slot_lookup(&mut table, &slot, 8), EntityLookup::Missing);
    let join = slot.as_ref().unwrap().join;
    slot.bind_residency(&table.producer(), SINGLETON_OWNER, |e| (e.value, e.join));
    assert_eq!(slot.as_ref().unwrap().join, join);
    assert!(matches!(
        slot_lookup(&mut table, &slot, 8),
        EntityLookup::Found { value: 8, .. }
    ));
    slot.replace(entity(9));
    assert_eq!(slot_lookup(&mut table, &slot, 8), EntityLookup::Missing);
    assert!(matches!(
        slot_lookup(&mut table, &slot, 9),
        EntityLookup::Found { value: 9, .. }
    ));
    assert!(changes(&journal).is_empty());
    table.end_tick().unwrap();
}

#[test]
fn journal_same_owner_transfer_between_games_updates_both_sinks() {
    use residency::Change::{Install, Remove};
    let (mut source, old_journal) = journal_list();
    let keys: Vec<_> = source.iter().map(key).collect();
    changes(&old_journal);
    let new_journal = residency::Journal::default();
    let mut target = JoinList::default();
    target.bind_residency(&new_journal, journal_owner(), |e: &Entity| {
        (e.value, e.join)
    });
    target.append(&mut source);
    assert!(source.is_empty());
    assert_eq!(target.iter().map(key).collect::<Vec<_>>(), keys);
    assert_eq!(
        changes(&old_journal),
        keys.iter().copied().map(Remove).collect::<Vec<_>>()
    );
    assert_eq!(
        changes(&new_journal),
        keys.into_iter().map(Install).collect::<Vec<_>>()
    );
}

#[test]
fn journal_batch_transfer_changes_dimension_without_changing_identity() {
    use residency::{
        Change::{Install, Remove},
        Event, Kind, Owner,
    };
    let (mut source, journal) = journal_list();
    let keys: Vec<_> = source.iter().map(key).collect();
    changes(&journal);
    let destination = Owner {
        dimension: mod_api::DimensionKey::NETHER,
        kind: Kind::Other,
    };
    let mut target = JoinList::default();
    target.bind_residency(&journal, destination, |e: &Entity| (e.value, e.join));
    target.append(&mut source);
    assert!(source.is_empty());
    assert_eq!(target.iter().map(key).collect::<Vec<_>>(), keys);
    let expected: Vec<_> = keys
        .iter()
        .map(|&k| Event {
            owner: journal_owner(),
            change: Remove(k),
        })
        .chain(keys.iter().map(|&k| Event {
            owner: destination,
            change: Install(k),
        }))
        .collect();
    let mut events = Vec::new();
    journal.drain_into(&mut events);
    assert_eq!(events, expected);
    // Opening/resetting a level may rebind retained storage to its dimension.
    target.bind_residency(&journal, journal_owner(), |e| (e.value, e.join));
    let expected: Vec<_> = keys
        .iter()
        .map(|&k| Event {
            owner: destination,
            change: Remove(k),
        })
        .chain(keys.iter().map(|&k| Event {
            owner: journal_owner(),
            change: Install(k),
        }))
        .collect();
    events.clear();
    journal.drain_into(&mut events);
    assert_eq!(events, expected);
    assert_eq!(target.iter().map(key).collect::<Vec<_>>(), keys);
}
