# Execution and data handling

Full Access runs agent tools as the desktop user with host filesystem and
network access. The selected workspace is the working directory. This mode
can open absolute paths and paths outside the workspace. The interactive
agent requests one approval per important action, including writes, terminal
commands, browser actions, and desktop app access. Desktop drafts and their
submission are approved separately. Read Only permits file and Git reads
and desktop inspection with approval.

Tools have size and timeout limits and record actions in the SQLite journal.
Stopping a task cancels its managed processes. Effects already applied to
disk or the network can still be present. Checkpoints record supported
workspace file edits. Treat tool output and attachments as untrusted data.

Provider API keys and GitHub credentials are stored in Secret Service.
`QYROQ_API_KEY` is an explicit override. HTTPS is required for remote provider
endpoints. HTTP is allowed only on loopback. SQLite data and its directory use
0600 and 0700 permissions respectively. Local database contents are stored
without encryption. GitHub Cloud Sync sends selected preferences, chat text,
and provider profiles to the configured private repository.

Temporary browser tasks use a separate Chrome profile. For a signed-in
task, the user selects Chrome or Firefox in Browser Settings. Qyroq connects
over loopback and creates a dedicated tab. The browser manages its
credentials. The action journal omits text entered into the signed-in tab,
text read from it, and navigation URL details beyond the origin.

File steps in scheduled workflows are limited to their workspace. Managed
workflow Git tools and local MCP plugins run in the sandbox. User systemd
timers run with the account that enabled them.
