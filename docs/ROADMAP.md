# Desktop v1 scope

- Native Rust interface using Iced, wgpu, Taffy, cosmic-text, and SVG icons.
- Independently collapsible side panels. The composer keeps attachments, access,
  project, model, and Send on one row.
- English settings for appearance, provider profiles, MCP, LSP, automation,
  plugins, and Cloud Sync.
- Streaming chat, automatic session restore, and journaled agent tools.
- Separate provider profiles and Low, High, or Max reasoning effort in the
  model picker.
- Git status, staged and unstaged diffs, commit history, and per-file checkpoint
  recovery.
- User systemd timers and a journal for file and Git workflows.
- Interactive PTY with scrollback, alternate screen, and a persistent shell.
- Private GitHub repository sync, local MCP plugins, and a minimized Chrome
  window for agent browsing.

Linux amd64 is the validated target. Cross-platform rendering hooks and live
cloud provider accounts require separate validation. The native renderer's
performance is measured separately from older GTK releases.
