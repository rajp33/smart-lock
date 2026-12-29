/** A lock without hardware, for the demo and the tests. Not in the real website. */

import init, { SimulatedLock } from "$lib/generated/simulator/lock";
import { LockError } from "./errors";
import type { Door, Wire, WireEvents } from "./link";

const TICK_MS = 50;

class Demo {
  /** Whether the lock can be reached. */
  inReach = $state(true);
  stuck = $state(false);
  code = $state("");

  #lock?: SimulatedLock;
  #hangUps = new Set<() => void>();

  async start(): Promise<void> {
    await init();
    this.#lock = new SimulatedLock();
    this.code = this.#lock.setup_code();
  }

  holdButton(): void {
    this.#hangUpAll();
    this.#lock!.hold_button(performance.now());
  }

  turnByHand(): void {
    this.#lock!.turn_by_hand(!this.#lock!.is_locked(), performance.now());
  }

  setStuck(stuck: boolean): void {
    this.stuck = stuck;
    this.#lock!.set_stuck(stuck);
  }

  setInReach(inReach: boolean): void {
    this.inReach = inReach;
    if (!inReach) this.#hangUpAll();
  }

  readonly door: Door = {
    id: "simulated",
    name: "SmartLock-0000",
    open: (events) => this.#open(events),
  };

  #hangUpAll(): void {
    for (const hangUp of this.#hangUps) hangUp();
  }

  async #open(events: WireEvents): Promise<Wire> {
    await new Promise((resolve) => setTimeout(resolve, 200));
    if (!this.inReach) throw new LockError("out_of_reach");
    const link = this.#lock!.connect(performance.now());
    const close = () => {
      clearInterval(timer);
      this.#hangUps.delete(hangUp);
    };
    const hangUp = () => {
      close();
      events.closed();
    };
    const timer = setInterval(() => {
      link.tick(performance.now());
      for (let piece = link.read(); piece; piece = link.read()) events.piece(piece);
      if (!link.is_open()) hangUp();
    }, TICK_MS);
    this.#hangUps.add(hangUp);
    return {
      pieceLength: 182,
      write: async (piece) => link.write(piece, performance.now()),
      close,
    };
  }
}

export const demo = new Demo();
