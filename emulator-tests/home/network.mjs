// The network for the home app, on computers without IPv6 as well.
//
// Matter needs IPv6 and its library won't start without it, but some cloud
// computers have it switched off. The emulator offers the lock on both loopback
// addresses, so there the IPv4 one stands in for the other.

import { isIPv6 } from "node:net";
import { networkInterfaces } from "node:os";
import { ChannelType } from "@matter/main";
import { NodeJsNetwork } from "@matter/nodejs";

const hasIpv6 = Object.values(networkInterfaces())
    .flat()
    .some(({ family }) => family === "IPv6");

// Stands in for the sockets that announce and discover devices over IPv6.
const silentSocket = {
    maxPayloadSize: 1280,
    port: 0,
    addMembership() {},
    dropMembership() {},
    onData: () => ({ close: async () => {} }),
    send: async () => {},
    close: async () => {},
    supports: type => type === ChannelType.UDP,
};

// Carries traffic for the IPv6 loopback address over the IPv4 one.
class LoopbackSocket {
    #socket;
    maxPayloadSize = silentSocket.maxPayloadSize;
    // The library opens its IPv4 socket on this port, so let it pick another.
    port = 0;

    constructor(socket) {
        this.#socket = socket;
    }

    addMembership() {}
    dropMembership() {}
    supports(type, address) {
        return type === ChannelType.UDP && (address === undefined || isIPv6(address));
    }
    onData(listener) {
        return this.#socket.onData((_interface, _address, port, data) => listener("lo", "::1", port, data));
    }
    send(_host, port, data) {
        return this.#socket.send("127.0.0.1", port, data);
    }
    close() {
        return this.#socket.close();
    }
}

export class TestNetwork extends NodeJsNetwork {
    async createUdpSocket(options) {
        if (hasIpv6 || options.type === "udp4") return super.createUdpSocket(options);
        if (options.netInterface !== undefined) return silentSocket;
        return new LoopbackSocket(await super.createUdpSocket({ type: "udp4", listeningAddress: "127.0.0.1" }));
    }
}
