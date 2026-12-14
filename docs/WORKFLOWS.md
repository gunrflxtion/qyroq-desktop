# Workflows, tools, and permissions

The Automation panel saves file and Git steps for a workspace. Review the
steps before saving and enabling a schedule. A workflow can have up to 32
steps. The engine checks that IDs are unique and dependencies exist without
cycles. A failed tool or nonzero exit status stops the remaining steps. One
instance of a workflow runs at a time. Review uncertain actions in the
journal and choose **Mark reviewed** before retrying.

The following JSON examples describe the core workflow format used by the
internal runner. Its sandbox and grants apply to configured tools.

## Deterministic verification

```json
{
  "name": "Check the Rust project",
  "workspace": "/path/to/project",
  "steps": [
    {"id":"status","tool":{"name":"git.status","arguments":{}}},
    {"id":"test","after":["status"],"tool":{"name":"terminal.run","arguments":{"argv":["cargo","test","--offline"]}}}
  ]
}
```

## Agent step

```json
{
  "name": "Fix a Rust function",
  "workspace": "/path/to/project",
  "steps": [{
    "id":"agent",
    "tool":{
      "name":"agent.run",
      "arguments":{
        "goal":"Run the tests. Fix src/lib.rs if needed and run the tests again. Limit changes to that file.",
        "provider":{"provider":"ollama","endpoint":"http://127.0.0.1:11434","model":"YOUR_MODEL","output_limit":1024},
        "options":{
          "max_steps":8,
          "max_tokens":32768,
          "timeout_secs":180,
          "allow_reads":true,
          "grants":{"write_paths":["src/lib.rs"],"commands":[["cargo","test","--offline"]]}
        }
      }
    }
  }]
}
```

Write grants apply to the listed `file.write` and `file.patch` paths.
Command grants match the complete argv. Networking defaults to false. The
runner uses the workflow's workspace and rejects actions outside the grants.
Review the result and journal to verify the outcome reported by the model.

For a cloud model, select its provider, endpoint, and model. Save the API key
in Secret Service and set `budget_microusd`, `input_price_per_million`, and
`output_price_per_million` to confirmed rates. A scheduled run needs access
to the user's keyring. Each `agent.run` step has its own budget.

## Tool reference

- `file.read` takes a relative path, optional zero-based `start_line`, and
  `max_lines` from 1 to 200. `file.search` reports matching line numbers.
  `file.patch` replaces one exact match. Text files can be up to 256 KiB.
- `run.journal` lists action IDs, tools, and states for the current run.
- `checkpoint.restore` takes a backup `action_id`. The workspace and current
  file hash must match.
- `terminal.run` accepts an argv array and optional network access. Use
  workspace-vendored dependencies or approved networking for sandboxed work.
- `mcp.list` and `mcp.call` use the configured executable and arguments.
  `mcp.call` takes a tool name and arguments. The sandbox omits host
  credentials and networking.
- `lsp.symbols` takes an optional query. `lsp.hover` takes path, line, and
  character using zero-based UTF-16 positions. The default language server
  is rust-analyzer. Each operation starts and stops the server.
- `browser.navigate` takes an HTTP(S) URL. `browser.click` takes a selector.
  `browser.type` takes a selector and text. `browser.text` returns page text.
  `browser.screenshot` takes a new PNG path within the workspace. Steps in
  the same workflow can reuse the browser session.
- `memory.search`, `memory.save`, and `memory.delete` are scoped to the
  workspace. Entries are limited to 8,192 bytes, with up to 1,000 per
  workspace and 10 results per search.

## Schedule

Enter a systemd OnCalendar expression such as `*-*-* 08:00:00` and choose
**Enable**. The user timer runs the package's internal workflow entry point
while the user systemd manager is active. Choose **Disable** in Automation
to stop future activations.
