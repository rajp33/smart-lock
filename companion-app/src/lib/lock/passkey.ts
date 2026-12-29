/** Touch ID and similar, as a passkey whose answers the lock checks itself. */

import { LockError } from "./errors";
import { compress } from "./keys";
import { toText, type Check } from "./messages";

export interface NewPasskey {
  id: Uint8Array;
  /** Compressed P-256 public key. */
  key: Uint8Array;
}

/** Whether this device can check who is using it. */
export async function canCheck(): Promise<boolean> {
  return (
    (await globalThis.PublicKeyCredential?.isUserVerifyingPlatformAuthenticatorAvailable()) ?? false
  );
}

/** Make a passkey on this device. */
export async function make(lockName: string): Promise<NewPasskey> {
  const credential = await prompt(
    navigator.credentials.create({
      publicKey: {
        rp: { id: location.hostname, name: "Smart Lock" },
        user: {
          id: crypto.getRandomValues(new Uint8Array(16)),
          name: lockName,
          displayName: lockName,
        },
        // The lock never sees this first answer, so any challenge will do.
        challenge: crypto.getRandomValues(new Uint8Array(32)),
        pubKeyCredParams: [{ type: "public-key", alg: -7 }],
        authenticatorSelection: {
          authenticatorAttachment: "platform",
          residentKey: "discouraged",
          userVerification: "required",
        },
      },
    }),
  );
  const response = credential.response as AuthenticatorAttestationResponse;
  const algorithm = { name: "ECDSA", namedCurve: "P-256" };
  const key = await crypto.subtle.importKey("spki", response.getPublicKey()!, algorithm, true, [
    "verify",
  ]);
  const point = new Uint8Array(await crypto.subtle.exportKey("raw", key));
  return { id: new Uint8Array(credential.rawId), key: compress(point) };
}

/** Answer the lock's challenge. */
export async function answer(id: Uint8Array, challenge: Uint8Array): Promise<Check> {
  const credential = await prompt(
    navigator.credentials.get({
      publicKey: {
        rpId: location.hostname,
        challenge: new Uint8Array(challenge),
        allowCredentials: [
          { type: "public-key", id: new Uint8Array(id), transports: ["internal"] },
        ],
        userVerification: "required",
        // As long as the lock waits.
        timeout: 30_000,
      },
    }),
  );
  const response = credential.response as AuthenticatorAssertionResponse;
  return {
    auth: toText(new Uint8Array(response.authenticatorData)),
    client: toText(new Uint8Array(response.clientDataJSON)),
    sig: toText(new Uint8Array(response.signature)),
  };
}

async function prompt(asked: Promise<Credential | null>): Promise<PublicKeyCredential> {
  try {
    return (await asked) as PublicKeyCredential;
  } catch {
    // Browsers give the same error for "cancelled", "too late" and "no such passkey".
    throw new LockError("check_cancelled");
  }
}
