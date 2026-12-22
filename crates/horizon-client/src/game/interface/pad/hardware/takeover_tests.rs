use super::*;
use gilrs::Axis as A;

#[test]
fn an_idle_pads_resting_trigger_doesnt_take_over() {
    for axis in [A::LeftZ, A::RightZ, A::Unknown] {
        assert!(!axis_takes_over(axis, -0.99, false), "{axis:?}");
        assert!(axis_takes_over(axis, 0.9, false), "{axis:?}");
    }
}

#[test]
fn a_stick_takes_over_in_either_direction() {
    for axis in [A::LeftStickX, A::LeftStickY, A::RightStickX, A::RightStickY] {
        assert!(axis_takes_over(axis, -0.9, false), "{axis:?}");
        assert!(axis_takes_over(axis, 0.9, false), "{axis:?}");
        assert!(!axis_takes_over(axis, 0.2, false), "{axis:?}");
    }
}

#[test]
fn a_right_stick_on_z_takes_over_in_either_direction() {
    // An Xbox pad over Bluetooth pushed left, or up.
    assert!(axis_takes_over(A::LeftZ, -0.9, true));
    assert!(axis_takes_over(A::RightZ, -0.9, true));
    assert!(
        !axis_takes_over(A::Unknown, -0.99, true),
        "its triggers rest here"
    );
}
