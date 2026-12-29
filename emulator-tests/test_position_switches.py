"""The position switches and the servo, moved with the button. No home app."""

import time

import pytest


def rewire(switches, wires):
    """Fit the thumb turn again with only these switches connected."""
    switches.control("part deadbolt remove")
    switches.control(f"part deadbolt add build/deadbolt.wasm SERVO=22 {wires}".strip())


def assert_named_once(switches, fault, mark):
    """Swapping a part can pass through another fault, so count only this one."""
    switches.expect(f"Position switches: {fault}", mark)
    time.sleep(1)
    lines = [line for line in switches.log.since(mark) if fault in line]
    assert len(lines) == 1, lines


def test_unknown_position_locks_first(switches):
    switches.expect("Initialization complete", timeout=20)
    time.sleep(0.5)
    assert switches.moves() == 0
    switches.press_button()
    switches.expect("Lock done")
    assert switches.part("deadbolt")["locked"] == "true"


def test_servo_rests_once_the_switch_confirms(switches):
    mark = switches.log.mark()
    switches.press_button()
    switches.expect("Unlock done", mark)
    time.sleep(0.2)
    state = switches.part("deadbolt")
    assert state["unlocked"] == "true"
    assert state["driven"] == "false"


def test_turning_by_hand_is_noticed(switches):
    mark = switches.log.mark()
    moves = switches.moves()
    switches.deadbolt("lock")
    switches.expect("Lock done, cause Manual", mark)
    assert switches.moves() == moves


def test_jam_is_reported_and_stops_the_servo(switches):
    mark = switches.log.mark()
    switches.deadbolt("jam")
    switches.press_button()
    switches.expect("JAMMED on Unlock", mark)
    time.sleep(0.2)
    assert switches.part("deadbolt")["driven"] == "false"
    switches.deadbolt("free")


def test_presses_around_the_end_of_a_movement_leave_the_servo_at_rest(switches):
    """The second press lands from well before to well after the confirmation."""
    for gap_ms in range(120, 420, 25):
        mark = switches.log.mark()
        switches.control("part button input press")
        for at, action in [(40, "release"), (40 + gap_ms, "press"), (80 + gap_ms, "release")]:
            switches.control(f"part button input {action} after {at}")
        time.sleep(1.2)
        state = switches.part("deadbolt")
        assert state["driven"] == "false", f"the servo still pushes, second press after {gap_ms} ms"
        done = [line for line in switches.log.since(mark) if " done, cause" in line]
        started = [line for line in switches.log.since(mark) if "Servo: moving" in line]
        assert len(done) == len(started), f"{gap_ms} ms: {started} {done}"


@pytest.mark.parametrize(
    "still_wired, fault",
    [
        ("UNLOCKED=21", "LockedEndDisconnected"),
        ("LOCKED=20", "UnlockedEndDisconnected"),
        ("", "BothDisconnected"),
    ],
)
def test_missing_switch_is_named_once(switches, still_wired, fault):
    mark = switches.log.mark()
    rewire(switches, still_wired)
    assert_named_once(switches, fault, mark)
    mark = switches.log.mark()
    rewire(switches, "LOCKED=20 UNLOCKED=21")
    switches.expect("Position switches: working again", mark)


def test_contradicting_switches_are_named_once(switches):
    """A second magnet, or a short, turns on the switch at the other end too."""
    switches.deadbolt("lock")
    time.sleep(0.3)
    mark = switches.log.mark()
    switches.control("part short add build/pushbutton.wasm A=21")
    switches.control("part short input press")
    assert_named_once(switches, "Contradiction", mark)
    mark = switches.log.mark()
    switches.control("part short remove")
    switches.expect("Position switches: working again", mark)
