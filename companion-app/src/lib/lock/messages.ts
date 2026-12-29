/** What the lock and the website say to each other, as JSON. */

export type Role = "owner" | "member";
export type Platform = "other" | "mac" | "windows" | "linux" | "android";
export type Position = "unknown" | "locked" | "unlocked" | "not_fully_locked";

export interface Device {
  id: string;
  name: string;
  role: Role;
  platform: Platform;
  /** Whether it asks for Touch ID or similar. */
  passkey: boolean;
}

export interface Status {
  result: "status";
  lock: Position;
  /** The last movement was not confirmed. */
  jammed: boolean;
  /** Switches measure the position. Older lock software doesn't say. */
  measured?: boolean;
  role: Role;
  passkey: boolean;
  keys_protected: boolean;
  /** Told only once to each owner. */
  new_phones?: Device[];
}

/** A passkey's answer to a challenge from the lock. */
export interface Check {
  auth: string;
  client: string;
  sig: string;
}

export type Request =
  | { cmd: "GetStatus" }
  | { cmd: "Lock" }
  | { cmd: "Token"; check?: Check }
  | { cmd: "Unlock"; token: string }
  | { cmd: "Challenge" }
  | { cmd: "SetPasskey"; key: string; site: string; origin: string; check: Check }
  | { cmd: "ClearPasskey"; check?: Check }
  | { cmd: "Phones" }
  | { cmd: "Invite"; role: Role; check?: Check }
  | { cmd: "Remove"; id: string; check?: Check }
  | { cmd: "GetLogs" };

export type Reply =
  | { result: "ok" }
  | { result: "error"; code: string }
  | Status
  | { result: "token"; token: string }
  | { result: "challenge"; challenge: string }
  | { result: "phones"; phones: Device[] }
  | { result: "code"; code: string }
  | { result: "logs"; lines: string[] };

/** URL-safe base64 without padding, as the lock writes bytes. */
export function toText(bytes: Uint8Array): string {
  return btoa(String.fromCharCode(...bytes))
    .replaceAll("+", "-")
    .replaceAll("/", "_")
    .replaceAll("=", "");
}

/** Read what {@link toText} wrote. */
export function fromText(text: string): Uint8Array {
  const plain = atob(text.replaceAll("-", "+").replaceAll("_", "/"));
  return Uint8Array.from(plain, (char) => char.charCodeAt(0));
}
