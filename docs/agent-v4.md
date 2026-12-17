# Qyroq v4 integration preview

Run a desktop chat with a vision-capable provider and team mode enabled. A useful local acceptance task is to compare two workspace notes, draft a short summary, create a new PDF, and verify its contents. For external messages specify the destination, request draft-only preparation and review each submission independently.

## Execution boundaries

- Interactive runs can register one ordered plan via `agent.plan`. The coordinator requests normal tools for each milestone. The application rejects premature success while registered checks remain. Plans are optional, scoped to one run, and logged in SQLite. A restarted run must reconstruct its plan from the journal.
- Planner and Reviewer run in parallel. Each can select one extra workspace text file per round when reading is enabled. A file is limited to 256 KiB and the excerpt to 4096 characters. Give either worker a specialty with `planner_role` or `reviewer_role` in `agent.delegate`. Browser, desktop, coding, communication, research, recovery and verification are assignments for these two workers. The coordinator owns mutations and UI access. Team mode can send excerpts to the configured provider.
- `desktop.scan` uses X11, ImageMagick, Tesseract and xdotool. With `vision:true` it requests approval to send one entire window PNG, up to 4 MiB, with the next executor turn. Avoid private windows. Model transport retries can retransmit the image. With `expect` it checks a visible phrase, retrying with a different OCR layout. A match can be pre-existing text. Use a specific receipt or post URL to verify an external action.
- `report.pdf` accepts plain text up to 32 KiB, uses isolated system Python with ReportLab and DejaVu Sans, and creates a new workspace PDF up to 256 KiB. It checks the saved bytes and records a checkpoint. Review sources and dates separately.
- Scheduled systemd jobs use CPU weight 50, a soft memory threshold of 75% and a 512-task limit when supported. Re-enable existing timers to regenerate units. The file watcher uses `qyroq --watch-workflow ID RELATIVE_FILE` with a previously approved workflow. Incoming chat integration requires a separate connector.
- The current input backend targets X11. No Wayland RemoteDesktop portal or automatic Telegram attachment delivery is included.

Example plan arguments

```json
{"steps":[
  {"role":"research","tool":"file.read","target":"sources.txt","expect":"2026-12-16"},
  {"role":"coding","tool":"report.pdf","target":"report.pdf"},
  {"role":"browser","tool":"browser.type","target":"[data-testid=tweetTextarea_0]"}
]}
```

## Reproduction

Install python3-reportlab, fonts-dejavu-core and poppler-utils for PDF checks. The GUI fixture needs Xvfb, D-Bus, GTK 3, AT-SPI, Python GI and Pillow plus the X11 tools above.

```sh
source scripts/env.sh
cargo test --locked --workspace --no-fail-fast
cargo build --locked -p qyroq-desktop
WGPU_BACKEND=gl QYROQ_SMOKE_OUTPUT=/tmp/qyroq-proof python3 scripts/smoke-window-vision.py
```

The GUI test runs a scripted loopback model, simulated approvals and a GTK inbox. It checks PNG delivery, an early success attempt, exactly one local send, and a verified OCR phrase. [Inbox](tests/v4/inbox.png) · [Draft](tests/v4/visual-draft.png) · [Result](tests/v4/visual-sent.png)
