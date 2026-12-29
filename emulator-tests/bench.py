"""An emulated lock on an emulated bench, with a home app next to it.

Starts the emulator with the real firmware image, the virtual parts in
`board.json`, a Bluetooth link and the Matter controller in `home/`.
"""

import contextlib
import itertools
import json
import os
import queue
import re
import signal
import socket
import subprocess
import sys
import threading
import time
from pathlib import Path

from rtt import RttReader

HERE = Path(__file__).resolve().parent
WIFI_NAME = "myssid"
WIFI_PASSWORD = "mypassword"
# The emulator's own network, away from the addresses it is about to retire.
NETWORK = "user,mdns-nat=yes,net=10.0.2.0/24"


def free_port():
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        return listener.getsockname()[1]


class Timeline:
    """Things that happened, in order, with a way to wait for the next one."""

    def __init__(self, path):
        self.items = []
        self.changed = threading.Condition()
        self.file = open(path, "w", buffering=1)
        self.start = time.monotonic()

    def add(self, item):
        with self.changed:
            now = time.monotonic()
            self.items.append((now, item))
            self.file.write(f"{now - self.start:8.2f} {item}\n")
            self.changed.notify_all()

    def mark(self):
        """A position to look from later."""
        return len(self.items)

    def since(self, mark):
        return [item for _, item in self.items[mark:]]

    def wait(self, matches, since=0, timeout=10, what="the expected line"):
        """Wait for an item that `matches`, and return (time, item)."""
        deadline = time.monotonic() + timeout
        position = since
        with self.changed:
            while True:
                while position < len(self.items):
                    if matches(self.items[position][1]):
                        return self.items[position]
                    position += 1
                left = deadline - time.monotonic()
                if left <= 0:
                    raise AssertionError(f"waited {timeout} s for {what}")
                self.changed.wait(left)


class Home:
    """The Matter controller that stands in for the home app."""

    def __init__(self, bluetooth_port, directory):
        self.reports = Timeline(directory / "home-reports.log")
        self.answers = {}
        self.ids = itertools.count(1)
        self.command = ["node", str(HERE / "home" / "home.mjs"), str(bluetooth_port), str(directory / "home")]
        self.log = open(directory / "home.log", "w")
        self.open()

    def open(self):
        self.process = subprocess.Popen(
            self.command,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=self.log,
            text=True,
        )
        threading.Thread(target=self.read, daemon=True).start()

    def close(self):
        # The app may have stopped by itself, with a command still on its way.
        with contextlib.suppress(BrokenPipeError):
            self.process.stdin.close()
        try:
            # It says goodbye to the lock, which can't answer after a power cut.
            self.process.wait(10)
        except subprocess.TimeoutExpired:
            self.process.kill()
            # Until it is gone, its storage stays locked for the next one.
            self.process.wait()

    def reopen(self):
        """Close the app and open it again. It finds its paired lock by itself."""
        self.close()
        self.open()
        self.ask("connect", 60)

    def read(self):
        for line in self.process.stdout:
            if not line.startswith("{"):
                continue
            message = json.loads(line)
            if "id" in message:
                self.answers.pop(message["id"]).put(message)
            else:
                self.reports.add(message)

    def start(self, action, **options):
        """Send a command without waiting. Call the result to get its answer."""
        number = next(self.ids)
        answer = self.answers[number] = queue.Queue()
        self.process.stdin.write(json.dumps({"id": number, "do": action, **options}) + "\n")
        self.process.stdin.flush()

        def finish(timeout=30):
            try:
                return answer.get(timeout=timeout)
            except queue.Empty:
                raise AssertionError(f"home app: no answer to {action} in {timeout} s") from None

        return finish

    def ask(self, action, timeout=30, **options):
        """Send a command and return what the lock answered."""
        answer = self.start(action, **options)(timeout)
        if "error" in answer:
            raise AssertionError(f"home app: {action} failed: {answer['error']}")
        return answer["ok"]

    def wait_for_report(self, name, value, since=0, timeout=10):
        report = {"report": name, "value": value}
        return self.reports.wait(
            lambda item: item == report, since, timeout, f"the report {name}={value}"
        )


