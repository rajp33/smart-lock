"""The NFC reader and the UWB radio. The firmware detects both, and reads cards."""

import time


def test_both_boards_are_found(switches):
    switches.expect("PN532 detected: IC=32 Ver=1.6", timeout=20)
    switches.expect("DW3000 detected: Device ID = DECA0302")
    switches.expect("NFC=true, UWB=true")
    switches.expect("NFC task started")
    switches.expect("UWB task started")
    assert int(switches.part("uwb")["resets"]) >= 1


def test_empty_reader_is_not_an_error(switches):
    mark = switches.log.mark()
    time.sleep(3)
    switches.assert_not_logged("NFC ready timeout", mark)
    switches.assert_not_logged("NFC polling error", 0)


def test_card_is_seen_once_until_it_leaves(switches):
    for uid, length in [("04a1b2c3", 4), ("04a1b2c3d4e5f6", 7)]:
        mark = switches.log.mark()
        switches.control(f"part nfc input card:{uid}")
        switches.expect(f"NFC card detected: UID len={length}", mark)
        time.sleep(1)
        seen = [line for line in switches.log.since(mark) if "NFC card" in line]
        assert len(seen) == 1, seen
        switches.control("part nfc input remove")
        switches.expect("NFC card removed", mark)


def test_card_does_not_move_the_lock(switches):
    """No card has been given access."""
    moves = switches.moves()
    mark = switches.log.mark()
    switches.control("part nfc input card")
    switches.expect("NFC card detected", mark)
    time.sleep(1)
    assert switches.moves() == moves
    switches.control("part nfc input remove")


def test_lock_works_without_the_boards(switches):
    switches.control("part nfc remove")
    switches.control("part uwb remove")
    mark = switches.cut_power()
    switches.expect("PN532 NFC not detected", mark, 30)
    switches.expect("DW3000 UWB not detected", mark)
    switches.expect("Initialization complete", mark)
    time.sleep(0.5)
    switches.press_button()
    switches.expect(" done, cause", mark)
