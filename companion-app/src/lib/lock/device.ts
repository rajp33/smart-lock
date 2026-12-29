/** What kind of device and browser this is. */

import { canMakeKeys } from "./keys";

export type Support = "ok" | "iphone" | "other_browser" | "old_browser";

interface Kind {
  /** Its number in `handshake.rs`. */
  platform: number;
  /** A first suggestion for its name. */
  name: string;
  /** What it calls checking who you are. */
  check: string;
}

/** Tell the kind of device from the browser's description of itself. */
export function kindOf(userAgent: string): Kind {
  if (/Android/.test(userAgent)) {
    return { platform: 4, name: "Android phone", check: "fingerprint or face" };
  }
  if (/Macintosh/.test(userAgent)) return { platform: 1, name: "Mac", check: "Touch ID" };
  if (/Windows/.test(userAgent)) {
    return { platform: 2, name: "Windows PC", check: "Windows Hello" };
  }
  if (/CrOS/.test(userAgent)) return { platform: 3, name: "Chromebook", check: "your PIN" };
  if (/Linux/.test(userAgent)) return { platform: 3, name: "Linux PC", check: "a passkey" };
  return { platform: 0, name: "This device", check: "a passkey" };
}

/** iPads say that they are Macs, but Macs have no touch screen. */
export function isIphone(userAgent: string, touchPoints: number): boolean {
  return /iPhone|iPad|iPod/.test(userAgent) || (/Macintosh/.test(userAgent) && touchPoints > 1);
}

/** Whether this browser can talk to a lock. */
export async function support(needsBluetooth: boolean): Promise<Support> {
  if (needsBluetooth && !navigator.bluetooth) {
    return isIphone(navigator.userAgent, navigator.maxTouchPoints) ? "iphone" : "other_browser";
  }
  return (await canMakeKeys()) ? "ok" : "old_browser";
}

/** Longest name in bytes that the lock stores. */
export const MAX_NAME_BYTES = 24;

/** Whether the lock would take this name. */
export function isGoodName(name: string): boolean {
  return (
    name.trim() !== "" &&
    new TextEncoder().encode(name).length <= MAX_NAME_BYTES &&
    !/\p{Cc}/u.test(name)
  );
}
