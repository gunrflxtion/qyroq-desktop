# Qyroq Desktop for Windows

**x64 preview · Windows 10 22H2 and Windows 11**
Qyroq combines AI chat, local project tools, browser sessions and task automation. Run the Windows executable directly. No Linux subsystem, virtual machine, Rust installation or external terminal is required to start the app.

[Download window.zip](https://github.com/gunrflxtion/qyroq-desktop/blob/main/dist/window.zip) · [ZIP checksum](https://github.com/gunrflxtion/qyroq-desktop/blob/main/dist/SHA256SUMS) · [Windows source](https://github.com/gunrflxtion/qyroq-desktop/tree/windows-source-0.3.33-4)

Assistant replies open with formatted headings, bold text, lists and code, including in saved conversations. Choose **Select text** to select exact Markdown, then **Preview** to return. The copy icon copies the full reply in preview mode.

This preview is unsigned. It was tested under Wine 10 on Linux. Compatibility with actual Windows 10 and 11 systems remains unverified. Use a disposable project for your first session.

## 1. Download and verify

1. Sign in to GitHub with access to this private repository. Open the ZIP link and choose **Download raw file**. On iPhone, save the ZIP in Files and transfer it to the Windows PC without extracting it.
2. In PowerShell, run the command below from the folder containing the download. Compare the output with the linked ZIP checksum. If it differs, discard the archive and download it again.
3. Right-click **window.zip → Extract All**. Choose a stable folder under your user account, such as `%LOCALAPPDATA%\Programs\Qyroq`. Keep the files together. Keep project files in a separate folder.
4. Open **qyroq.exe** as a standard user. If Windows or your organization blocks unsigned software, stop and consult your administrator. Keep security protections enabled.

```powershell
Get-FileHash .\window.zip -Algorithm SHA256
```

The included SHA256SUMS covers the executable, optional registration script and extension files. A checksum verifies file integrity. It does not authenticate the publisher.

## 2. Configure your first agent

1. Open **Settings → Providers**. Choose a provider, endpoint and model. Use Ollama with a running local server and installed model, or configure a remote provider such as OpenAI, Anthropic or Gemini.
2. Save the provider key if required. Qyroq uses Windows Credential Manager. An existing QYROQ_API_KEY environment variable takes precedence. Check the endpoint before connecting. Never paste keys into a chat or commit them to a project.
3. Select **New Agent**. Select a workspace using the folder control below the chat. Check the active model and permission mode.
4. Create a sample README.md in the workspace. Start with read-only access and ask “Summarize README.md and list any missing setup instructions.” Compare the response with the file.
5. For an editing test, request a small change in a disposable copy. Inspect the proposed operation before approval. Use **Review** and **Open File** to confirm the result.

## 3. Work with projects

| Control | How to use it |
| --- | --- |
| Agents | Keep unrelated projects in separate conversations and workspaces. Use /team for planning and review when the extra model requests are worthwhile. |
| Open File and attachments | Inspect project files or attach a document. ZIP entries and large text are read in sections. The model context still limits what fits in one request. |
| Review | Inspect changes before committing. Keep independent backups of valuable work. |
| Terminal | Runs an interactive PowerShell session using ConPTY. Commands run under your Windows account. Install Git for Windows separately for Git operations. |
| Stop and Resume | Stop a task, inspect its journal and check the actual result before resuming. A stopped command may already have changed files or remote state. |
| PDF reports | Install Python 3 and ReportLab for the Python interpreter available as python.exe. The renderer uses Segoe UI. |

**Permission limits.** Full Access can affect files outside the workspace. Restricted commands, MCP and LSP paths that require the Linux sandbox are blocked in this preview. Do not switch to Full Access just to bypass a sandbox error. Treat web pages, documents and tool output as untrusted.

## 4. Browser sessions

Open **Settings → Browser**. Install Microsoft Edge or Google Chrome for Chromium-based automation.

- **Private session** starts a temporary browser. Use this for public pages.
- **Qyroq profile** keeps sign-ins for the selected agent. Choose **Sign in**, finish authentication yourself and close the sign-in window. Choose **Use profile** to reuse the session. The site may request authentication again.
- **Saved sites → Import** reads a history JSON file up to 8 MiB. Search, select sites and confirm replacement of the saved list. This saves origins and extension IDs. It does not migrate authenticated sessions or install extensions.
- **Current tab** reads text through the optional Qyroq Tab extension. The browser retains the login. Shared tab access is read-only.

### Optional extension setup

1. Keep the extracted folder at its final location. If your browser policy permits, open the extension manager, enable Developer mode and load the included browser-extension folder. Check for ID `fbeidmbnnfknjoaancdhcghnnkmolakl`.
2. In PowerShell, open the directory containing qyroq.exe and run `.\Register-Tab.ps1 -Browser Edge`. Use Chrome or Chromium instead of Edge as appropriate. The script registers the native host for the current user. If scripts are blocked, consult your administrator.
3. Choose **Connect** in Qyroq. Within 60 seconds, click Qyroq Tab on the desired page. Keep it visible. Select non-sensitive text and ask “read shared tab”. Review the site before approving.
4. Without a selection, the extension can read page text. Results may enter chat history, sync or model context. Avoid pages containing private information. Use **Disconnect** to revoke access. Changing tabs or navigating also ends sharing.
5. After moving the app, register the new location. To unregister, run `.\Register-Tab.ps1 -Browser Edge -Remove` for each registered browser, adjusting the name, then remove the extension.

## 5. Desktop, schedules and cloud

- **Desktop tools** recognize Calculator, Notepad, Paint and Telegram Desktop in supported locations. Try “Open Notepad” and verify the window. Accessible labels, Calculator addition and Telegram search depend on Windows PowerShell and UI Automation. General cross-app control, OCR and Telegram delivery are incomplete.
- **Automation** requires approval of the workflow steps before scheduling. Windows Task Scheduler uses the signed-in user. Supported times include hourly, daily, 09:00 and Mon..Fri 09:00. Check the next run in Task Scheduler. Disable schedules before moving or deleting the EXE.
- **Hybrid** is optional. Keep it off for local tasks. Remote work requires provider access and available quota. Install Windows OpenSSH Client for SSH and GitHub CLI for Codespaces. Check the selected repository, remote project and possible charges. Verify that remote work has stopped after cancellation. Local unpushed changes are not automatically present in a remote workspace.
- **Cloud Sync** is separate from compute. Review the destination and data before enabling synchronization. Keep local backups.

## 6. Troubleshooting, upgrades and removal

| Symptom | Action |
| --- | --- |
| No window or blank rendering | Extract the entire archive, verify x64 Windows and update graphics drivers. Check Windows Event Viewer for application errors. |
| Provider connection fails | Confirm the model exists, the endpoint is correct and the provider account has quota. For local inference, verify that the server is running. |
| Browser profile is busy | Close the sign-in window or stop the task holding the profile. Do not delete a profile to clear a lock. |
| Current tab disconnects | Check the extension ID, registration path, selected tab and page visibility. Finish login manually before reconnecting. |
| Terminal or automation fails | Verify PowerShell, the workspace path and required tools. Check the journal before retrying a consequential action. |

Close Qyroq before backing up **%LOCALAPPDATA%\qyroq**. Copy the full directory including any SQLite sidecar files. Protect the backup as sensitive data. Back up project files separately. Credential Manager entries are separate from this directory.

For an update, disable schedules, close Qyroq, verify the new archive and extract it into a fresh folder. Test a disposable workspace before reconnecting schedules and extensions. Retain the previous folder and matching data backup for rollback. To uninstall, disable schedules, unregister the optional extension and remove the application folder. Remove the app data and Qyroq credentials separately only if you intend to erase them.

## 7. Verification and development priorities

The native PE32+ GUI launched under Wine 10. Eight automated Windows tests passed, including file boundaries, document reads, session persistence, managed command output and a simulated tab connection with revocation. A separate Notepad launch test passed. The Calculator-dependent test could not run successfully because Wine lacked calc.exe. Arithmetic validation passed independently. The browser fixture does not establish real browser compatibility.

1. Verify startup, graphics, ConPTY, credentials, scheduling and browser integration on clean Windows 10 and 11 machines with standard accounts.
2. Complete restricted process isolation, MCP, LSP and desktop accessibility parity. Verify cancellation and recovery without duplicate side effects.
3. Test cloud connections and failure recovery with authorized accounts, audit dependencies and sign the executable before production distribution.

## 8. Build from source

Use the windows-source-0.3.33-4 source tag. Install Rust 1.100.1 through rustup, the x64 MSVC toolchain, Visual Studio C++ Build Tools, Windows SDK and CMake. The published executable was cross-compiled with the GNU Windows target. The following native MSVC build path still needs verification on Windows.

```powershell
git clone --branch windows-source-0.3.33-4 --single-branch https://github.com/gunrflxtion/qyroq-desktop.git
cd qyroq-desktop
rustup target add x86_64-pc-windows-msvc
cargo build --locked --workspace --target x86_64-pc-windows-msvc
cargo test --locked -p qyroq-core --target x86_64-pc-windows-msvc --test windows_native -- --test-threads=1
```

The debug executable is under target\x86_64-pc-windows-msvc\debug. The optional browser files must accompany the executable for tab sharing.
