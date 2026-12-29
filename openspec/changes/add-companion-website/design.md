# Design: Companion website

## Decisions

- **The handshake runs as WebAssembly built from `smart-lock-core`.** The lock's tests, attacks and test vectors then cover the website too. A second version in TypeScript would have to be kept in step and checked by itself.
- **The browser holds the signing keys.** ML-DSA-65 and P-256 keys are made by WebCrypto as non-extractable and kept in IndexedDB. The WebAssembly code only returns the text to sign. Browsers without ML-DSA get an "Update first" page, never a weaker session.
- **The 32-byte phone secret is stored as plain bytes**, because the handshake needs it. It opens nothing without the two signing keys.
- **Nothing from another address may run.** A strict content security policy is part of the page, and the fonts and libraries are bundled.
- **Invites are links whose code comes after the `#`**, so a phone's camera opens the right page and the code never reaches the web server. The page removes it from the address bar at once.
- **Pieces of 182 bytes.** Browsers don't tell the size that was agreed, and this fits every computer.
- **The website never claims a position it wasn't told.** The picture stops short of the end until the lock confirms. If the lock's `measured` is false or missing, the page says that the position is assumed.
- **Hidden pages let go after a minute**, because the lock has three places. They connect again when shown.

## Risks

- Clearing the browser's data deletes its keys. → The website asks the browser to keep them and says so before pairing.
- Chrome forgets which lock was chosen unless a browser feature is on. → One click on Connect after each load in that case.
- A lock that refuses a device hangs up without saying why. → The website tries twice, then says that the device may have been removed or the lock reset.
