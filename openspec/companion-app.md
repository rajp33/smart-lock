# Companion Website

A website for pairing with the lock, locking and unlocking it, and choosing who has access. It replaces the desktop app that was planned here first; Raj chose a website on 2026-12-28.

## How it works

```
Browser                                          Lock
┌──────────────────────────────┐                 ┌────────────────────┐
│ Screens (Svelte)             │                 │ Firmware           │
│ Signing keys (WebCrypto)     │    Bluetooth    │                    │
│ Handshake (WebAssembly from  │ ◄─────────────► │ Handshake from     │
│ smart-lock-core)             │                 │ smart-lock-core    │
└──────────────────────────────┘                 └────────────────────┘
```

- There is no server, account or cloud. The website is a folder of files.
- Chrome and Edge can use Bluetooth on Mac, Windows, ChromeOS and Android. Safari and Firefox can't, and neither can any browser on an iPhone. iPhones use Apple Home.
- The keys belong to one web address. Choose the final one before real use.

## Where to look

- What it must do: the `companion-website` spec in `openspec/changes/add-companion-website/`
- The messages it sends: `smart-lock-core/src/access/request.rs`
- How to run and test it: `companion-app/README.md`

## Later

These need new lock software first: setting the servo's positions and checking the sensors, the list of parts, the door position, and updates.
