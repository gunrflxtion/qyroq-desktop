# Qyroq 0.3.33 verification with Rust 1.100.1

Both packages use the optimized release profile and locked dependencies. Check the downloads against [SHA256SUMS](../dist/SHA256SUMS). The Windows package remains an unsigned preview.

## Linux 0.3.33-11 · Direct chat selection

The release executable matched the binary inside the Debian package. In Xvfb the restored reply supported direct selection of a filename, bold text and multiple lines. The clipboard contained visible text. With no selection, the copy icon preserved the original Markdown.

Five conversational messages, including “Makasih ya”, completed without tool actions. “Makasih ya, buka Telegram” requested task authorization. Image-only chat used a simulated provider. The local Chromium test passed after the startup fix, including drag, scroll, click and history navigation. An isolated desktop fixture verified launch, restart and search. No real message was sent.

Rust workspace tests passed with 152 successes, zero failures and three ignored tests. Formatting and Clippy passed. The offline advisory scan reported ten warnings. The license check failed. The coordinated MCP scenario stopped at the authorization check for mcp.list. No permissions were expanded. Live model tone remains unverified.

Executable SHA-256 `6afde044de77d240230e79ec62d6130d88b7083a4584e298c77451df4dfafaac`.

## Linux 0.3.33-10 · Coordinated tasks

The Linux GUI test ran the executable extracted from linux.zip with a simulated model. It exercised a single startup approval, workspace file creation, a sandboxed terminal check, verification and cancellation. The workspace suite passed 151 tests with no failures and three ignored. Formatting and Clippy passed. Offline audit returned ten warnings. The dependency license check failed. No live provider was tested. Windows is unchanged.

Executable SHA-256 `018ae7d08bd923dbc573f30d1ab45be771726e1449d0185a46a8deb0d3e6591e`.

## Linux 0.3.33-8 · English interface

The extracted Linux executable passed an X11 test with a session named Agent 10 and 23 synthetic messages. Deletion left the center blank. The list stayed empty after restart. New Agent created Agent 1. The executable contains no Indonesian deletion notice. Browser notices, task status and error messages now use English. Existing chat history and input language support are unchanged.

Executable SHA-256 `0e2050605503081007c423edfa919f664a2d7b4842a12f209528b064994d8dac`. Formatting and Clippy passed. Workspace tests passed with 142 successes and three ignored. Offline audit reported ten warnings. The dependency license check failed. Windows is unchanged.

## Linux 0.3.33-7 · Agent numbering

New Agent reuses the lowest available number with a fresh session ID. Deleting the last agent leaves a blank panel without a notification. The packaged X11 test repeated deletion and recreation twice each for Agent 1, Agent 2 and Agent 3. The UI regression test also covered a gap between Agent 1 and Agent 3.

Executable SHA-256 `03d7de5e10e59885fce8d0b9d150bffea6f39a1dcbc845eb5fd99b4be8daa8d6`. Formatting and Clippy passed. Workspace tests passed with 142 successes and three ignored. Offline audit reported ten warnings. The dependency license check failed. Windows is unchanged.

## Linux 0.3.33-6 · BUG-01 correction

Deleting the last agent leaves the list empty across restarts. Click **New Agent** to create another session. The packaged executable passed an X11 test with 23 synthetic messages and one run. After deletion and restart, all three tables were empty. A separate regression test verified draft and attachment cleanup.

The executable SHA-256 is `1ac24682e7c1c7ae2675f3666dcd69493c40568a562ee524f0c7f44c1c83a9ae`. Formatting and Clippy passed. Workspace tests passed with 142 successes and three ignored. Offline audit reported ten warnings. The dependency license check failed. Windows is unchanged.

## Linux 0.3.33-5 · PC report follow-up

The executable extracted from linux.zip matched the release binary. Its SHA-256 is `8025aa2238762985557b5610bb0231d55947b91bf4dfe631b5bd6907a4075b78`. The Windows download is unchanged. The Linux database moves to schema 5. A local upgrade from revision 4 retained synthetic chat history, passed the foreign key check and created a v4 backup. Close Qyroq and restore the matching backup before downgrading.

Formatting and Clippy passed. The workspace passed 142 tests with three ignored (two live SubQ suites and one systemd test). Offline cargo audit returned ten warnings. The cargo deny license check failed.

