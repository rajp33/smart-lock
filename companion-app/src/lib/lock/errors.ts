/** Why something with the lock did not work. */
export type Reason =
  // Reaching it
  | "cancelled"
  | "out_of_reach"
  | "hung_up"
  | "no_answer"
  // Trusting it
  | "wrong_lock"
  | "not_proved"
  // Pairing
  | "not_open"
  // This browser
  | "check_cancelled"
  | "check_missing"
  // Refused by the lock
  | "invalid"
  | "owners_only"
  | "check_needed"
  | "check_failed"
  | "bad_token"
  | "not_enrolled"
  | "busy"
  | "no_servo"
  | "resetting"
  | "refused"
  | "full"
  | "last_owner"
  | "not_found"
  | "bad_name"
  | "storage";

const WORDS: Record<Reason, string> = {
  cancelled: "Nothing was chosen.",
  out_of_reach: "The lock is out of reach. Move closer to the door.",
  hung_up: "The lock ended the connection.",
  no_answer: "The lock did not answer.",
  wrong_lock: "The lock you chose doesn't match the code.",
  not_proved: "That lock could not prove that it is yours.",
  not_open: "The lock isn't open for a new device.",
  check_cancelled: "The check was cancelled, so nothing changed.",
  check_missing: "This browser lost its passkey for the lock. Pair again to set it up anew.",
  invalid: "The lock did not understand this website. One of them may need an update.",
  owners_only: "Only owners can do that.",
  check_needed: "The lock wants to check that it's you first.",
  check_failed: "The lock could not confirm that it was you. Try again.",
  bad_token: "That took too long. Try again.",
  not_enrolled: "The lock no longer accepts this device.",
  busy: "The lock is already turning. Try again when it stops.",
  no_servo: "The motor isn't ready.",
  resetting: "The lock is being reset.",
  refused: "The lock refused.",
  full: "The lock has no room for another device. Remove one first.",
  last_owner: "The lock needs at least one owner.",
  not_found: "That device is no longer on the lock.",
  bad_name: "The lock can't use that name.",
  storage: "The lock could not save that. Try again.",
};

/** A failure that can be explained to the person. */
export class LockError extends Error {
  constructor(readonly reason: Reason) {
    super(WORDS[reason]);
  }

  /** The error for a code from the lock, including codes from newer locks. */
  static fromCode(code: string): LockError {
    return new LockError(code in WORDS ? (code as Reason) : "refused");
  }
}

/** Words for anything that was thrown. */
export function explain(error: unknown): string {
  return error instanceof LockError ? error.message : "Something went wrong. Try again.";
}
