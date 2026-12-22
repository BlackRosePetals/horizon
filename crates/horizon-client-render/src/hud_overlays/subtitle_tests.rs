use super::*;

#[test]
fn candidates_and_brightness() {
    let mut s = Subtitle {
        key: "a".into(),
        range: 16.0,
        played: vec![PlayedAt {
            location: [0.0, 0.0, 3.0],
            time: 1000,
        }],
        looping: false,
    };
    assert_eq!(s.brightness(s.played[0], 1.0, 1000), 255);
    assert_eq!(s.brightness(s.played[0], 1.0, 2500), 165);
    assert_eq!(s.brightness(s.played[0], 2.0, 2500), 210);
    assert_eq!(s.brightness(s.played[0], 1.0, 9000), 75);
    // Equally recent plays: the farthest in range wins.
    s.refresh([0.0, 0.0, 5.0], 1000);
    s.refresh([0.0, 0.0, 40.0], 1000);
    let best = s.best_candidate([0.0; 3]).unwrap();
    assert_eq!(best.location, [0.0, 0.0, 5.0]);
    s.purge_old_instances(3000.0, 4001);
    assert!(s.played.is_empty());
    assert!(!s.audible_from([0.0; 3]));
}

#[test]
fn listening_follows_the_option() {
    let mut o = SubtitleOverlay::default();
    o.on_play(Some("a"), [0.0; 3], 16.0, false, 0);
    assert_eq!(o.subtitles.len(), 1);
    o.on_play(None, [0.0; 3], 16.0, false, 0);
    o.on_play(Some("a"), [1.0; 3], 16.0, false, 5);
    assert_eq!(o.subtitles.len(), 1);
    assert_eq!(o.subtitles[0].played.len(), 2);
    assert!(!o.listening());
}
