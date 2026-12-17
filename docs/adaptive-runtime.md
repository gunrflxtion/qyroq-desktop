# Adaptive desktop runtime

This Linux preview separates the desktop step budget from the Hybrid execution destination. A direct launcher such as `buka aplikasi Telegram` uses one local operation. A launch confirms that the OS accepted the request or that the app is running. It does not prove a chat was sent.

| Class | Model steps | Token ceiling | Run timeout |
| --- | ---: | ---: | ---: |
| Low | 3 | 150,000 | 5 minutes |
| Medium | 20 | 750,000 | 30 minutes |
| High | 48 | 1,000,000 | 60 minutes |

The classifier uses prompt length, keywords and attachments. Prefix a text task with `/team` to request High. Planner and Reviewer run in parallel on eligible text tasks. Team mode is disabled with images or an active refusal audit. High team runs require a plan. The plan records ordered milestones with observable evidence. A verified PDF can receive a final summary turn with no further tool execution.

## Controls and evidence

- `agent.batch {"paths":["a.txt","b.txt"]}` reads up to four workspace text files concurrently when reads are enabled. Each operation has a journal entry. No shell commands or external mutations are accepted in this batch.
- After a browser click or accessible desktop activation, inspect the result, then use `agent.verify {"expect":"specific receipt"}` on the latest relevant observation. Check the actual destination. A visible text match alone can be stale and does not prove remote delivery.
- Desktop element IDs belong to one snapshot. Changes before dispatch invalidate the old IDs. The coordinator can inspect again twice. Uncertain actions require review. Window title changes during an X11 input sequence can be followed on a new scan of the same process and window. Closing requests WM_DELETE_WINDOW and checks that the window disappears. Unsaved-work prompts are left to the user.
- `desktop.apps` accepts `query` and `offset` for pages of 40 visible desktop launchers. The compatibility parser accepts one strict DSML apps, inspect, read, search or activate invocation. Mixed markup goes back to the model for correction.
- Always Allow applies to the current run. Publication, raw X11 input, screen access and skill saving have separate review. On Resume, inspect the journal. A pending action requires fresh authorization. Duplicate writes and potentially repeated UI actions from interrupted attempts can be blocked. If an effect was uncertain, verify it manually before a new task.
- Use the signed browser option to attach to a compatible browser session. If the browser requires an isolated profile, sign in there manually. Check the profile and account before submitting anything. The local browser test uses a disposable Chromium profile and a loopback test site.

## Optional configuration

Set these environment variables before starting Qyroq. `QYROQ_LOW_MODEL` selects a model ID for Low tasks at the existing provider. Without it the selected model stays in use. For a per-run cost ceiling set all three positive integer values below in micro-USD, using the provider's actual prices.

- `QYROQ_BUDGET_MICROUSD`
- `QYROQ_INPUT_MICROUSD_PER_MILLION`
- `QYROQ_OUTPUT_MICROUSD_PER_MILLION`

The ledger reserves estimated tokens before inference. Provider billing may differ. Without configured rates the desktop limits tokens and time only.

## Regression checks

Run `cargo test --locked --workspace --no-fail-fast` and `cargo clippy --locked -p qyroq-core --lib -- -D warnings`. For local simulated desktop tests set `QYROQ_BINARY` to the absolute path of a built binary and `WGPU_BACKEND=gl`. Run the following scripts with Python 3 and Xvfb, GTK, AT-SPI, xdotool, ImageMagick and Tesseract installed.

- `scripts/smoke-desktop-app.py` tests DSML, approval boundaries, a renamed button, verification and graceful close.
- `scripts/smoke-window-vision.py` tests OCR and a changing window title.
- `scripts/smoke-resume-guard.py` kills the test process at a pending action and resumes with fresh approval.
- `scripts/smoke-progress.py` tests provider recovery and PDF creation. Set `QYROQ_TEST_REPEAT=1` to exercise duplicate command suppression.
