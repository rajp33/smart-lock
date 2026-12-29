# Companion website

Pairs with the lock, locks and unlocks it, and manages who has access. See `openspec/companion-app.md` for how it works.

## Set up

You need Bun, Rust, and once:

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.106 --locked   # the version in wasm/Cargo.toml
bun install --frozen-lockfile
```

Then compile the lock's handshake. Do this again after a change in `wasm/` or `smart-lock-core/`:

```bash
bun run wasm
```

## Run

```bash
bun run dev:demo   # with a pretend lock, no hardware needed
bun run dev        # with a real lock, in Chrome or Edge
```

Bluetooth works on `http://localhost` and on `https` addresses only. A browser paired on one address isn't paired on another.

## Check

```bash
bun run check && bun run lint && bun run format:check && bun run test
bun run build && bun run build:demo && bun run test:e2e
```

The browser tests need a Chrome that has ML-DSA. `bunx playwright install chromium` gets one, or set `CHROME` to the path of another.

- `e2e/lock.spec.ts` tests the demo, whose pretend lock runs the lock's real session code and controller.
- `e2e/bluetooth.spec.ts` tests the real website with a pretend Bluetooth radio, with reloads and two browsers.

Neither uses real Bluetooth. Test that with the board.
