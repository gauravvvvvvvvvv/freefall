# Freefall Windows voice layer design

Parity target: macOS Freefall voice. Hold the talk shortcut (Ctrl+Space on
Mac), speak a task, release; optional spoken replies (off by default,
on-device, no key); optional Live voice mode (always-on mic + screen to a
realtime model, spoken replies opt-in). This design adds only the Windows
client/shell pieces. The brain already does the hard parts; do not rebuild
them.

## What the brain already supports (verified in upstream source)

- STT specs (`src/freefall/audio/stt.py`, config `stt`, `--stt`,
  `FREEFALL_STT`): `openai:<model>` (default `gpt-4o-mini-transcribe`),
  `groq:<model>`, `gemini:<model>`, `deepseek:asr`,
  `openai-compatible:<model>` (key optional), `whisper-local[:<model>]`
  (loopback-only whisper.cpp/faster-whisper server at 127.0.0.1:8178,
  audio never leaves), `off` (refuses every utterance), `fake:<text>`.
  `stt_language` ISO 639-1 hint. Missing-key detection before recording
  (`missing_key`), so the shell can warn before the user speaks.
- Local models (`src/freefall/audio/local_speech.py`, ONNX Runtime CPU via
  onnx-asr, needs `local-stt` extra, Python 3.12/3.13): `parakeet:v3`
  (default, ~670 MB), `canary:180m-flash` (~582 MB, en/de/es/fr),
  `whisper:small` (~250 MB), `whisper:turbo` (~1.09 GB). Pinned revision,
  per-file SHA-256 + size, install via `freefall speech-model install
  <spec>` or Settings > Voice, models under `~/.freefall/models` on
  Windows (or `FREEFALL_MODELS_DIR`). Nothing installs packages at
  runtime; only model files download, each hash-checked.
- Voice pipeline (`audio/voice.py`, `audio/vad.py`, `audio/early.py`):
  energy VAD with adaptive noise floor, 90 ms start, 500 ms hangover,
  noise-escape, 20 s max utterance; partial transcripts; early
  transcription during the pause before release (`stt_early=auto`);
  addressed/stop-word handling; clean transcript, noise tags dropped.
- Live (`src/freefall/live/`): realtime backends (Gemini Live, OpenAI
  realtime, Qwen omni), mic audio + screen frames in, transcripts, agent
  audio, tool calls, barge-in out. `live.start {provider?, speak?}`;
  spoken replies opt-in only (`speak: true`), transcripts always arrive.
  Refused when voice is local-only (`voice_local` in `session.created`).
- Protocol v1 already carries voice: binary channel 2 `audio_in`
  (PCM16 24 kHz mono, client to brain), channel 3 `voice_out` (PCM16
  24 kHz mono, brain to client), `input.audio.end`, `input.text.append`
  (with `spoken: true` for on-device fallback transcripts),
  `live.start/stop`, `live.state/transcript/activity`, capabilities
  `live`, `voice.out`. Error `speech_fallback: true` tells the app to
  transcribe on device and resend as spoken text.
- Windows today: headless client, no mic, no shortcut, no speaker. The
  brain it starts runs `serve --only-named-hosted`: hosted STT only when
  the user named one (`stt` config / `FREEFALL_STT` / `--stt`), otherwise
  push-to-talk is off and the brain prints a `note:` saying so, even with
  a planner key set. Every run prints hosted services from
  `session.created` (planner, decider, STT company named unless local).

## Windows pieces to build (shell, Rust/Tauri)

### 1. Global talk shortcut
- Default Ctrl+Space to match Mac, but Windows reserves/conflicts:
  Ctrl+Space toggles IME in some layouts, and many editors bind it.
  Default to Ctrl+Shift+Space when more than one keyboard layout/IME is
  installed (same rule Mac uses), else Ctrl+Space. User-remappable in
  Settings > Shortcuts; stored in shell config, shown in onboarding and
  under the popover ask field.
- Register with `RegisterHotKey` for press; release detection needs the
  existing `WH_KEYBOARD_LL` hook thread (already in the client for
  Esc-twice/takeover, never swallowing input). Hold = listening, release
  = end of utterance (`input.audio.end`). Esc or pressing the shortcut
  again while speaking stops TTS at once (Mac parity).
- Elevated-window caveat is the same as Esc-twice: hooks do not see input
  meant for an admin window from a non-elevated process. Say so in
  onboarding/doctor, do not elevate the shell.

### 2. Mic capture (WASAPI)
- WASAPI shared-mode capture (`IAudioClient`, event-driven) on the
  default communications device; device picker in Settings > Voice,
  follow-default option, hot-swap on `IMMNotificationClient` change.
- Capture opens only while the shortcut is held (push-to-talk) or while
  Live is explicitly on. No always-on buffering, no wake word. Windows
  mic privacy: respect the system toggle; if access is denied
  (`E_ACCESSDENIED` / privacy setting off), show the exact Settings path
  (Privacy & security > Microphone) like Mac readiness cards.
- Format: convert device mix format to mono PCM16; stream 24 kHz to the
  brain on protocol channel 2 (brain resamples to 16 kHz for local
  models / Whisper). 20 ms frames, ring buffer capped at max utterance
  (20 s push-to-talk; Live streams continuously). Mute/level meter in
  the overlay pill while listening; clipping indicator.
- Echo handling: while TTS/Live voice plays, duck or gate capture
  (barge-in in Live is brain-side; push-to-talk cannot overlap speaking
  because the shortcut press stops speech first). WASAPI AEC via
  `IAudioEffectsManager` where available, optional, never required.

### 3. VAD / endpointing
- Push-to-talk: the hold is the endpoint. Still run the brain VAD for
  partials/early transcription; release sends `input.audio.end` and the
  final transcript becomes the task. Too-short/empty clip (<300 ms or
  no voiced frames) cancels silently with a pill hint, no task sent.
