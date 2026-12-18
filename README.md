# Qyroq Desktop

## Downloads

[linux.zip](dist/linux.zip) · [window.zip](dist/window.zip) · [SHA-256](dist/SHA256SUMS) ·
[Build and test report](docs/BUILD-1.100.1.md)

Select **Download raw file**. For Debian or Ubuntu x64, extract linux.zip and install the included .deb package. Close Qyroq before upgrading to 0.3.33-11, then launch it again.

Assistant replies open with formatted headings, bold text, lists and code, including in saved conversations. Drag across the formatted reply and press Ctrl+C to copy visible text. With no selection, the copy icon copies the full original Markdown.

## Windows 10 and 11 x64 · Preview

[Full English guide](docs/WINDOWS.md) · [Windows source](https://github.com/gunrflxtion/qyroq-desktop/tree/windows-source-0.3.33-4)

Select **Download raw file**, extract the ZIP and open **qyroq.exe**. This unsigned preview was tested under Wine 10. Testing on actual Windows 10 and 11 machines is still pending.

## Linux edition

Qyroq is a native AI agent desktop application for Linux amd64. Its interface
uses Rust, Iced, wgpu, cosmic-text shaping, Taffy layout, and SVG icons.

## Run

```bash
./scripts/build.sh
./scripts/run.sh
```

## Settings

- **General** displays the application language, English.
- **Appearance** offers System, Light, Dark, and Window Transparency.
- **Providers** saves multiple profiles, including profiles of the same type
  with different endpoints. Choose a provider, enter its API key and Base URL,
  select or type a model, then save. **Test Connection** lists models without
  generating a reply. Qyroq supports OpenAI, Anthropic, Gemini,
  OpenAI-compatible endpoints, and Ollama. Keys are stored per provider
  and endpoint in Secret Service. `QYROQ_API_KEY` can override the stored key.
  Older provider settings migrate automatically.
- **MCP** connects a local stdio server. Enter the executable and its arguments
  as a JSON array. **Test Connection** lists its tools. For example, use
  `python3` with `["./mcp_server.py"]` in the workspace. The server runs in
  Bubblewrap with networking disabled.
- **LSP** connects a local stdio language server. For Rust, use `rust-analyzer`
  with `[]`. Qyroq can request hover information, definitions, completions,
  workspace symbols, and diagnostics when supported by the server.
- **Automation** saves workflows with file and Git steps for one workspace.
  Choose **Run now** to test, or enter a calendar such as `Mon..Fri 09:00` and
  choose **Enable**. The user systemd timer can run with the window closed.
  Calendars use the system time zone unless they specify another. Choose
  **Refresh** to see the latest result and **Disable** before editing a scheduled
  workflow.
- **Plugins** registers named local MCP plugins. For example,
  `[{"name":"notes","argv":["python3","./notes_mcp.py"],"enabled":true}]`.
- **Cloud Sync** shares a GitHub token with Semi-Hybrid. Choose
  **Connect GitHub**, enter a private `owner/repository` with Contents read and
  write access, then choose **Sync now**. Use the same repository on the second
  computer. Sync includes desktop preferences, chat text, and provider
  profiles. API keys and tokens remain in local credential storage. The
  snapshot limit is 750 KiB. **Pull & merge** combines compatible data and
  stops if the same chat has diverged.

The Settings icon uses the supplied [Icons8 asset](https://icons8.com).

## Linux workspace tabs

Expand the right sidebar using the panel icon in the upper-right corner. Select an agent and choose a tool. Review, Terminal, Open File, Agent Setting and Browser open above the composer. Use Chat to return to the conversation.

- **Agent Setting** opens the selected agent’s Skills, Memory, Soul, Identity, User and Agents files.
- **Browser** opens the central preview. Enter a URL and press Enter. Use the navigation buttons to go back, forward or reload. In a private session, click, drag or scroll over the page. Dragging applies on release. Wait for an agent to finish before interacting with its temporary page. Imported sessions stay in the external browser.
- **Settings → Browser** controls the session for the selected agent. Use **Private session** for temporary browsing, **Qyroq profile** for persistent sign-in, or **Current tab** to read a page explicitly shared with the [Qyroq Tab extension](browser-extension/README.md).

Pages read by an agent may be sent to the configured model provider. Only share content you are authorized to disclose.

## Desktop tasks

Name the app and task in chat. The agent can discover installed launchers
and control accessible windows through Linux AT-SPI. Telegram and Discord
are recognized by name when installed. The agent can inspect the selected
app, read visible text, activate controls, and enter text. A messaging client
can submit an approved draft through an accessible Send button or Enter on
the verified focused input. Apps that hide their interface from AT-SPI need
accessibility support enabled before their controls can be used.

On Linux, coordinated tasks use a single model for planning, specialized work, recovery and verification. The coordinator schedules steps within time, token and cost budgets. There is no fixed 32-step cutoff for these tasks.

Review the task, workspace and permitted action classes before selecting **Allow for This Task**. Declining stops the task before the model runs. Chat-only requests and shared tabs skip this dialog. Routine actions are covered for the run. Each listed consequential class is limited to three actions. Actions beyond these grants are blocked without further prompts. Missing evidence results in an unverified outcome.

## Workspace

The left rail contains New Agent, Agents, and Settings. It can collapse
from 220 px to 52 px. The 260 px right inspector can be hidden and contains
Review, Terminal, and Open File. Qyroq restores the last session automatically.

The composer toolbar contains attachments, access, project, model, and Send.
Full Access is 90×24 px, project and model are 110×24 px, and Send is 44×24 px.
The controls shrink together on narrow windows. The model menu opens upward and
combines saved provider profiles with Low, High, and Max reasoning effort.
Choosing a model also selects its provider and endpoint.

For coordinated tasks, **Full Access** and **Ask Before Edit** use the initial task grant. Local agent commands require Bubblewrap. **Read Only** permits file
reads and Git status, diff, or log. The executor enforces the selected mode.
Full Access is the default. **Stop** cancels the managed task or process.

**Review** shows Git status, unstaged and staged changes, and commit history.
**Checkpoints & Recovery** records prior content for workspace changes made
through the agent's file tools. Restore checks for subsequent edits. Shell
changes and files outside the workspace are outside checkpoint coverage.

**Terminal** opens an interactive Linux PTY using Alacritty emulation. The shell
keeps running when you switch panels. Use `exit` to close it and **New shell**
to start in the selected workspace. Select text with the mouse, then use the
context menu or `Ctrl+Shift+C` and `Ctrl+Shift+V` to copy or paste.
**Open File** uses a native dialog and opens UTF-8 text up to 256 KiB.

Reasoning Effort uses `reasoning_effort` for OpenAI-compatible endpoints and
SubQ, `thinking` and `output_config` for Claude, `thinkingConfig` for Gemini,
and `think` for Ollama GPT-OSS. The controls are disabled for models known to
lack support. Max selects the highest available level. Low, High, and Max use
output limits of 2,048, 4,096, and 8,192 tokens, step limits of 4, 12, and 32, and
timeouts of 120, 600, and 1,800 seconds respectively.
[OpenAI](https://developers.openai.com/api/docs/guides/reasoning)
[Claude](https://platform.claude.com/docs/en/build-with-claude/effort)
[Gemini](https://aistudio.google.com/docs/thinking)
[SubQ](https://docs.subq.ai/endpoints/chat-completions-api/)

The agent can list, read, search, write, and patch files, run terminal commands,
inspect Git, and control Chrome or Chromium through CDP. The desktop browser
runs headlessly in a temporary profile. Chat renders Markdown and code
natively. Reasoning appears when the provider sends a `<think>` block.
Open Review to inspect workspace changes.

The paperclip accepts UTF-8 text and PNG, JPEG, or WebP images. Use a
vision-capable model for images. A message accepts up to eight attachments,
including up to four images totaling 4 MiB. Text attachments are limited to
16 KiB per file and 32 KiB across the message and its text attachments.
History records image filenames. Image bytes are sent on the turn that
attaches them.

File tools handle regular files up to 256 KiB. Managed terminal and Git tools
cap output at 64 KiB. Local terminal tool commands time out after 30 seconds.
Long chats retain full history and send the latest context on each request.
Provider rate and quota limits still apply.

## Hybrid

Enable Hybrid in the composer and choose GitHub Codespaces or Google Cloud
Shell. Medium and high workload tasks route terminal commands to the cloud.
Codespaces uses the selected repository checkout. File and Git tools use the
local workspace. Unpushed local changes remain local.

Codespaces uses GitHub CLI credentials or a token in Secret Service, plus a
dedicated SSH key. The connection starts with the first cloud command. Newly
created Codespaces use a five-minute idle timeout.

Google Cloud Shell requires a desktop OAuth client. To route high workloads to
Cloud Run, set `QYROQ_CLOUD_RUN_JOB=projects/PROJECT/locations/REGION/jobs/JOB`.
The existing job must run one container that forwards its arguments as argv
and can access the project in its image or volume. The OAuth account needs
`run.jobs.runWithOverrides` and access to Cloud Run operations and Cloud
Logging. Qyroq requests one task with a 120-second timeout. Without a configured
job, short high workload commands use Cloud Shell.

## Rendering and packaging

Linux tries Vulkan first and falls back to OpenGL if graphics initialization
fails. Set `WGPU_BACKEND` to select a backend explicitly. Native blur depends on
the compositor. Qyroq requests blur through winit on Wayland and macOS, the KDE
blur property on X11, and Mica or Acrylic on Windows. Linux is the tested
target. The macOS and Windows hooks have yet to be validated.

The repository pins Rust 1.100.1 through rustup. Build with this toolchain, Vulkan or OpenGL drivers, and SQLite 3.45 or
later. The Debian package targets Ubuntu 24.04 and Mint 22 amd64 with glibc 2.39
or later. A local SDK can supply SQLite development files.

```bash
source scripts/env.sh
cargo check --locked --workspace
cargo test --locked --workspace
./scripts/package-deb.sh
python3 scripts/smoke-gui.py
./scripts/test-deb.sh
```

Data lives in `$XDG_DATA_HOME/qyroq` or `~/.local/share/qyroq`. Existing
databases and history migrate forward, with backups before schema 1 or 2
migrations. The package and SHA-256 checksum are in `dist`. Native renderer
measurements are documented in [Validation](docs/VALIDATION.md).

The internal `--run-workflow` entry point supports older data and timer units.
Workflow runners use workspace boundaries and sandboxed tools. Desktop memory
management and a public CLI are planned.

[Architecture](docs/ARCHITECTURE.md) · [Security](docs/SECURITY.md) ·
[Roadmap](docs/ROADMAP.md) · [Workflows](docs/WORKFLOWS.md)
