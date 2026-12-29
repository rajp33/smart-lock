/**
 * This browser's two signing keys. The browser keeps the private halves and
 * never gives them to a script, not even this one.
 */

const ML_DSA = "ML-DSA-65";
const P256 = { name: "ECDSA", namedCurve: "P-256" };

export interface SigningKeys {
  mlDsa: CryptoKeyPair;
  p256: CryptoKeyPair;
}

/** Whether this browser can keep and use both keys. */
export async function canMakeKeys(): Promise<boolean> {
  try {
    await crypto.subtle.generateKey({ name: ML_DSA }, false, ["sign", "verify"]);
    return true;
  } catch {
    return false;
  }
}

export async function makeKeys(): Promise<SigningKeys> {
  const [mlDsa, p256] = await Promise.all([
    crypto.subtle.generateKey({ name: ML_DSA }, false, ["sign", "verify"]),
    crypto.subtle.generateKey(P256, false, ["sign", "verify"]),
  ]);
  return { mlDsa: mlDsa as CryptoKeyPair, p256 };
}

/** Shorten a P-256 public key from 65 bytes to 33. */
export function compress(point: Uint8Array): Uint8Array {
  if (point.length !== 65 || point[0] !== 4) throw new Error("not a P-256 point");
  return Uint8Array.of(2 + (point[64]! & 1), ...point.subarray(1, 33));
}

/** Both public keys, as the lock stores them. */
export async function publicKeys(keys: SigningKeys): Promise<Uint8Array> {
  const [mlDsa, p256] = await Promise.all([
    // Not in TypeScript's list of formats yet.
    crypto.subtle.exportKey("raw-public" as "raw", keys.mlDsa.publicKey),
    crypto.subtle.exportKey("raw", keys.p256.publicKey),
  ]);
  return join(new Uint8Array(mlDsa), compress(new Uint8Array(p256)));
}

/** Sign with both keys. */
export async function sign(keys: SigningKeys, text: Uint8Array): Promise<Uint8Array> {
  const data = new Uint8Array(text);
  const [mlDsa, p256] = await Promise.all([
    crypto.subtle.sign({ name: ML_DSA }, keys.mlDsa.privateKey, data),
    crypto.subtle.sign({ name: "ECDSA", hash: "SHA-256" }, keys.p256.privateKey, data),
  ]);
  return join(new Uint8Array(mlDsa), new Uint8Array(p256));
}

function join(first: Uint8Array, second: Uint8Array): Uint8Array {
  const both = new Uint8Array(first.length + second.length);
  both.set(first);
  both.set(second, first.length);
  return both;
}
