#!/usr/bin/env python3
"""Read the firmware's log (RTT) out of the emulator, through its GDB port.

Writes the raw log to standard output, for defmt-print:

    log.py 3333 <address of _SEGGER_RTT> | defmt-print -e <firmware ELF>
"""

import socket
import struct
import sys
import time


class Gdb:
    def __init__(self, port):
        self.socket = socket.create_connection(("127.0.0.1", port))
        self.socket.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.data = b""

    def byte(self):
        while not self.data:
            self.data = self.socket.recv(65536)
            if not self.data:
                sys.exit(0)
        byte, self.data = self.data[:1], self.data[1:]
        return byte

    def answer(self):
        while self.byte() != b"$":
            pass
        text = b""
        while (byte := self.byte()) != b"#":
            text += byte
        self.byte(), self.byte()
        self.socket.sendall(b"+")
        return text

    def send(self, text):
        checksum = sum(text) & 0xFF
        self.socket.sendall(b"$" + text + b"#%02x" % checksum)

    def ask(self, text):
        self.send(text)
        # Skip a late report that the chip has stopped.
        while (answer := self.answer())[:1] in (b"S", b"T"):
            pass
        return answer

    def read(self, address, length):
        data = b""
        while len(data) < length:
            part = min(length - len(data), 1024)
            answer = self.ask(b"m%x,%x" % (address + len(data), part))
            if answer.startswith(b"E"):
                return None
            data += bytes.fromhex(answer.decode())
        return data

    def write(self, address, data):
        self.ask(b"M%x,%x:%s" % (address, len(data), data.hex().encode()))

    def pause(self):
        self.socket.sendall(b"\x03")
        self.answer()

    def go_on(self):
        self.send(b"c")


def main():
    gdb = Gdb(int(sys.argv[1]))
    control = int(sys.argv[2], 16)
    gdb.pause()
    while True:
        block = gdb.read(control, 48)
        if block and block[:10] == b"SEGGER RTT":
            _, buffer, size, write, read = struct.unpack("<5I", block[24:44])
            if buffer and write != read and write < size:
                if write > read:
                    log = gdb.read(buffer + read, write - read)
                else:
                    log = gdb.read(buffer + read, size - read) + gdb.read(buffer, write)
                gdb.write(control + 40, struct.pack("<I", write))
                sys.stdout.buffer.write(log)
                sys.stdout.buffer.flush()
        gdb.go_on()
        time.sleep(0.1)
        gdb.pause()


if __name__ == "__main__":
    main()
