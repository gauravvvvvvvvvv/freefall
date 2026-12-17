# Freefall Windows — build status, 17 December 2026

## Done and tested in VM
- Fork `gauravvvvvvvvvv/freefall`, branch `feat/windows-parity`
  (commits b1fcbde, 6a8add7; later chunks staged, push awaiting approval).
- Brain targeted tests 430 passed/11 skipped; Windows client 91 passed;
  core 102 passed after drive/draw/display work; MSVC check clean.
- Shell frontend complete: popover, onboarding, settings, history,
  confirmation pill, companion/guide preview, remote console, provider
  picker with fetch-models. Node check + static serve verified.
- Provider layer: 13 routes (Muse planner, ChatGPT login, any API key,
  custom endpoint, local, demo), model fetching, key pinning,
  Credential Manager code, config writer. 14 tests pass.
- Windows client: drive consent flag/env (default refuses), guide draw
  parsing/storage with limits, --display selection.
- Voice design + state machine prototype. 20 tests pass. Brain already
  has STT/local models/Live; Windows gap is mic/shortcut/speaker shell.
- Muse planner agent + relay + console + bridge loop-tested with fakes;
  scopes/audit tested; CORS fixed and tested.
- Laptop: upstream v0.3.0 preview installed, dry-run instant command
  ok=true on real hardware.

## In progress
- Guide overlay renderer (Win32 transparent window, companion).
- Packaging/signing/auto-update/doctor design + prototype.

## Not done, needs real laptop / decisions
- Run planner agent on laptop, Muse drives a real dry-run, then
  background Notepad, guide, drive with consent.
- Tauri shell build on Windows (tray, global shortcut, WASAPI mic,
  SAPI/WinRT TTS, overlay window, Credential Manager round-trip).
- Public relay hosting (browser/phone without Tailscale), pairing
  approval UI, E2E encryption, confirmation routing to Gaurav.
- Signed MSI + auto-update (signing identity decision), app picker UI,
  Private-mode monitor following, Live end-to-end from Windows.
- Full brain test suite (one backtracking test pins VM CPU).
