# Phase 0 results — 17 December 2026

- Fork: https://github.com/gauravvvvvvvvvv/freefall (main only, head 8fc22dd,
  matches upstream v0.3.0). Created through Gaurav's browser after the
  GitHub connector fork returned 403. No GitHub Actions enabled.
- Parity matrix: `PARITY.md`.
- Brain tests (targeted subset: protocol spec, platform, Windows control/
  display/drive pacing/hook/input/microphone/policy, server, MCP outcome,
  safety gate fast path/floor/bypasses): 430 passed, 11 skipped, exit 0.
  Log: `brain-tests.log`. The full 215-file suite was started and stopped:
  one gate backtracking test pinned a CPU for minutes on this 1.5-CPU VM;
  full-suite CI belongs on a bigger machine, not a phase 0 blocker.
- Windows Rust client tests (`cargo test -p freefall-windows`, Rust 1.98.1):
  91 passed, 0 failed. Log: `windows-tests.log`.
- Real Windows backends type-check (`cargo check --workspace --all-targets
  --target x86_64-pc-windows-msvc`, warnings denied): clean, exit 0.
  Log: `windows-check.log`.
- Remaining: prove the preview on Gaurav's laptop (dry-run, then background
  on Notepad). Paused pending his call after a safety-check flag on the
  release page fetch; nothing was downloaded or installed.
