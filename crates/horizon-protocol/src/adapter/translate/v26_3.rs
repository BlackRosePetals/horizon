//! 26.4 added `Zombie.DATA_FROSTBITE_CONVERSION_ID` at 19, so 26.3's ZombieVillager reads its
//! converting, villager data and finalized entries at 19/20/21 (26.4's are 20/21/22).
use super::*;
use crate::adapter::pinned_ids::entity_type as et;

/// Keeps the entity types 26.4's entity data is read by (pinned ids): the server's own numbering is
/// mapped up as the entity is added, and forgotten when it is removed.
pub fn clientbound(
    session: &Session,
    state: State,
    id: i32,
    payload: &[u8],
) -> Result<Option<Vec<u8>>> {
    use packet_ids::play::clientbound as cb;
    Ok(match (state, id) {
        (State::Play, cb::ADD_ENTITY) => {
            let mut r = Reader::new(payload);
            let entity = r.varint()?;
            r.uuid()?;
            let kind = r.varint()?;
            if let Some(ids) = session.version.ids()
                && let Some(kind) = ids.entity_type.up(kind)
            {
                session.kinds.lock().unwrap().insert(entity, kind);
            }
            None
        }
        (State::Play, cb::REMOVE_ENTITIES) => {
            let mut r = Reader::new(payload);
            let n = r.count(r.remaining())?;
            let mut kinds = session.kinds.lock().unwrap();
            for _ in 0..n {
                kinds.remove(&r.varint()?);
            }
            None
        }
        _ => None,
    })
}

/// 26.3's ZombieVillager data as 26.4 reads it: its entries move up one index.
pub fn entity_data(session: &Session, data: &mut play::SetEntityData) {
    let Some(kind) = session.kinds.lock().unwrap().get(&data.id).copied() else {
        return;
    };
    if kind != et::ZOMBIE_VILLAGER {
        return;
    }
    for (index, _, _) in &mut data.values {
        if matches!(*index, 19..=21) {
            *index += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity_data::{Value, serializer};

    fn zombie_villager_data() -> play::SetEntityData {
        play::SetEntityData {
            id: 7,
            values: vec![
                (19, serializer::BOOLEAN, Value::Bool(true)),
                (20, serializer::VILLAGER_DATA, Value::Ids(vec![0, 1, 2])),
                (21, serializer::BOOLEAN, Value::Bool(true)),
            ],
        }
    }

    // The ids are the vanilla blocks reports': 26.4 gave the jukebox `playlist_mode`, first in each state.
    #[test]
    fn a_26_3_jukebox_keeps_its_record_state() {
        let states = ServerVersion::V26_3.ids().unwrap().block_state;
        assert_eq!(states.up(8633), Some(9045)); // has_record=true
        assert_eq!(states.up(8634), Some(9047)); // has_record=false
        for (pinned, old) in [(9044, 8633), (9045, 8633), (9046, 8634), (9047, 8634)] {
            assert_eq!(states.down(pinned), Some(old));
        }
    }

    // A state without a pinned counterpart reaches the player as air.
    #[test]
    fn every_block_of_a_server_from_26_1_on_is_shown() {
        for version in [
            ServerVersion::V26_3,
            ServerVersion::V26_2,
            ServerVersion::V26_1,
        ] {
            let ids = version.ids().unwrap();
            let lost: Vec<_> = (0..ids.states.0 as i32)
                .filter(|&state| ids.block_state.up(state).is_none())
                .collect();
            assert!(lost.is_empty(), "{}: {lost:?}", version.name());
        }
    }

    #[test]
    fn zombie_villager_data_moves_up_one_index() {
        let session = Session::new(ServerVersion::V26_3);
        session.kinds.lock().unwrap().insert(7, et::ZOMBIE_VILLAGER);
        let mut data = zombie_villager_data();
        entity_data(&session, &mut data);
        assert_eq!(
            data.values
                .iter()
                .map(|(index, _, _)| *index)
                .collect::<Vec<_>>(),
            vec![20, 21, 22]
        );
    }

    #[test]
    fn a_26_3_server_s_zombie_villager_reaches_the_pinned_client_at_26_4_s_indexes() {
        let session = Session::new(ServerVersion::V26_3);
        session.kinds.lock().unwrap().insert(7, et::ZOMBIE_VILLAGER);
        let body = strip_id(play::Clientbound::SetEntityData(zombie_villager_data()).encode());
        let (id, out) = crate::adapter::translate::clientbound(
            &session,
            State::Play,
            packet_ids::play::clientbound::SET_ENTITY_DATA,
            &body,
        )
        .unwrap()
        .unwrap();
        assert_eq!(id, packet_ids::play::clientbound::SET_ENTITY_DATA);
        let out = out.expect("the data is rewritten");
        let play::Clientbound::SetEntityData(data) =
            play::Clientbound::decode(packet_ids::play::clientbound::SET_ENTITY_DATA, &out)
                .unwrap()
        else {
            panic!("not entity data")
        };
        assert_eq!(
            data.values
                .iter()
                .map(|(index, _, _)| *index)
                .collect::<Vec<_>>(),
            vec![20, 21, 22]
        );
    }

    #[test]
    fn a_26_3_add_entity_keeps_the_pinned_kind() {
        let session = Session::new(ServerVersion::V26_3);
        let kind = session
            .version
            .ids()
            .unwrap()
            .entity_type
            .down(et::ZOMBIE_VILLAGER)
            .unwrap();
        let add = play::AddEntity {
            id: 7,
            uuid: 9,
            kind,
            position: [1.5, 64.0, -3.25],
            velocity: [0.0; 3],
            pitch: 0,
            yaw: 64,
            head_yaw: 64,
            data: 0,
        };
        let body = strip_id(play::Clientbound::AddEntity(add).encode());
        crate::adapter::translate::clientbound(
            &session,
            State::Play,
            packet_ids::play::clientbound::ADD_ENTITY,
            &body,
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            session.kinds.lock().unwrap().get(&7),
            Some(&et::ZOMBIE_VILLAGER)
        );
    }

    #[test]
    fn other_kinds_are_left_alone() {
        let session = Session::new(ServerVersion::V26_3);
        session.kinds.lock().unwrap().insert(7, et::ZOMBIE);
        let mut data = zombie_villager_data();
        entity_data(&session, &mut data);
        assert_eq!(
            data.values
                .iter()
                .map(|(index, _, _)| *index)
                .collect::<Vec<_>>(),
            vec![19, 20, 21]
        );
    }
}
