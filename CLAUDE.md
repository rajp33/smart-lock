<!-- OPENSPEC:START -->
# OpenSpec Instructions

These instructions are for AI assistants working in this project.

Always open `@/openspec/AGENTS.md` when the request:
- Mentions planning or proposals (words like proposal, spec, change, plan)
- Introduces new capabilities, breaking changes, architecture shifts, or big performance/security work
- Sounds ambiguous and you need the authoritative spec before coding

Use `@/openspec/AGENTS.md` to learn:
- How to create and apply change proposals
- Spec format and conventions
- Project structure and guidelines

Keep this managed block so 'openspec update' can refresh the instructions.

<!-- OPENSPEC:END -->

Always use Context7 MCP when I need library/API documentation, code generation, setup or configuration steps without me having to explicitly ask.

# Project Structure

Cargo workspace with 3 crates:

- `firmware/` — ESP32-C6 embedded firmware (`no_std`, target `riscv32imac-unknown-none-elf`). Uses Embassy async executor + esp-hal.
- `smart-lock-core/` — Hardware-agnostic business logic library (`no_std` compatible). Host-testable with standard `cargo test`.
- `companion-app/` — Tauri 2 desktop app. Svelte 5 + TypeScript frontend, Rust backend in `src-tauri/`.

# Architecture Constraints

- `smart-lock-core` MUST remain `no_std` compatible (uses `#![cfg_attr(not(test), no_std)]`)
- `firmware` MUST remain `#![no_std]` — no `std` imports
- All testable business logic MUST live in `smart-lock-core`, not in `firmware`
- `firmware` depends on `smart-lock-core`; the reverse dependency is forbidden
- `companion-app/src-tauri` MAY depend on `smart-lock-core` (without `defmt` feature) for shared types

# Rust Conventions

- Doc comments on all public items
- Use `#[cfg_attr(feature = "defmt", derive(defmt::Format))]` for types shared with firmware
- Prefer exhaustive `match` arms over `_` wildcards for enums that may grow
- Stack size budget: 1024 bytes per function in firmware (enforced via `.clippy.toml`)

# Frontend Conventions

- Package manager: Bun (never npm or yarn)
- Svelte 5 runes syntax preferred
- TypeScript strict mode (enforced via `tsconfig.json`)
- Linting: OxLint. Formatting: OxFmt.

# Testing Conventions

- Every module in `smart-lock-core` must have a `#[cfg(test)] mod tests` block
- Test naming: `test_<behavior_under_test>`
- Run `cargo test --all-features --package smart-lock-core` before pushing

# Quick Commands

```bash
cargo build --release --package smart-lock-core          # host core build
cargo test --all-features --package smart-lock-core      # run core tests, including JSON protocol
cargo clippy --all-features --package smart-lock-core -- -D warnings
cargo clippy --manifest-path companion-app/src-tauri/Cargo.toml --all-targets -- -D warnings
cd firmware && cargo build --release                     # ESP32-C6 cross-build
cd firmware && cargo clippy -- -D warnings               # embedded lint
cargo fmt --all -- --check                               # format check
cd companion-app && bun run check                        # svelte type-check
cd companion-app && bun run lint                         # oxlint
cd companion-app && bun run format:check                 # oxfmt check
cd companion-app && bun run test                         # vitest unit tests
cargo deny check                                         # security + license audit
lefthook run pre-commit                                  # run all pre-commit hooks
```
