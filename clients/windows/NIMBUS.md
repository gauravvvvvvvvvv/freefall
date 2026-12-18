# Nimbus for Windows | 18 December 2026

This is an unsigned portable preview. Extract the whole Windows ZIP and open Nimbus.exe. Keep the agent, brain and bin folders beside it. The existing Freefall configuration and profile are shared. The shell writes the selected planner, local decider and base URL at startup. Back up custom provider settings before using this preview.

## Pairing

Open Muse in the main window. Give only Muse the fresh code and the matching Muse.pyz. The archive runs on an existing Python 3.11+ interpreter without pip. It includes the WebSocket client. The older console cannot authenticate this protocol.

On the Muse VM, run these in order, substituting the displayed code. Keep the saved session file private. Only the owner should answer the Windows approval pill.

    python3 Muse.pyz approve CODE
    python3 Muse.pyz interactive

The interactive process reads one command per line. Start with `task dry-run describe the visible window`. Read the planner_request JSON, including the frame, and send `reply REQUEST_ID done "Description"`. Separate multiple planner lines with a literal backslash-n. Use status, stop or quit as needed. Quitting the console preserves the timed grant. Revoke in the app to end it.

Default requested scopes are dry-run, guide, observe and planner. To request Drive, pair again with an explicit --scopes dry-run,guide,observe,planner,drive after the code. The owner must confirm Drive locally per task. Never put a token or session file in chat. The relay processes token issuance and metadata. The pairing code derives separate relay and channel secrets. The channel protects task, frame, status and planner payloads. Whoever has the code can present as Muse. This is pairing, not Meta identity verification. The pure Python fallback for the VM has no constant-time guarantee.

## Evidence and limits

Verified the laptop app reached the deployed WSS relay, reported waiting_for_muse with a code, and showed Ready and Muse in Windows accessibility. A local relay test used a fake task, automatic local test approval and a synthetic planner request. It exercised wrong and consumed codes, reconnect, encrypted planner replies, Drive denial and revocation. A separate test ran the bundled brain and Windows --fake backend on a 1280x800 fixture with no model key. Neither test involved the actual Meta assistant.

Still pending are real Muse approval, screen-based remote dry-run, hands-on Guide and Drive checks, confirmation and double-Esc tests on hardware, deployment hardening, and independent security review. Live voice, interruption, local speech, visual parity, signed installation, updates and Android remain incomplete. The Remote pane still has legacy console controls. Use the main Muse button for pairing. No remote microphone command is exposed.

## Developer build

Use a clean Windows x64 checkout, Python 3.11, Rust MSVC and Node. From clients/windows run the following locally.

    cargo build --release
    python -m pip install --target brainlib ../..
    python -m pip install --target remote/vendor websockets==15.0.1
    Copy-Item remote/vendor/* shell/src-tauri/agent/vendor -Recurse -Force
    Set-Location shell
    npm ci
    npm run build
    Set-Location src-tauri
    cargo build --release --features tauri/custom-protocol
    Set-Location ../..
    python assemble.py
    python fixture_test.py
    python archive.py

Run remote/test_signin.py with websockets 15.0.1 available to the test interpreter. Build outputs and credentials are not source artifacts.