- Live: brain VAD + provider turn detection; shell only streams and
  renders `live.activity` (listening/thinking/speaking) and transcripts.
- Prototype `voice.py` mirrors the endpoint rules (energy gate, hangover)
  for tests; production uses brain `audio/vad.py` unchanged.

### 4. STT choices in Settings > Voice
Same spec list as brain, presented plainly:
- On this computer (no key, audio stays): Parakeet v3 (recommended),
  Canary 180M Flash, Whisper Small, Whisper Turbo; or a loopback
  whisper.cpp/faster-whisper server (`whisper-local`).
- Any API key / any provider: OpenAI, Groq, Gemini, DeepSeek ASR, or any
  OpenAI-compatible transcription endpoint (base URL + optional key).
  Keys go to Windows Credential Manager, never config files or chat.
- Browser-login providers: where a provider offers an official sign-in
  flow for its API, shell opens it and stores the resulting token in
  Credential Manager; no cookie scraping, no unofficial session reuse.
- Muse as planner does not transcribe: if no STT is named, push-to-talk
  stays off with the brain's note, typed tasks still work. If Muse
  later offers transcription, it plugs in as another named spec.
- Off. Selecting a hosted STT is the naming that satisfies
  `--only-named-hosted`; shell writes `stt` to brain config and restarts
  or reconfigures the brain, then re-reads `session.created` disclosure.

### 5. Local model download / verify
- Reuse brain `local_speech.install`: pinned revision, per-file size +
  SHA-256, temp file then atomic rename, resumable progress in Settings,
  cancel, delete, disk-space precheck (sizes above), verify-on-install
  only (installed check is size-only, hashes checked at write).
- Windows packaging must ship the `local-stt` extra in the bundled brain
  (onnx-asr, onnxruntime, numpy wheels for the bundled Python 3.13),
  hashed like the Mac brain lockfile; without it `problem()` reports
  NO_RUNTIME and local STT cannot work. CPU-only, 4 threads; note the
  Parakeet int8 encoder caveat on CPUs without VNNI (Canary mix exists
  for that reason).
- Optional whisper.cpp sidecar is not needed if ONNX models ship;
  `whisper-local` remains for users who already run a server.

### 6. Spoken replies (TTS)
- Off by default (Mac parity). Settings > Voice > Speak replies.
- Default engine on-device, no key, no network: Windows SAPI 5
  (`ISpVoice`) and WinRT `SpeechSynthesizer` natural voices where
  installed; voice/rate picker from installed voices, per-language match
  to `stt_language`/reply language. Speak `say`/`done` text as it
  arrives, sentence-chunked, queue with interrupt (shortcut press, Esc,
  new task, or stop word clears the queue immediately).
- Optional provider TTS (e.g. OpenAI voice, Mac parity) only when the
  user names it and a key exists; disclosed like STT. Live voice audio
  arrives on protocol channel 3 and plays through WASAPI render;
  shell advertises `voice.out` only when a render device works.
- Never speak password-field content or confirmation details beyond what
  the pill shows; confirmations still need explicit user action.

### 7. Live mode UI states
Toggle in popover/tray, explicit start, persistent on-screen indicator
while on (mic + screen streaming), one-click stop, auto-stop on lock/
sleep/session end. States rendered from `live.state/activity/transcript`:
off, connecting, listening, user speaking, thinking/acting, agent
speaking (only if speak opt-in), paused (stop word heard, voice muted
until user speaks again, brain-side), error (provider/key/network, with
fallback offer to push-to-talk), refused (voice local-only). Show live
transcripts both ways, usage/cost when brain reports it, provider named
in disclosure before start. Live is never on by default and never
resumes itself after restart.

### 8. Privacy and disclosure
- Mic open only while shortcut held, or while Live explicitly on with
  visible indicator. No recording stored; audio buffers wiped after
  transcript. No telemetry.
- Before first voice use, disclosure names exactly where audio goes:
  on-device model name, loopback server, or hosted company + model;
  same for TTS and Live provider. Re-disclose when the choice changes.
  This mirrors `session.created` hosted-services printing; shell shows
  it in onboarding, Settings > Voice, and the session pill.
- `stt = "off"` and local-only choices must keep audio on the machine
  even if planner keys exist (`--only-named-hosted` already enforces
  the hosted side; shell must not name a hosted STT silently).
- Remote/Muse sessions: voice follows the same scopes; a remote console
  cannot open the laptop mic. Push-to-talk is local-user only.

## Prototype in this folder
`voice.py` (stdlib only): state machine
idle/listening/transcribing/thinking/speaking/paused/error (+live
variants), shortcut parsing/validation, energy endpointing, transcript
cleaning + task handoff interface (callback/`TaskRequest`), stop-word
handling, TTS queue with interrupt and sentence chunking, STT spec
validation against brain specs, disclosure text builder, local model
catalog with sizes. `test_voice.py` covers transitions, invalid
shortcuts/specs, endpointing, queue interrupt, handoff, disclosure.
It does not capture audio or call providers; WASAPI/SAPI are shell work.

## Gaps / not done
- No WASAPI capture/render, RegisterHotKey/hook wiring, SAPI/WinRT TTS,
  or Tauri UI in this prototype; needs the Windows shell build and a
  real laptop test (mic permission, device swap, IME shortcut conflict).
- Bundled-brain `local-stt` extra packaging for Windows MSI not done;
  model download UI not built (brain install function exists).
- Provider/browser-login STT and TTS flows depend on the provider layer;
  only spec validation + disclosure are prototyped.
- Live rendering of transcripts/activity and channel-3 playback unbuilt;
  brain Live backends exist and are untested from Windows.
