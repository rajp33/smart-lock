/** An encrypted session with the lock. */

import init, { code_kind, phone_id, Session } from "$lib/generated/phone/lock";
import { LockError } from "./errors";
import { publicKeys, sign, type SigningKeys } from "./keys";
import { Kind, Link, type Door } from "./link";
import type { Reply, Request, Status } from "./messages";
import type { Paired } from "./storage";

export interface NewDevice {
  name: string;
  /** The number of its platform in `handshake.rs`. */
  platform: number;
}

/** What pairing gives this browser to remember. */
export type Pairing = Pick<Paired, "id" | "lockKeys" | "secret">;

/** What a text from a QR code is for, or nothing if it isn't for a lock. */
export async function kindOfCode(text: string): Promise<"setup" | "invite" | undefined> {
  await init();
  return code_kind(text) as "setup" | "invite" | undefined;
}

export class Client {
  /** Gets every status, including those that the lock sends on its own. */
  onStatus?: (status: Status) => void;
  onClosed?: () => void;

  #link: Link;
  #session: Session;
  #waiting?: { cmd: string; resolve(reply: Reply): void; reject(error: LockError): void };
  #queue: Promise<unknown> = Promise.resolve();

  private constructor(link: Link, session: Session) {
    this.#link = link;
    this.#session = session;
    link.onSealed = (data) => this.#receive(data);
    link.onClosed = () => {
      this.#waiting?.reject(new LockError("hung_up"));
      this.#waiting = undefined;
      this.onClosed?.();
    };
  }

  /**
   * Connect as an enrolled device. The first status can hold news that the
   * lock tells only once, so `onStatus` is needed from the start.
   */
  static async connect(
    door: Door,
    paired: Paired,
    onStatus: (status: Status) => void,
  ): Promise<Client> {
    const link = await Link.open(door);
    try {
      const session = Session.enrolled(paired.lockKeys, paired.id, paired.secret);
      if (!session) throw new LockError("not_proved");
      const text = await Client.#greet(link, session);
      const proof = session.prove(await sign(paired.keys, text));
      const client = new Client(link, session);
      client.onStatus = onStatus;
      await link.send(Kind.Sealed, proof!);
      // Also shows that the lock took the proof.
      await client.ask({ cmd: "GetStatus" });
      return client;
    } catch (error) {
      link.close();
      throw error;
    }
  }

  /** Pair with a setup code or an invite. */
  static async pair(
    door: Door,
    code: string,
    keys: SigningKeys,
    device: NewDevice,
  ): Promise<[Client, Pairing]> {
    const link = await Link.open(door);
    try {
      const lockKeys = await link
        .exchange(Kind.GetKeys, new Uint8Array(), Kind.Keys)
        .catch(notOpen);
      const session = Session.pairing(lockKeys, code);
      if (!session) throw new LockError("wrong_lock");
      const text = await Client.#greet(link, session).catch(notOpen);
      const mine = await publicKeys(keys);
      const message = session.enroll(mine, await sign(keys, text), device.name, device.platform);
      if (!message) throw new LockError("bad_name");
      const sealed = await link.exchange(Kind.Sealed, message, Kind.Sealed).catch(notOpen);
      const answer = session.open(sealed);
      if (!answer) throw new LockError("not_proved");
      if (answer.length < 32) throw new LockError("full");
      const client = new Client(link, session);
      return [client, { id: phone_id(mine)!, lockKeys, secret: answer.slice(0, 32) }];
    } catch (error) {
      link.close();
      throw error;
    }
  }

  /** Say hello and check that the lock is real. Returns the text to sign. */
  static async #greet(link: Link, session: Session): Promise<Uint8Array> {
    const reply = await link.exchange(session.hello_kind(), session.hello(), Kind.Reply);
    const text = session.read_reply(reply);
    if (!text) throw new LockError("not_proved");
    return text;
  }

  /** Send a request and wait for its answer. A refusal is thrown. */
  ask<C extends Request["cmd"]>(request: Extract<Request, { cmd: C }>): Promise<ReplyTo<C>> {
    // One at a time, because answers don't say what they answer.
    const answer = this.#queue.then(() => this.#ask(request));
    this.#queue = answer.catch(() => {});
    return answer as Promise<ReplyTo<C>>;
  }

  get closed(): boolean {
    return this.#link.closed;
  }

  close(): void {
    this.onClosed = undefined;
    this.#link.close();
  }

  async #ask(request: Request): Promise<Reply> {
    const sealed = this.#session.seal(new TextEncoder().encode(JSON.stringify(request)));
    if (!sealed || this.#link.closed) throw new LockError("hung_up");
    let timer;
    const answer = new Promise<Reply>((resolve, reject) => {
      this.#waiting = { cmd: request.cmd, resolve, reject };
      timer = setTimeout(() => {
        reject(new LockError("no_answer"));
        this.#link.close();
      }, 8_000);
    });
    // Its failure is reported by the await below.
    answer.catch(() => {});
    try {
      await this.#link.send(Kind.Sealed, sealed);
      const reply = await answer;
      if (reply.result === "error") throw LockError.fromCode(reply.code);
      return reply;
    } finally {
      clearTimeout(timer);
      this.#waiting = undefined;
    }
  }

  #receive(sealed: Uint8Array): void {
    const json = this.#session.open(sealed);
    if (!json) return this.#link.close();
    const reply: Reply = JSON.parse(new TextDecoder().decode(json));
    if (reply.result === "status") {
      this.onStatus?.(reply);
      // Otherwise it is news that crossed the request.
      if (this.#waiting?.cmd !== "GetStatus") return;
    }
    this.#waiting?.resolve(reply);
  }
}

/** A lock that isn't open for pairing hangs up without saying why. */
function notOpen(error: unknown): never {
  throw error instanceof LockError && error.reason === "hung_up"
    ? new LockError("not_open")
    : error;
}

type ReplyTo<C extends Request["cmd"]> = Extract<
  Reply,
  {
    result: C extends "GetStatus"
      ? "status"
      : C extends "Token"
        ? "token"
        : C extends "Challenge"
          ? "challenge"
          : C extends "Phones"
            ? "phones"
            : C extends "Invite"
              ? "code"
              : C extends "GetLogs"
                ? "logs"
                : "ok";
  }
>;
