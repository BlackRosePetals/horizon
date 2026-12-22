use super::*;

#[test]
fn a_handles_only_pulse_rides_the_pads_own_output_too() {
    // A radial tick moves no trigger. If it stayed on gilrs, its force feedback (triggers
    // always zero) could stop a trigger motor mid-vibration.
    let steps = xbox_steps(Rumble::RadialSlot, true, 1.0, 1.0);
    assert!(!steps.is_empty());
    let motors = steps[0].0;
    assert!(motors.strong > 0 || motors.weak > 0);
    assert_eq!([motors.left_trigger, motors.right_trigger], [0, 0]);
}

#[test]
fn the_trigger_motors_follow_the_pulse_unless_turned_off() {
    let on = xbox_steps(Rumble::BlockBroken, true, 1.0, 1.0);
    assert_eq!([on[0].0.left_trigger, on[0].0.right_trigger], [0, 0]);
    assert_eq!([on[0].0.strong, on[0].0.weak], [179, 166]);
    assert_eq!([on[1].0.left_trigger, on[1].0.right_trigger], [115, 115]);
    assert_eq!([on[1].0.strong, on[1].0.weak], [179, 166]);
    let off = xbox_steps(Rumble::BlockBroken, false, 1.0, 1.0);
    assert!(
        off.iter()
            .all(|(motors, _)| { [motors.left_trigger, motors.right_trigger] == [0, 0] })
    );
    assert_eq!([off[0].0.strong, off[0].0.weak], [255, 255]);
}

#[test]
fn the_strengths_scale_the_grips_and_the_triggers_apart() {
    let full = xbox_steps(Rumble::BlockBroken, true, 1.0, 1.0);
    // Half the handles, a quarter of the triggers, each squared (Pulse::scaled).
    let half = xbox_steps(Rumble::BlockBroken, true, 0.5, 0.25);
    assert_eq!([half[0].0.strong, half[0].0.weak], [45, 41]);
    assert_eq!([half[1].0.left_trigger, half[1].0.right_trigger], [7, 7]);
    // The pulse's length is its own, whatever the strengths.
    assert_eq!(
        half.iter().map(|step| step.1).sum::<Duration>(),
        full.iter().map(|step| step.1).sum::<Duration>()
    );
    // Zero on a strength stops that pair of motors.
    let quiet = xbox_steps(Rumble::BlockBroken, true, 0.0, 0.0);
    assert!(
        quiet
            .iter()
            .all(|(motors, _)| *motors == xbox::Motors::STOP)
    );
}

#[test]
fn a_hit_drives_all_four_motors_hard() {
    let steps = xbox_steps(Rumble::Hurt(4.0), true, 1.0, 1.0);
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].1, Duration::from_millis(220));
    assert_eq!(steps[1].1, Duration::from_millis(210));
    assert_eq!([steps[0].0.left_trigger, steps[0].0.right_trigger], [0, 0]);
    assert_eq!([steps[1].0.strong, steps[1].0.weak], [255, 255]);
    assert_eq!(
        [steps[1].0.left_trigger, steps[1].0.right_trigger],
        [166, 166]
    );
}

/// The log's line for a pad carries what `pad status` lists (the ids, where the layout came
/// from, the id a mapping row starts with), and the system's own name when a row renamed it.
#[test]
fn the_log_names_a_pad_as_pad_status_does() {
    let uuid = [
        0x03, 0, 0, 0, 0x4c, 0x05, 0, 0, 0xe6, 0x0c, 0, 0, 0x11, 0x81, 0, 0,
    ];
    assert_eq!(
        pad_line(
            "PS5 Controller",
            "DualSense Wireless Controller",
            Some((0x054c, 0x0ce6)),
            "sdl",
            uuid
        ),
        "PS5 Controller (054c:0ce6, mapping sdl, uuid 030000004c050000e60c000011810000, \
             listed as DualSense Wireless Controller)"
    );
    assert_eq!(
        pad_line("Some Pad", "Some Pad", None, "none", [0; 16]),
        "Some Pad (no ids, mapping none, uuid 00000000000000000000000000000000)"
    );
}
