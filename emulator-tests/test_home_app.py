"""The life of a lock in a home app, in order: each test goes on from the last."""

import time

LOCKED, UNLOCKED = 1, 2


def test_starts_without_moving_and_opens_pairing(bench):
    bench.code = bench.setup_code(timeout=20)
    bench.expect("GATT: Advertising")
    assert bench.moves() == 0


def test_command_during_pairing_is_refused(bench):
    answer = bench.home.start("lockWhilePairing", code=bench.code)(40)
    assert "error" in answer, "the lock obeyed a phone that isn't part of a home"
    bench.expect("refused for MatterPairing")
    assert bench.moves() == 0


def test_pairs_with_the_printed_code(bench):
    bench.pair(bench.code)
    bench.expect("Commissioning complete")


def test_locks_and_unlocks_from_the_app(bench):
    for action, value, angle in [("lock", LOCKED, "0.0"), ("unlock", UNLOCKED, "90.0")]:
        mark = bench.home.reports.mark()
        bench.home.ask(action)
        bench.home.wait_for_report("lockState", value, mark)
        assert abs(float(bench.part("deadbolt")["angle"]) - float(angle)) < 1
        assert bench.part("deadbolt")["driven"] == "false"


def test_app_follows_the_button(bench):
    mark = bench.home.reports.mark()
    bench.press_button()
    bench.home.wait_for_report("lockState", LOCKED, mark)
    assert bench.home.ask("state") == LOCKED


def test_lock_when_already_locked_reports_the_state_again(bench):
    moves = bench.moves()
    mark = bench.home.reports.mark()
    bench.home.ask("lock")
    bench.home.wait_for_report("everyLockState", LOCKED, mark)
    assert bench.moves() == moves


def test_burst_of_the_same_command_moves_once(bench):
    moves = bench.moves()
    mark = bench.log.mark()
    answers = []
    # As Apple Home did it on the real lock. Matter allows a home app at most
    # five unanswered commands at a time, so they can't go out all at once.
    for _ in range(7):
        answers.append(bench.home.start("unlock"))
        time.sleep(0.04)
    results = [answer() for answer in answers]
    assert all("ok" in result for result in results), results
    bench.expect("Unlock done", mark)
    for _ in range(7):
        mark = bench.log.items.index(bench.expect("Unlock asked by", mark)) + 1
    assert bench.moves() == moves + 1


def test_comes_back_after_a_power_cut_without_pairing(bench):
    moves = bench.moves()
    mark = bench.cut_power()
    bench.expect("Initialization complete", mark)
    bench.expect("Wifi connected", mark, 30)
    # An app that stays open first has to notice that its connection is gone.
    bench.home.reopen()
    assert bench.moves() == moves
    bench.home.ask("lock")
    bench.expect("Lock done", mark)
    assert bench.moves() == moves + 1
    bench.assert_not_logged("PairingCode", mark)
    bench.assert_not_logged("Matter can't", mark)


def test_reset_hold_forgets_the_home_and_moves_nothing(bench):
    """Also keeps holding the button through the restart, then lets go early."""
    moves = bench.moves()
    mark = bench.log.mark()
    bench.hold_button()
    bench.expect("Button reset: forgetting all homes", mark, 15)
    restart = bench.log.mark()
    bench.expect("Initialization complete", restart, 20)
    time.sleep(1)
    bench.release_button()
    assert bench.setup_code(restart, 20) == bench.code, "the code on the label changed"
    bench.expect("GATT: Advertising", restart)
    time.sleep(1)
    bench.assert_not_logged("Servo: moving", mark)
    assert bench.moves() == moves


def test_pairs_again_after_the_reset(bench):
    bench.home.ask("forget")
    bench.pair(bench.code)
    bench.home.ask("lock")
