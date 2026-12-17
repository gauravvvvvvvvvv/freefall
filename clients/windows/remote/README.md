# Freefall remote relay prototype

Loop: console (Muse browser / phone) -> relay -> agent bridge (laptop)
-> freefall-windows client + brain. Agent dials out; no inbound ports.

- `relay.py` — rooms by pairing code, forwards JSON, stores nothing.
- `console.html` — browser console: live screen, mode, task box, stop.
- `agent_bridge.py` — laptop side: task/stop/observe, spawns the real
  `freefall-windows` per task, streams output + frames.
- `agent_stub.py`, `test_loop.py` — VM-testable fakes. Loop verified
  17 Dec 2026 (console task -> frame + result -> stop; bridge observe ->
  task log -> result exit 0).

Known prototype gaps, in order:
1. Frames here are raw screenshots (PIL ImageGrab on Windows). Production
   frames must come through the client's capture path so Private mode
   masking and password-field blackout apply. Never ship raw grab.
2. Pairing code is the only auth. Production: device identity, per-session
   approval by Gaurav, scopes (observe/dry-run/background/drive), expiry,
   revocation, audit log, E2E encryption so the relay sees metadata only.
3. Confirmations (send/delete/pay/credentials) must route to Gaurav,
   not be auto-approved by the console session. `--yes` in the bridge is
   only for a session he already approved at that scope.
4. Hosting: tailnet-only first test (laptop + Muse VM already on his
   Tailscale), then a public relay (e.g. Cloudflare Workers + Durable
   Objects) for phone/browser with nothing installed.
