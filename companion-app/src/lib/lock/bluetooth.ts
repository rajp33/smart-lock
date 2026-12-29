/** The real lock, over the browser's Bluetooth. */

import init, { bluetooth_ids } from "$lib/generated/phone/lock";
import { LockError } from "./errors";
import type { Door, Wire, WireEvents } from "./link";

const CONNECT_LIMIT_MS = 15_000;
/**
 * What fits in a Bluetooth packet on every computer. Browsers don't tell the
 * size that was agreed, and Macs may agree on as little as this.
 */
const PIECE_LENGTH = 182;

async function ids() {
  await init();
  const [service, toLock, fromLock] = bluetooth_ids();
  return { service: service!, toLock: toLock!, fromLock: fromLock! };
}

/** Let the person choose a lock in the browser's own list. */
export async function choose(): Promise<Door> {
  const { service } = await ids();
  try {
    return door(await navigator.bluetooth.requestDevice({ filters: [{ services: [service] }] }));
  } catch (error) {
    if (error instanceof DOMException && error.name === "NotFoundError") {
      throw new LockError("cancelled");
    }
    throw error;
  }
}

/** Find a lock that was chosen before, in browsers that remember. */
export async function remembered(id: string): Promise<Door | undefined> {
  const devices = (await navigator.bluetooth.getDevices?.()) ?? [];
  const device = devices.find((device) => device.id === id);
  return device && door(device);
}

function door(device: BluetoothDevice): Door {
  return {
    id: device.id,
    name: device.name ?? "",
    open: (events) => open(device, events),
  };
}

async function open(device: BluetoothDevice, events: WireEvents): Promise<Wire> {
  const gatt = device.gatt!;
  const { service, toLock, fromLock } = await ids();
  const gone = new AbortController();
  const close = () => {
    gone.abort();
    gatt.disconnect();
  };
  const connect = async () => {
    const server = await gatt.connect();
    const lock = await server.getPrimaryService(service);
    const [outgoing, incoming] = await Promise.all([
      lock.getCharacteristic(toLock),
      lock.getCharacteristic(fromLock),
    ]);
    incoming.addEventListener(
      "characteristicvaluechanged",
      () => {
        const { buffer, byteOffset, byteLength } = incoming.value!;
        events.piece(new Uint8Array(buffer, byteOffset, byteLength).slice());
      },
      { signal: gone.signal },
    );
    await incoming.startNotifications();
    device.addEventListener("gattserverdisconnected", () => (gone.abort(), events.closed()), {
      signal: gone.signal,
    });
    if (!gatt.connected) throw new Error("disconnected");
    return outgoing;
  };
  let timer;
  const late = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(new Error("too slow")), CONNECT_LIMIT_MS);
  });
  try {
    const outgoing = await Promise.race([connect(), late]);
    return {
      pieceLength: PIECE_LENGTH,
      write: (piece) => outgoing.writeValueWithResponse(new Uint8Array(piece)),
      close,
    };
  } catch {
    close();
    throw new LockError("out_of_reach");
  } finally {
    clearTimeout(timer);
  }
}
