# Local bleps patch

This directory is based on upstream `bleps` commit
`a5148d8ae679e021b78f53fd33afb8bb35d0b62e` (MIT OR Apache-2.0).

Local changes are intentionally narrow:

- reject ATT Prepare Write with `RequestNotSupported` because upstream invokes
  characteristic callbacks before Execute Write, which is unsafe for actuator commands;
- expose the negotiated MTU, notification capacity, and active connection handle so the
  application can avoid silently truncated JSON and manage its single connection.
- expose the already-implemented LE scan-response HCI command on the async API, matching
  the blocking API.
- preserve partially received HCI packets in `Ble` so cancelling and recreating `poll()`
  cannot lose a packet prefix, and validate fragmented ACL handle/boundary/length/capacity
  before reassembly;
- track/reset the real connection handle and use it for disconnect;
- expose whether a client is connected, since connection handle 0 is ambiguous;
- expose CCCD state and an exact, subscribed notification send operation;
- validate ATT/L2CAP lengths, enforce the ATT MTU floor and fixed-buffer framing bound;
- consistently reject unsupported Prepare/Execute Write operations before callbacks.

The upstream license files are retained in this directory.