class Bench:
    """The emulated board with everything that is connected to it."""

    def __init__(self, elf, directory):
        directory.mkdir(parents=True, exist_ok=True)
        self.processes = []
        self.log = Timeline(directory / "lock.log")
        image = directory / "flash.bin"
        subprocess.run(
            ["espflash", "save-image", "--chip", "esp32c6", "--merge", "--flash-size", "8mb"]
            + [str(elf), str(image)],
            check=True,
            capture_output=True,
        )

        lock_bluetooth, home_bluetooth, gdb, self.control_port = (free_port() for _ in range(4))
        bluetooth = self.run(
            [sys.executable, str(HERE / "bluetooth.py")]
            + ["--lock-port", str(lock_bluetooth), "--home-port", str(home_bluetooth)],
            stdout=subprocess.PIPE,
            stderr=open(directory / "bluetooth.log", "w"),
        )
        assert bluetooth.stdout.readline() == b"ready\n", "the Bluetooth link didn't start"
        self.run(
            ["esp-emu", "--chip", "esp32c6", "--firmware", str(image), "--elf", str(elf)]
            + ["--net", NETWORK, "--wifi-ssid", WIFI_NAME, "--wifi-password", WIFI_PASSWORD]
            + ["--ble-hci", f"tcp:127.0.0.1:{lock_bluetooth}"]
            + ["--cosim-board", str(HERE / "board.json")]
            + ["--cosim-log", str(directory / "parts.jsonl")]
            + ["--control-tcp", f"127.0.0.1:{self.control_port}"]
            + ["--gdb", str(gdb), "--gdb-halt", "--no-panic-intercept"]
            + ["--log-file", str(directory / "emulator.log")],
            stdout=open(directory / "console.log", "w"),
            stderr=subprocess.STDOUT,
            stdin=subprocess.DEVNULL,
        )
        RttReader(gdb, elf, self.log.add).start()
        self.home = Home(home_bluetooth, directory)

    def run(self, command, **options):
        process = subprocess.Popen(command, **options)
        self.processes.append(process)
        return process

    def close(self):
        self.home.close()
        for process in reversed(self.processes):
            process.send_signal(signal.SIGINT)
        for process in self.processes:
            try:
                process.wait(5)
            except subprocess.TimeoutExpired:
                process.kill()

    def control(self, command):
        """Send a command to the emulator and return its answer."""
        deadline = time.monotonic() + 10
        while True:
            try:
                connection = socket.create_connection(("127.0.0.1", self.control_port), 10)
                break
            except OSError:
                if time.monotonic() > deadline:
                    raise
                time.sleep(0.1)
        with connection:
            connection.sendall(command.encode() + b"\n")
            answer = connection.makefile().readline().strip()
        if answer.split(" ")[0] != "ok":
            raise AssertionError(f"{command}: {answer}")
        return answer[3:]

    def part(self, name):
        """What a part shows, such as {"angle": "90.0"}."""
        pairs = re.findall(r"(\S+)=(\S+)", self.control(f"part {name} state"))
        return dict(pairs)

    def deadbolt(self, action):
        """Do something to the thumb turn: lock, unlock, jam, free."""
        self.control(f"part deadbolt input {action}")

    def moves(self):
        """How often the servo has been told to move."""
        return int(self.part("deadbolt")["moves"])

    def press_button(self, seconds=0.2):
        """Press the button for a time measured on the lock's own clock."""
        self.hold_button()
        self.control(f"part button input release after {int(seconds * 1000)}")

    def hold_button(self):
        self.control("part button input press")

    def release_button(self):
        self.control("part button input release")

    def cut_power(self, seconds=1):
        """Take the power away and give it back. Flash keeps its contents."""
        mark = self.log.mark()
        self.control("en low")
        time.sleep(seconds)
        self.control("en high")
        return mark

    def expect(self, text, since=0, timeout=10):
        """Wait for a log line that contains `text`, and return (time, line)."""
        return self.log.wait(lambda line: text in line, since, timeout, f"the log line {text!r}")

    def assert_not_logged(self, text, since):
        lines = [line for line in self.log.since(since) if text in line]
        assert not lines, f"the lock logged {lines[0]!r}"

    def setup_code(self, since=0, timeout=10):
        """The setup code the lock printed, without its dashes."""
        _, line = self.expect("PairingCode: [", since, timeout)
        return re.search(r"\[([\d-]+)\]", line).group(1).replace("-", "")

    def pair(self, code, timeout=60):
        self.home.ask("pair", timeout, code=code, ssid=WIFI_NAME, password=WIFI_PASSWORD)
