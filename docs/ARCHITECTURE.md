# Native architecture v0.3

```text
Iced + winit (native window/events)
  ├── Taffy: 220/52 px rail, flexible canvas, 260/0 px inspector
  ├── wgpu: GPU surfaces, glass RGBA, SVG atlas, Markdown/code
  ├── cosmic-text: shaping/font fallback
  ├── ThemeMode + dark-light subscription
  ├── SQLite: saved sessions/profiles/theme/sidebar state
  └── temporary worker + Tokio current-thread
       ├── provider streaming / model discovery
       └── agent JSON loop / planner + reviewer / executor
            ├── native filesystem + host process execution
            ├── Git
            └── Chrome/Chromium CDP
```

Taffy calculates the three-column layout on resize, and Iced places the
widgets in each panel. The transparent window uses custom 36 px decorations,
a 12 px corner radius, and 1 px borders. ThemeTokens follows ThemeMode.

Iced and winit request blur from supported compositors. On X11, Qyroq sets
`_KDE_NET_WM_BLUR_BEHIND_REGION`. The compositor determines whether blur is
available. macOS and Windows have separate platform hooks.

The 30 ms agent timer runs only during active work and delivers streamed
changes in batches. The worker opens its own SQLite connection. Closing the
window cancels active agent work before exit. Qyroq restores the last session
and retains the journal of interrupted actions for review.

Full Access uses the host account for file, terminal, and Git tools.
Chat approvals cover opening and reading the approved application or reading
the same web origin for the current task. Changing state, sending, and posting
remain separate actions. Always Allow This Action remembers an exact app launch,
Telegram search, or browser URL on this device. General Settings can clear
the saved approvals. Read Only checks the tool against its read allowlist.
Desktop tools use AT-SPI to locate controls and act in another application. The selected mode is saved and stays in effect
throughout a run. I/O, step, token, and timeout limits apply. The local ledger
records usage. The desktop uses installed Chrome or Firefox by default.
Telegram search reuses the current desktop session, fills the accessible
search field, and reports matches that Telegram exposes.
The browser selected in Settings is retained across application restarts. Chrome uses CDP, and Firefox
uses WebDriver BiDi. Each run opens a separate tab and requests approval for
its actions. An explicit app launch or standalone URL reaches the local tool
approval flow directly, including in Hybrid mode. A task starting with a
request to open or use Firefox or Chrome routes web actions through the
named browser. After approval, Qyroq can start an installed browser with a dedicated profile under the Qyroq data directory. Sign in manually in that profile once; the browser manages its session and expiry. A running Firefox must have debugging enabled to attach.
When the selected browser is unavailable, the run reports its temporary
profile fallback.

Automation, MCP, local plugins, LSP, and checkpoints are available in the GUI.
Headless workflows follow their sandbox and grant rules. Cloud Sync assigns
portable chat identities and uses revision checks when writing snapshots to a
private GitHub repository.

`native:profiles` stores provider profiles as JSON with stable IDs, endpoints,
and model lists. `native:profile` stores the active ID. Editing preserves
the profile ID. The model menu carries that ID so it can distinguish profiles
with the same model. Profiles with the same provider and endpoint share the
Secret Service credential.

The right inspector contains Review for Git and checkpoints, Terminal for the
Linux PTY, and Open File for UTF-8 text up to 256 KiB.
