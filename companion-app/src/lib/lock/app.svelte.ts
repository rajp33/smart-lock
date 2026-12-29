/** Everything the screens show, and everything they can do. */

import { choose, remembered } from "./bluetooth";
import { Client } from "./client";
import { isGoodName, kindOf, support, type Support } from "./device";
import { explain, LockError } from "./errors";
import { makeKeys } from "./keys";
import type { Door } from "./link";
import { fromText, toText, type Check, type Device, type Role, type Status } from "./messages";
import * as passkey from "./passkey";
import * as storage from "./storage";
import type { Paired } from "./storage";

export type Phase =
  | "starting"
  /** This browser has no lock yet. */
  | "unpaired"
  /** The browser wants a click before it connects. */
  | "ready"
  | "connecting"
  | "connected"
  /** Could not be reached. */
  | "offline"
  /** The connection was lost while the lock was turning. */
  | "lost"
  /** The lock hung up on this device's hello. */
  | "refused"
  /** Something answered that isn't the paired lock. */
  | "fake";

export type Action = "lock" | "unlock";

/** Less than the minute after which the lock hangs up on a silent device. */
const KEEP_ALIVE_MS = 25_000;
/** The lock has only three places, so a page nobody looks at gives its place up. */
const HIDDEN_LIMIT_MS = 60_000;
/** Longer than the lock itself waits for a turn to end. */
const TURN_LIMIT_MS = 8_000;
const RETRY_LIMIT_MS = 4_000;

export const isDemo = import.meta.env.VITE_DEMO === "1";

export class LockApp {
  support = $state<Support>("ok");
  phase = $state<Phase>("starting");
  status = $state<Status>();
  /** What the lock is doing for this device now. */
  moving = $state<Action>();
  /** Waiting for the person to pass Touch ID or similar. */
  checking = $state(false);
  /** What this device asked for last. */
  wanted = $state<Action>("lock");
  /** Why the last action failed. */
  problem = $state("");
  lockName = $state("Front door");
  deviceId = $state("");
  /** The position when the lock was last heard, for when it is out of touch. */
  last = $state<{ locked: boolean; at: number }>();
  /** Added with the setup code, and not looked at yet. */
  newDevices = $state<Device[]>([]);

  readonly device = kindOf(navigator.userAgent);

  #paired?: Paired;
  #door?: Door;
  #client?: Client;
  #keepAlive?: ReturnType<typeof setInterval>;
  #hidden?: ReturnType<typeof setTimeout>;
  #settled?: () => void;
  #wasJammed = false;

  get isOwner(): boolean {
    return this.status?.role === "owner";
  }

