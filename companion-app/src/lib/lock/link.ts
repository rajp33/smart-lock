/** One connection to a lock, over Bluetooth or to a simulated one. */

import init, { Joiner, split } from "$lib/generated/phone/lock";
import { LockError } from "./errors";

/** The kinds of message, as numbered in `message.rs`. */
export const Kind = { GetKeys: 1, Keys: 2, Reply: 6, Sealed: 7 } as const;

/** Carries pieces of messages. */
export interface Wire {
  /** The longest piece it carries. */
  readonly pieceLength: number;
  write(piece: Uint8Array): Promise<void>;
  close(): void;
}

/** What a {@link Wire} reports. */
export interface WireEvents {
  piece(piece: Uint8Array): void;
  closed(): void;
}

/** A lock that can be connected to. */
export interface Door {
  readonly id: string;
  readonly name: string;
  open(events: WireEvents): Promise<Wire>;
}

const ANSWER_LIMIT_MS = 8_000;

interface Waiter {
  kind: number;
  resolve(data: Uint8Array): void;
  reject(error: LockError): void;
}

export class Link {
  /** Gets encrypted messages once the session is open. */
  onSealed?: (data: Uint8Array) => void;
  onClosed?: () => void;

  #wire?: Wire;
  #joiner = new Joiner();
  #waiter?: Waiter;
  #closed = false;

  static async open(door: Door): Promise<Link> {
    await init();
    const link = new Link();
    const wire = await door.open({
      piece: (piece) => link.#piece(piece),
      closed: () => link.#end(),
    });
    if (link.#closed) throw new LockError("hung_up");
    link.#wire = wire;
    return link;
  }

  get closed(): boolean {
    return this.#closed;
  }

  async send(kind: number, message: Uint8Array): Promise<void> {
    for (const piece of split(kind, message, this.#wire!.pieceLength) ?? []) {
      if (this.#closed) throw new LockError("hung_up");
      try {
        await this.#wire!.write(piece.bytes());
      } catch {
        this.close();
        throw new LockError("hung_up");
      }
    }
  }

  /** Send a message and wait for one of a certain kind. */
  async exchange(kind: number, message: Uint8Array, expected: number): Promise<Uint8Array> {
    const answer = this.#expect(expected);
    // Its failure is reported by the await below.
    answer.catch(() => {});
    await this.send(kind, message);
    return answer;
  }

  close(): void {
    this.#wire?.close();
    this.#end();
  }

  #expect(kind: number): Promise<Uint8Array> {
    return new Promise((resolve, reject) => {
      if (this.#closed) return reject(new LockError("hung_up"));
      const timer = setTimeout(() => {
        this.#waiter = undefined;
        this.close();
        reject(new LockError("no_answer"));
      }, ANSWER_LIMIT_MS);
      this.#waiter = {
        kind,
        resolve: (data) => (clearTimeout(timer), resolve(data)),
        reject: (error) => (clearTimeout(timer), reject(error)),
      };
    });
  }

  #piece(piece: Uint8Array): void {
    if (this.#closed) return;
    let message;
    try {
      message = this.#joiner.push(piece);
    } catch {
      this.close();
      return;
    }
    if (!message) return;
    const kind = message.kind();
    const data = message.data();
    if (this.#waiter?.kind === kind) {
      const waiter = this.#waiter;
      this.#waiter = undefined;
      waiter.resolve(data);
    } else if (kind === Kind.Sealed && this.onSealed) {
      this.onSealed(data);
    } else {
      this.close();
    }
  }

  #end(): void {
    if (this.#closed) return;
    this.#closed = true;
    this.#waiter?.reject(new LockError("hung_up"));
    this.#waiter = undefined;
    this.onClosed?.();
  }
}
