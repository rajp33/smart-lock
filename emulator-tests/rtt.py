"""Reads the lock's log out of the emulated chip.

The firmware logs through RTT: it writes to a ring buffer in RAM, which a debug
probe reads on a real board. The emulator has no RTT support, so this reads the
buffer through the emulator's GDB server and hands it to `defmt-print`.
"""

import socket
import struct
import subprocess
import threading
import time

RTT_ID = b"SEGGER RTT\0"
POLL_SECONDS = 0.05


def symbol_address(elf, name):
    """Address of `name` in a 32-bit little-endian ELF file."""
    with open(elf, "rb") as file:
        data = file.read()
    section_offset = struct.unpack_from("<I", data, 0x20)[0]
    entry_size, count = struct.unpack_from("<HH", data, 0x2E)
    sections = [
        struct.unpack_from("<10I", data, section_offset + i * entry_size)
        for i in range(count)
    ]
    for section in sections:
        if section[1] != 2:  # SHT_SYMTAB
            continue
        strings = sections[section[6]][4]
        for offset in range(section[4], section[4] + section[5], 16):
            name_offset, value = struct.unpack_from("<II", data, offset)
            start = strings + name_offset
            if data[start : start + len(name) + 1] == name.encode() + b"\0":
                return value
    raise RuntimeError(f"{elf} has no symbol {name}")


class GdbClient:
    """The few GDB remote commands needed to read and write memory."""

    def __init__(self, port):
        deadline = time.monotonic() + 20
        while True:
            try:
                self.socket = socket.create_connection(("127.0.0.1", port), timeout=30)
                break
            except OSError:
                if time.monotonic() > deadline:
                    raise
                time.sleep(0.1)
        self.socket.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.buffer = b""

    def send(self, payload):
        checksum = sum(payload) & 0xFF
        self.socket.sendall(b"$" + payload + b"#%02x" % checksum)

    def receive(self):
        while True:
            start = self.buffer.find(b"$")
            end = self.buffer.find(b"#", start)
            if start >= 0 and end >= 0 and len(self.buffer) >= end + 3:
                payload = self.buffer[start + 1 : end]
                self.buffer = self.buffer[end + 3 :]
                self.socket.sendall(b"+")
                return payload
            chunk = self.socket.recv(65536)
            if not chunk:
                raise ConnectionError("the emulator closed the GDB connection")
            self.buffer += chunk

    def ask(self, payload):
        """Send a memory command and return its answer."""
        self.send(payload)
        while True:
            reply = self.receive()
            # A report that the chip stopped can still arrive after the command.
            if not reply.startswith((b"S", b"T")):
                return reply

    def stop(self):
        self.socket.sendall(b"\x03")
        return self.receive()

    def resume(self):
        self.send(b"c")

    def read(self, address, length):
        reply = self.ask(b"m%x,%x" % (address, length))
        if reply.startswith(b"E"):
            raise RuntimeError(f"can't read {length} bytes at {address:#x}: {reply!r}")
        return bytes.fromhex(reply.decode())

    def write(self, address, data):
        reply = self.ask(b"M%x,%x:%s" % (address, len(data), data.hex().encode()))
        if reply != b"OK":
            raise RuntimeError(f"can't write at {address:#x}: {reply!r}")


class RttReader(threading.Thread):
    """Copies the log to `defmt-print` until the emulator ends.

    Emulated time stands still while the chip is stopped for a look, so reading
    doesn't change the firmware's timing.
    """

    def __init__(self, port, elf, on_line):
        super().__init__(daemon=True)
        self.address = symbol_address(elf, "_SEGGER_RTT")
        self.port = port
        self.on_line = on_line
        self.decoder = subprocess.Popen(
            ["defmt-print", "-e", str(elf), "stdin"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        self.failure = None

    def run(self):
        threading.Thread(target=self.copy_lines, daemon=True).start()
        try:
            gdb = GdbClient(self.port)
            gdb.send(b"?")
            gdb.receive()
            while True:
                self.poll(gdb)
                gdb.resume()
                time.sleep(POLL_SECONDS)
                gdb.stop()
        except (OSError, ConnectionError) as error:
            self.failure = error
        finally:
            self.decoder.stdin.close()

    def poll(self, gdb):
        block = gdb.read(self.address, 48)
        if not block.startswith(RTT_ID):
            return
        buffer, size, written, read = struct.unpack_from("<4I", block, 28)
        # Until the firmware has set it up, this can be left over from before a reset.
        if not 0 < size <= 0x10000 or written >= size or read >= size or written == read:
            return
        if written > read:
            data = gdb.read(buffer + read, written - read)
        else:
            data = gdb.read(buffer + read, size - read)
            if written:
                data += gdb.read(buffer, written)
        gdb.write(self.address + 40, struct.pack("<I", written))
        self.decoder.stdin.write(data)
        self.decoder.stdin.flush()

    def copy_lines(self):
        for line in self.decoder.stdout:
            self.on_line(line.decode(errors="replace").rstrip("\n"))
