// Stands in for the home app: a Matter controller, driven over stdin and stdout.
//
// Reads one JSON command per line, such as {"id": 1, "do": "lock"}, and answers
// with {"id": 1, "ok": ...} or {"id": 1, "error": "..."}. It also writes a line
// for each thing the lock reports, such as {"report": "lockState", "value": 1}.
// Usage: node home.mjs BLUETOOTH_PORT STORAGE_DIRECTORY

import { createInterface } from "node:readline";

const [bluetoothPort, storage] = process.argv.slice(2);
process.env.NOBLE_BINDINGS = "hci";
process.env.NOBLE_REPORT_ALL_HCI_EVENTS = "1";
process.env.BLUETOOTH_HCI_SOCKET_UART_PORT = bluetoothPort;
await import("./bluetooth-over-tcp.mjs");

const { Environment, Logger, LogLevel, Network, Seconds } = await import("@matter/main");
const { DoorLock, GeneralCommissioning } = await import("@matter/main/clusters");
const { ManualPairingCodeCodec, NodeId } = await import("@matter/main/types");
const { Ble } = await import("@matter/main/protocol");
const { NodeJsBle } = await import("@matter/nodejs-ble");
const { CommissioningController } = await import("@project-chip/matter.js");
const { NodeStates } = await import("@project-chip/matter.js/device");
const { TestNetwork } = await import("./network.mjs");

const send = message =>
    process.stdout.write(`${JSON.stringify(message, (_, value) => (typeof value === "bigint" ? Number(value) : value))}\n`);

Logger.destinations.default.write = text => process.stderr.write(`${text}\n`);
Logger.level = process.env.HOME_LOG === "debug" ? LogLevel.DEBUG : LogLevel.INFO;

const environment = Environment.default;
environment.vars.set("storage.path", storage);
environment.vars.set("runtime.signals", false);
environment.set(Network, new TestNetwork());
environment.set(Ble, new NodeJsBle({ environment }));

const controller = new CommissioningController({
    environment: { environment, id: "home" },
    autoConnect: false,
    adminFabricLabel: "Emulator home",
});
await controller.start();

let node;

const nodeId = () => controller.getCommissionedNodes()[0];
const lockCluster = () => node.getDeviceById(1).getClusterClientById(DoorLock.id);

async function connect(options = {}) {
    node = await controller.getNode(nodeId());
    node.events.stateChanged.on(state => send({ report: "connection", value: NodeStates[state] }));
    node.events.attributeChanged.on(({ path, value }) => send({ report: path.attributeName, value }));
    node.events.eventTriggered.on(({ path, events }) => {
        for (const { data } of events) send({ report: path.eventName, value: data });
    });
    node.connect(options);
    if (!node.initialized) await node.events.initialized;
    // The library leaves out reports of a state it already knows, which is what
    // a home app needs after a repeated command. This hears every report.
    await node.getInteractionClient().subscribeAttribute({
        endpointId: 1,
        clusterId: DoorLock.id,
        attribute: DoorLock.attributes.lockState,
        minIntervalFloorSeconds: 0,
        maxIntervalCeilingSeconds: 60,
        keepSubscriptions: true,
        listener: value => send({ report: "everyLockState", value }),
    });
}

function pairingOptions(code) {
    const { shortDiscriminator, passcode } = ManualPairingCodeCodec.decode(code);
    return {
        commissioning: {
            regulatoryLocation: GeneralCommissioning.RegulatoryLocationType.IndoorOutdoor,
            regulatoryCountryCode: "XX",
        },
        discovery: {
            identifierData: { shortDiscriminator },
            discoveryCapabilities: { ble: true },
            timeout: Seconds(30),
        },
        passcode,
    };
}

const actions = {
    // Proves the setup code like a phone that starts to pair, then sends a
    // command before the lock belongs to a home.
    async lockWhilePairing({ code }) {
        const session = await controller.connectPaseChannel(pairingOptions(code));
        try {
            const client = await controller.createInteractionClient(session);
            await client.invoke({
                endpointId: 1,
                clusterId: DoorLock.id,
                command: DoorLock.commands.lockDoor,
                request: {},
                asTimedRequest: true,
            });
        } finally {
            await session.initiateClose();
        }
    },
    async pair({ code, ssid, password }) {
        const options = pairingOptions(code);
        options.commissioning.wifiNetwork = { wifiSsid: ssid, wifiCredentials: password };
        await controller.commissionNode(options, { connectNodeAfterCommissioning: false });
        await connect();
    },
    connect,
    lock: () => lockCluster().commands.lockDoor({}),
    unlock: () => lockCluster().commands.unlockDoor({}),
    forget: () => controller.removeNode(nodeId(), false),
    // Asks the lock itself and doesn't answer from what it reported before.
    state: () => lockCluster().attributes.lockState.get(true),
};

for await (const line of createInterface({ input: process.stdin })) {
    const { id, do: action, ...options } = JSON.parse(line);
    // Not awaited, so that commands can overlap.
    Promise.resolve()
        .then(() => actions[action](options))
        .then(
            value => send({ id, ok: value ?? null }),
            error => send({ id, error: `${error.constructor.name}: ${error.message}`, code: error.code }),
        );
}
await controller.close();
process.exit(0);
