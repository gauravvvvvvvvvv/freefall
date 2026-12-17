# Freefall Windows shell

Tauri 2 shell around the existing Rust client core. One frontend serves
the desktop popover and the browser remote console. To build on Windows:

    npm install
    npm run tauri dev

Frontend (`index.html`, `src/main.js`, `src/style.css`, vanilla JS, no CDN),
Live-first like the macOS app (open-source Skydive alternative): the Live
tab is the primary surface - big Live toggle, listening/thinking/acting/
speaking indicators, companion state, live transcript/activity feed,
interrupt (barge-in) and stop, session timer and estimated cost, Live
provider picker (Gemini Live / OpenAI Realtime / Qwen Omni with any-key
model fetch, Muse as delegate planner note). Task mode is the secondary
tab: ask popover with mode picker (dry-run/background/drive/guide, Drive behind
consent + a Settings allow toggle), whole-screen/Private scope, push-to-talk
(browser speech prototype), companion overlay states + Guide ink preview,
confirmation pill, onboarding (disclosure, provider-agnostic model pick,
permissions, dry-run first), Settings (model, voice, safety, privacy,
shortcuts), History, Doctor/readiness, and the Remote console (pairing
code, live frame, task send/stop, planner inbox with command-line reply).

Model selection is provider-agnostic, nothing assumed: Muse as planner
(no key, default), Demo, ChatGPT plan via official Codex browser login,
API keys for OpenAI / Anthropic / Gemini / DeepSeek / OpenRouter / custom
OpenAI-compatible base URL, and local Ollama / LM Studio / vLLM. Fetch
models lists that provider's models with vision/tools/context badges and
search. Keys are never persisted in the browser; the shell stores them in
Windows Credential Manager and hands them only to the brain it starts.

Wired to `relay-prototype/muse_agent.py`: `GET /muse/status`,
`POST /muse/task`, `POST /muse/stop`, `GET /muse/next`,
`POST /muse/reply`, with graceful offline state. Settings/history persist
in localStorage for the prototype.

Stub / shell-side still: pairing-code validation and session approval UI
(agent terminal approves today), confirmation requests from the brain
(pill UI exists, no agent endpoint yet), Credential Manager, agent live endpoint + WASAPI mic streaming/playback with barge-in,
global push-to-talk, spoken replies, transparent overlay window,
tray icon, auto-update, start-at-login, settings sync to brain config.
Note: muse_agent.py sends no CORS headers, so a browser page on another
origin cannot read its responses until the agent adds them (the Tauri
shell and same-origin serving are unaffected).
