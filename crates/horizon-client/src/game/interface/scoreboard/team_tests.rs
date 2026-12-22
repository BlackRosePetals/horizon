use super::*;
/// #14279: `ScoreHolder.getFeedbackDisplayName` keeps the display name and
/// its insertion, and shows the scoreboard name (an entity's UUID) on hover.
#[test]
fn a_feedback_name_shows_the_scoreboard_name_on_hover() {
    let uuid = "00000001-0000-0002-0000-000300000004";
    let display = Text::translate("entity.minecraft.pig", &[]).with_component_fields(vec![
        (
            "hover_event".into(),
            serde_json::json!({"action": "show_entity", "id": "minecraft:pig", "uuid": uuid}),
        ),
        ("insertion".into(), uuid.into()),
    ]);
    let c = feedback_name(display, uuid).component();
    assert_eq!(c["translate"], "entity.minecraft.pig");
    assert_eq!(c["insertion"], uuid);
    assert_eq!(
        c["hover_event"],
        serde_json::json!({"action": "show_text", "value": uuid})
    );
}

const WOLF: [i32; 4] = [1, 2, 3, 4];
const CAT: [i32; 4] = [5, 6, 7, 8];
const STEVE: [i32; 4] = [9, 10, 11, 12];

/// The player in place is on `red`, the cat on `blue`; nobody else is on a
/// team (`Game::mob_team` names the player by profile, a mob by UUID).
fn board() -> Scoreboard {
    let mut board = Scoreboard::default();
    board.add_team("red");
    board.add_to_team("Steve", "red");
    board.add_team("blue");
    board.add_to_team(&uuid_text(CAT), "blue");
    board
}

fn team_name(team: Option<&sb::Team>) -> Option<&str> {
    team.map(|t| t.name.as_str())
}

#[test]
fn a_tamed_pet_with_no_team_answers_its_owners() {
    let board = board();
    let wolf = uuid_text(WOLF);
    assert_eq!(
        team_name(pet_team(&board, &wolf, Some("Steve"))),
        Some("red")
    );
}

#[test]
fn a_pet_with_its_own_team_answers_that_one() {
    let board = board();
    let cat = uuid_text(CAT);
    assert_eq!(
        team_name(pet_team(&board, &cat, Some("Steve"))),
        Some("blue")
    );
}

#[test]
fn an_untamed_pet_answers_no_team() {
    let board = board();
    let wolf = uuid_text(WOLF);
    // `mob_team` names no owner for a pet that is not tamed.
    assert_eq!(pet_team(&board, &wolf, None), None);
}

#[test]
fn a_pet_owned_by_a_pet_reaches_the_root_owner() {
    let board = board();
    // The wolf's owner is the cat, whose own owner is the player: the
    // wolf answers the player's team, not the cat's.
    let pet_owner = |pet: [i32; 4]| (pet == CAT).then_some(STEVE);
    let root = root_owner(CAT, pet_owner);
    assert_eq!(root, Some(STEVE));
    let root_name = if root == Some(STEVE) {
        "Steve"
    } else {
        "nobody"
    };
    assert_eq!(
        team_name(pet_team(&board, &uuid_text(WOLF), Some(root_name))),
        Some("red")
    );
    // An owner loop (only `/data` can make one) revisits a UUID in the
    // seen-set: no root owner, as vanilla answers.
    let looped = |uuid: [i32; 4]| Some(if uuid == WOLF { CAT } else { WOLF });
    assert_eq!(root_owner(WOLF, looped), None);
    // So does a pet that owns itself.
    assert_eq!(root_owner(WOLF, Some), None);
}

#[test]
fn air_score_follows_the_air_supply_and_updates_only_on_change() {
    let mut rec = Recorded::default();
    let first = rec.changed_scores(20, 120, 0, 0, 0);
    assert!(first.contains(&(sb::CRITERIA_AIR, 120)));
    assert!(rec.changed_scores(20, 120, 0, 0, 0).is_empty());
    assert_eq!(
        rec.changed_scores(20, 119, 0, 0, 0),
        vec![(sb::CRITERIA_AIR, 119)]
    );
    assert_eq!(
        rec.changed_scores(20, -5, 0, 0, 0),
        vec![(sb::CRITERIA_AIR, -5)]
    );
}
