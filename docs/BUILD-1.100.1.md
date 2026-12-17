# Qyroq 0.3.33 verification with Rust 1.100.1

Both packages use the optimized release profile and locked dependencies. Check the downloads against [SHA256SUMS](../dist/SHA256SUMS). The Windows package remains an unsigned preview.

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
