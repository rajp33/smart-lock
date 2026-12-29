// Lets the Bluetooth library talk to the virtual controller in ../bluetooth.py.
//
// The library can use a controller on a serial port. This gives it a TCP
// connection that looks like one. Import it before anything loads Bluetooth.

import { createRequire } from "node:module";
import { connect } from "node:net";
import { Duplex } from "node:stream";

class TcpSerialPort extends Duplex {
    #socket;
    isOpen = false;

    constructor({ path }) {
        super();
        // The library writes before it opens the port, so connect right away.
        this.#socket = connect(Number(path), "127.0.0.1");
        this.#socket.setNoDelay(true);
        this.#socket.on("data", data => this.push(data));
        this.#socket.on("error", error => this.emit("error", error));
        this.#socket.on("close", () => (this.isOpen = false));
    }

    open() {
        this.isOpen = true;
    }

    close() {
        this.#socket.end();
    }

    _read() {}

    _write(data, _encoding, done) {
        this.#socket.write(data, done);
    }
}

const requireHere = createRequire(import.meta.url);
const requireFromSocket = createRequire(
    createRequire(requireHere.resolve("@matter/nodejs-ble")).resolve("@stoprocent/bluetooth-hci-socket"),
);
const serialport = requireFromSocket.resolve("serialport");
requireFromSocket(serialport);
requireFromSocket.cache[serialport].exports = { SerialPort: TcpSerialPort };
