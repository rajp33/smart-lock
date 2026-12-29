# Harness Engineering Progress

Recorded checklist for the repository's test, lint, CI, and developer-documentation harness.

| Step | Description | Status |
|------|-------------|--------|
| 1 | Add `cargo test` to CI | Done |
| 2 | Enhance CLAUDE.md with conventions | Done |
| 3 | Pre-commit hooks via Lefthook | Done |
| 4 | Frontend linting & formatting (OxLint + OxFmt) | Done |
| 5 | Security audit in CI (cargo-deny) | Done |
| 6 | Architecture fitness tests | Done |
| 7 | Property-based testing for state machine | Done |
| 8 | Workspace rustfmt config | Done |
| 9 | Companion app test framework (Vitest) | Done |
| 10 | Harness documentation (`README.md`, `CLAUDE.md`, `firmware/TESTING.md`) | Done |

## Verification Commands

- Core: `cargo test --all-features --package smart-lock-core`
- Firmware: `cd firmware && cargo build --release && cargo clippy -- -D warnings`
- Frontend: `cd companion-app && bun run check && bun run lint && bun run format:check && bun run test`
- All staged-file hooks: `lefthook run pre-commit`

CI keeps host core, the companion website, and ESP32-C6 firmware checks in separate jobs so target configuration cannot leak between them. The firmware budget uses loadable `text + data`, excluding debug metadata and zero-initialized RAM.

Latest local security audit: `cargo deny check` completed with 0 vulnerabilities and 0 errors; it reports only the repository's existing duplicate-version/source warnings.

Latest release firmware flash/load footprint: 1,069,948 bytes, within the 2,097,152-byte CI budget.