  async start(): Promise<void> {
    this.support = await support(!isDemo);
    if (this.support !== "ok") return;
    if (isDemo) {
      const { demo } = await import("./simulated.svelte");
      await demo.start();
      // The simulated lock is new each time, so it doesn't know the old keys.
      await storage.forget();
      this.#door = demo.door;
    }
    document.addEventListener("visibilitychange", () => this.#visibility());
    this.#paired = await storage.load();
    if (!this.#paired) {
      this.phase = "unpaired";
      return;
    }
    this.#remember(this.#paired);
    this.#door ??= await remembered(this.#paired.bluetoothId).catch(() => undefined);
    if (this.#door) await this.connect();
    else this.phase = "ready";
  }

  /** Connect, and let the person choose the lock if the browser forgot it. */
  async connect(): Promise<void> {
    if (!this.#paired || this.phase === "connecting" || this.phase === "connected") return;
    this.problem = "";
    if (!this.#door) {
      try {
        this.#door = await choose();
      } catch (error) {
        if (!(error instanceof LockError && error.reason === "cancelled")) {
          this.problem = "Turn Bluetooth on and let this browser use it, then try again.";
        }
        return;
      }
    }
    this.phase = "connecting";
    const door = this.#door;
    const paired = this.#paired;
    const attempt = () => Client.connect(door, paired, (status) => this.#heard(status));
    try {
      // One lost packet shouldn't look like a refusal.
      const client = await attempt().catch((error) => {
        if (error instanceof LockError && error.reason === "hung_up") return attempt();
        throw error;
      });
      if (paired.bluetoothId !== door.id) await this.#save({ bluetoothId: door.id });
      this.#use(client);
    } catch (error) {
      const reason = error instanceof LockError ? error.reason : "no_answer";
      this.phase = reason === "hung_up" ? "refused" : reason === "not_proved" ? "fake" : "offline";
      // It may have been the wrong one, so ask again next time.
      if (!isDemo && this.phase !== "offline") this.#door = undefined;
    }
  }

  /** Choose from the browser's list again. */
  async connectToAnother(): Promise<void> {
    if (!isDemo) this.#door = undefined;
    await this.connect();
  }

  /** Pair this browser with a lock. The person chooses it. */
  async pair(code: string, name: string): Promise<void> {
    if (!isGoodName(name)) throw new LockError("bad_name");
    const door = isDemo ? this.#door! : await choose();
    this.#drop();
    if (this.#paired) this.phase = "offline";
    const keys = this.#paired?.keys ?? (await makeKeys());
    const [client, pairing] = await Client.pair(door, code, keys, {
      name: name.trim(),
      platform: this.device.platform,
    });
    this.#door = door;
    // The lock starts over with this device, so an old passkey is gone.
    this.#paired = { ...pairing, keys, lockName: this.lockName, bluetoothId: door.id };
    try {
      await storage.save(this.#paired);
      this.#remember(this.#paired);
      client.onStatus = (status) => this.#heard(status);
      await client.ask({ cmd: "GetStatus" });
      this.#use(client);
    } catch (error) {
      client.close();
      this.phase = "offline";
      throw error;
    }
  }

  async move(action: Action): Promise<void> {
    const client = this.#client;
    if (!client || this.moving) return;
    this.problem = "";
    this.wanted = action;
    this.moving = action;
    // Until the lock gets somewhere, it goes on reporting an earlier jam.
    this.#wasJammed = this.status?.jammed === true;
    try {
      if (action === "lock") {
        await client.ask({ cmd: "Lock" });
      } else {
        const check = await this.#check(client);
        const { token } = await client.ask({ cmd: "Token", ...check });
        await client.ask({ cmd: "Unlock", token });
      }
      // The lock says nothing more if it was there already.
      await client.ask({ cmd: "GetStatus" });
      await this.#turnEnds(client);
    } catch (error) {
      // A lost connection has its own screen.
      if (this.phase === "connected") this.problem = explain(error);
    } finally {
      this.moving = undefined;
    }
  }

  async devices(): Promise<Device[]> {
    return (await this.#ready().ask({ cmd: "Phones" })).phones;
  }

  async logs(): Promise<string[]> {
    return (await this.#ready().ask({ cmd: "GetLogs" })).lines;
  }

  /** Make a one-time code for another device. */
  async invite(role: Role): Promise<string> {
    const client = this.#ready();
    const check = await this.#check(client);
    return (await client.ask({ cmd: "Invite", role, ...check })).code;
  }

  async remove(id: string): Promise<void> {
    const client = this.#ready();
    const check = await this.#check(client);
    await client.ask({ cmd: "Remove", id, ...check });
    this.newDevices = this.newDevices.filter((device) => device.id !== id);
  }

  /** Ask for Touch ID or similar before this device unlocks, or stop asking. */
  async setCheck(on: boolean): Promise<void> {
    const client = this.#ready();
    if (on) {
      const made = await passkey.make(this.lockName);
      const { challenge } = await client.ask({ cmd: "Challenge" });
      const check = await passkey.answer(made.id, fromText(challenge));
      await client.ask({
        cmd: "SetPasskey",
        key: toText(made.key),
        site: location.hostname,
        origin: location.origin,
        check,
      });
      await this.#save({ passkey: made.id });
    } else {
      await client.ask({ cmd: "ClearPasskey", ...(await this.#check(client)) });
      await this.#save({ passkey: undefined });
    }
    await client.ask({ cmd: "GetStatus" });
  }

  async rename(name: string): Promise<void> {
    this.lockName = name.trim() || "Front door";
    await this.#save({ lockName: this.lockName });
  }

  dismissNewDevices(): void {
    this.newDevices = [];
  }

  /**
   * Forget the lock. Returns whether the lock also forgot this device, which
   * only owners can ask for, and not the last one.
   */
  async forget(): Promise<boolean> {
    let removed = false;
    if (this.#client && this.isOwner) {
      removed = await this.remove(this.deviceId).then(
        () => true,
        (error: unknown) => {
          // Nothing is forgotten if the person changed their mind.
          if (error instanceof LockError && error.reason === "check_cancelled") throw error;
          return false;
        },
      );
    }
    this.#drop();
    this.#paired = undefined;
    await storage.forget();
    if (!isDemo) this.#door = undefined;
    this.status = undefined;
    this.last = undefined;
    this.newDevices = [];
    this.problem = "";
    this.phase = "unpaired";
    return removed;
  }

  /** The passkey's answer for the next request, if the lock wants one. */
  async #check(client: Client): Promise<{ check?: Check }> {
    if (!this.status?.passkey) return {};
    const id = this.#paired?.passkey;
    if (!id) throw new LockError("check_missing");
    const { challenge } = await client.ask({ cmd: "Challenge" });
    this.checking = true;
    try {
      return { check: await passkey.answer(id, fromText(challenge)) };
    } finally {
      this.checking = false;
    }
  }

  #ready(): Client {
    if (!this.#client) throw new LockError("hung_up");
    return this.#client;
  }

  #remember(paired: Paired): void {
    this.lockName = paired.lockName;
    this.deviceId = toText(paired.id);
    this.last = paired.last;
  }

  async #save(change: Partial<Paired>): Promise<void> {
    if (!this.#paired) return;
    this.#paired = { ...this.#paired, ...change };
    await storage.save(this.#paired);
  }

  #use(client: Client): void {
    this.#client = client;
    this.phase = "connected";
    client.onClosed = () => this.#closed();
    this.#keepAlive = setInterval(() => {
      client.ask({ cmd: "GetStatus" }).catch(() => {});
    }, KEEP_ALIVE_MS);
    // It may have closed while the page was still getting ready.
    if (client.closed) this.#closed();
  }

  #drop(): void {
    if (this.#client && this.last) void this.#save({ last: $state.snapshot(this.last) });
    clearInterval(this.#keepAlive);
    this.#client?.close();
    this.#client = undefined;
    this.#settled?.();
  }

  #closed(): void {
    const wasMoving = this.moving !== undefined;
    this.#drop();
    if (wasMoving) {
      this.phase = "lost";
    } else {
      this.phase = "offline";
      // Once, in case the lock only wanted its place back.
      if (!document.hidden) void this.connect();
    }
  }

  #heard(status: Status): void {
    this.status = status;
    if (status.new_phones?.length) this.newDevices = status.new_phones;
    if (status.lock === "locked" || status.lock === "unlocked") {
      const last = { locked: status.lock === "locked", at: Date.now() };
      const changed = this.last?.locked !== last.locked;
      this.last = last;
      // The time is saved when the connection ends.
      if (changed) void this.#save({ last });
    }
    if (this.#isSettled()) this.#settled?.();
  }

  /** Whether the turn that this device asked for has ended. */
  #isSettled(): boolean {
    const { lock, jammed } = this.status ?? {};
    const target = this.moving === "lock" ? "locked" : "unlocked";
    return lock === target || (jammed === true && !this.#wasJammed);
  }

  /** Wait until the lock says how the turn ended. */
  async #turnEnds(client: Client): Promise<void> {
    if (this.#isSettled()) return;
    let timer;
    await new Promise<void>((resolve) => {
      this.#settled = resolve;
      timer = setTimeout(resolve, this.#wasJammed ? RETRY_LIMIT_MS : TURN_LIMIT_MS);
    });
    clearTimeout(timer);
    this.#settled = undefined;
    if (this.#isSettled()) return;
    const { jammed } = await client.ask({ cmd: "GetStatus" });
    if (!jammed && !this.#isSettled()) throw new LockError("no_answer");
  }

  #visibility(): void {
    clearTimeout(this.#hidden);
    if (document.hidden) {
      this.#hidden = setTimeout(() => {
        if (this.phase !== "connected" || this.moving) return;
        this.#drop();
        this.phase = "offline";
      }, HIDDEN_LIMIT_MS);
    } else if (this.phase === "offline") {
      void this.connect();
    }
  }
}

export const app = new LockApp();
