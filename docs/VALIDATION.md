# Native validation for v0.3.3

Recorded December 13, 2026 on Linux Mint 22.3 amd64, an NVIDIA GTX 750 Ti,
driver 580.196.07, and the wgpu Vulkan backend. This report documents an
earlier release and its benchmark results.

## Core and GUI

- **PASS** `cargo check --locked --workspace`
- **PASS** `cargo clippy --locked --workspace --all-targets -- -D warnings`
- **PASS** `cargo test --locked --workspace`. 33 tests passed and one legacy
  systemd test was ignored. Tests covered reasoning parameters on supported
  providers, Ask and Read Only enforcement, and profile isolation across edits
  and restart.
- **PASS** `python3 scripts/smoke-gui.py`. Covered settings, model discovery and
  saving, themes, the model menu with Max reasoning effort, reasoning settings
  in HTTP requests to a test server, provider switching, Full Access, four panel
  states, session restoration, and cancellation. Keys stayed out of SQLite.
  The core suite covered browser, Git, MCP, LSP, and legacy isolation.
- **PASS** `python3 scripts/smoke-controls.py`. Covered saved access choices,
  read-only enforcement, the Ask approval dialog, Review, shell commands, and
  Open File through the native portal. It also checked API-key field width,
  creating and editing three provider profiles, and restoring the selected
  endpoint after restart.

Provider API requests went to a local test server. Live cloud accounts,
Secret Service keyrings, and platform hooks outside Linux were outside the
scope of this revision's validation.

## Compact toolbar

At 1280×840, the rendered Full Access control measured 90×24 px. The project
and model controls both measured 110×24 px, with a flexible gap between
them. `scripts/composer_geometry.py` also checks the focused layout.

## Screenshots

The seven reference images are `output/native-state-1.png` through
`output/native-state-4.png`, `output/native-general.png`,
`output/native-appearance.png`, and `output/native-providers.png`.
Additional images include `native-chat.png`, `native-agent.png`, and
`native-light.png`.

Xvfb has no compositor. Qyroq requests native blur through winit and the KDE
property on X11. Whether the blur appears depends on the running compositor.

## Performance

These results came from v0.3.0 before the v0.3.2 layout change.
`python3 scripts/benchmark.py --runs 10 --idle-seconds 60` ran with a warm
cache, a 1280×900 Xvfb display, and a 1280×840 window. No model or tool was
active. Other desktop applications ran on the test machine. The startup
marker records the first frame. Cold-cache startup and input readiness were
outside the scope of this measurement. MB represents 1,000,000 bytes.

| Metric | Observed | Target | Result |
| --- | ---: | ---: | --- |
| Installer | About 5.6 MB | ≤15 MB | PASS |
| Median startup | 203.097 ms | <500 ms | PASS |
| Maximum startup, 10 samples | 221.194 ms | <500 ms | PASS |
| Maximum launch to observed marker | 249.411 ms | <500 ms | PASS |
| Idle CPU, one core over 60 seconds | 0.1333% | <0.5% | PASS |
| Idle PSS | 176.081 MB | ≤50 MB | FAIL |
| Idle RSS | 205.406 MB | ≤50 MB | FAIL |

PSS apportions shared pages. RSS counts all resident pages. These
measurements include renderer and driver allocations in process memory.
VRAM was not measured separately. Historical GTK results are in
`output/benchmark-gtk-v0.2.json`. The installer and its SHA-256 checksum are
in `dist`.