| Report | Evidence from the Linux test environment |
| --- | --- |
| BUG-01 | The last agent was replaced with a higher ID, an empty history and no retained draft in the UI test. |
| BUG-02–04 | In a simulated provider GUI test, run 2 recorded one denied write. Run 3 received the new task without the old request. The provider deliberately replayed the same write and the runtime rejected it before approval. Neither attempt created the file. Both runs ended in failed state with a final message and 100 input / 20 output fixture tokens each. The guard compares journal arguments and excludes redacted calls and run-local skill IDs. It cannot guarantee detection of every equivalent action. |
| BUG-05–07, 14 | The X search path records its phases and can request the named browser after a private navigation failure. A synthetic DOM test checked valid links, missing results, login and wrong-page states three times. Firefox, the real X account and the PC desktop were unavailable. The local results do not prove end-to-end recovery. |
| BUG-08–09 | A synthetic sparse ZIP of 1,000,000,120 bytes passed directory indexing and a cross-entry search found the marker at byte 1,000,000,000. The application streams reads and returns bounded previews. Expanded content is limited to 1 GiB. The file card test covered new ZIP metadata. Old entries without metadata can only show their type. |
| BUG-10–11 | The packaged app kept a single toolbar row at 1000 × 720. Local Chromium tests passed navigation, click, drag, scroll, bookmark storage, back, forward, reload and URL copy/paste. |
| BUG-12–13 | Intent tests include Indonesian commands prefixed with ok and oke. Restored Markdown passed the GUI check. Tone and refusal accuracy still require live model evaluation. |

T0–T19 were not rerun on the user's PC. The results here are local regression tests only.

## Chat update · 0.3.33-4

The packaged [Linux app](screenshots/chat-linux.png) and [Windows executable under Wine 10](screenshots/chat-windows.png) displayed the same restored Indonesian report with bold folder names and two lists. The previous Windows executable displayed Markdown delimiters on that fixture. Both new screenshots passed OCR checks and visual review. Run `python3 scripts/smoke-chat.py` on Linux with Xvfb, xdotool, Pillow, ImageMagick and Tesseract. The test uses synthetic history without a live provider.

The Linux workspace passed 141 tests with three ignored. Formatting, Linux Clippy and the Linux GUI smoke test passed. Windows was cross-compiled and smoke-tested under Wine only. The earlier Windows suite and live model checks below were not repeated for this revision. Both offline audits returned ten warnings. The license check still fails.

## Previous Linux x86-64 checks

Linux 0.3.33-3 adds mouse input to the private browser. Click, scroll or drag after the agent finishes. Drag events are sent on release. The agent and user cannot operate the page simultaneously. Imported sessions remain external. The chat prompt now favors conversational replies and keeps usage statistics out of the answer.

Formatting and Clippy passed. The workspace passed 140 tests with three ignored, including the systemd timer test. A Chromium test confirmed that a temporary page survives the agent worker exiting.

Two ignored provider suites were run separately against SubQ `subq-savant-1.4` using synthetic data. All nine scenarios passed, including four conversations without tool calls, parallel inventory totals, arithmetic and image reading. These checks preceded the final summary formatting and browser lifetime changes. They do not establish accuracy on other tasks.

The packaged executable passed the GUI smoke test and two consecutive inspector runs with 100 ms between drag events. An earlier zero-delay synthetic drag timed out. Instantaneous gestures remain unverified.

Run `python3 scripts/smoke-inspector.py` after a release build to check the sidebar, local navigation and mouse events. The test uses Xvfb, xdotool, Tesseract, Pillow and Chromium. See [Agent Setting](screenshots/agent-setting.png) and [Browser](screenshots/browser-click.png).

## Previous Windows x86-64 checks

[Settings → Appearance](screenshots/windows-appearance.png) shows the transparency slider in Wine 10. The application reported the OS backdrop enabled. The code requests Mica with an Acrylic fallback. Wine does not verify the visual result under Windows Desktop Window Manager.

Cross-compiled for x86_64-pc-windows-gnu. The release executable rendered a desktop window under Wine 10. The Windows-specific suite passed eight tests. The separate Notepad launch and three attachment tests passed. Windows Calculator was unavailable. Formatting and core Clippy passed. Testing on real Windows 10 and 11 is pending.

The broader integration suite ran 39 tests under Wine. 27 passed and 12 failed. Restricted commands require a Windows sandbox. Other failures involved missing tools, workflow behavior and Windows handles. Keep restricted execution blocked until an isolation backend is verified. Browser, Git, LSP and PDF workflows need testing on actual Windows. The earlier full workspace run also had failures outside the integration suite and was not repeated in full after dependency updates.

### Failing integration tests

- `autonomous_agent_executes_reviewed_tools_and_records_usage`
- `concurrent_workflow_is_locked_and_cancelled_action_requires_review`
- `empty_replies_after_pdf_retry_only_inference`
- `git_status_diff_and_log_work_inside_read_only_sandbox`
- `hybrid_terminal_never_replays_a_cloud_failure_locally`
- `last_step_report_can_be_summarized_but_cannot_grant_an_extra_action`
- `mcp_and_lsp_use_real_framing_and_handshake`
- `memory_scope_workflow_order_and_execution`
- `native_access_modes_enforce_read_only_and_ask_before_edit`
- `report_is_readable_and_does_not_overwrite`
- `sandbox_blocks_external_files_and_network_and_bounds_output`
- `sandbox_cancellation_reaps_the_managed_process_tree`

## Dependency checks

Both lockfiles passed cargo audit with ten warnings each, including unmaintained dependencies and an lru advisory. cargo deny passed advisories, bans and sources. The license check failed under the default configuration. Review dependency licenses before distribution. No license exceptions were added.
