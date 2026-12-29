/** What this browser remembers about its lock, in IndexedDB. */

import type { SigningKeys } from "./keys";

export interface Paired {
  keys: SigningKeys;
  /** The id that the lock knows this browser by. */
  id: Uint8Array;
  lockKeys: Uint8Array;
  /** The secret that the lock gave this browser. */
  secret: Uint8Array;
  /** What the person calls the lock. Only this browser knows it. */
  lockName: string;
  /** The browser's own id for the Bluetooth device. */
  bluetoothId: string;
  /** The passkey, if Touch ID or similar is on. */
  passkey?: Uint8Array;
  /** The last position that the lock reported. */
  last?: { locked: boolean; at: number };
}

const STORE = "lock";
const KEY = "paired";

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open("smart-lock", 1);
    request.onupgradeneeded = () => request.result.createObjectStore(STORE);
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

async function run<T>(
  mode: IDBTransactionMode,
  work: (store: IDBObjectStore) => IDBRequest<T>,
): Promise<T> {
  const database = await open();
  try {
    return await new Promise((resolve, reject) => {
      const transaction = database.transaction(STORE, mode);
      const request = work(transaction.objectStore(STORE));
      transaction.oncomplete = () => resolve(request.result);
      transaction.onerror = () => reject(transaction.error);
      transaction.onabort = () => reject(transaction.error);
    });
  } finally {
    database.close();
  }
}

export function load(): Promise<Paired | undefined> {
  return run("readonly", (store) => store.get(KEY));
}

export async function save(paired: Paired): Promise<void> {
  await run("readwrite", (store) => store.put(paired, KEY));
  // Asks the browser not to clear the keys when space runs low.
  await navigator.storage?.persist?.();
}

export async function forget(): Promise<void> {
  await run("readwrite", (store) => store.delete(KEY));
}
