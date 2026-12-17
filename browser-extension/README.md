# Qyroq Tab for Linux

Share a page already open in your Chromium profile. The browser manages sign-in. Qyroq has read-only access and does not copy cookies, tokens or profile storage. If the session expires, sign in again in the original browser.

1. Install the Linux package. From the repository root, run `python3 browser-extension/install.py chromium /usr/bin/qyroq` as your desktop user. For Chrome or Edge, replace `chromium` with `google-chrome` or `microsoft-edge`. Save the printed manifest path. Repeat this step if you move the executable.
2. If browser policy allows, open the extension manager, enable Developer mode, choose **Load unpacked** and select the browser-extension directory. The expected ID is `fbeidmbnnfknjoaancdhcghnnkmolakl`. Contact your administrator if installation is blocked.
3. Start Qyroq and choose **Settings → Browser → Current tab → Connect**. Within 60 seconds, click the Qyroq Tab icon on the intended HTTP(S) page or press Alt+Shift+Y. Wait for **ON**. Keep the page visible beside Qyroq. Check the site origin when granting permission. For another check, use **Advanced → Verify tab**.
4. Select text that is safe to share. Type `read shared tab` in chat, check the origin and click **Allow**. Without a selection, Qyroq reads up to 8192 UTF-16 units of page text. Avoid pages containing secrets. Results may be saved in history, synced or included in later model requests.
5. Choose **Disconnect** or click the extension icon again. Switching tabs or navigating ends access. To remove the integration, uninstall the extension and remove `io.qyroq.tab.json` at the printed path.

On localhost, 127.0.0.1 or [::1], `browser.network` reports status and duration for up to 64 same-origin entries. Status 0 means unavailable. Request headers and bodies are excluded. Pages with password or OTP fields are rejected. This mode does not let the agent click, fill forms or navigate.

For a live check, select unique text on a signed-in test page and verify the exact result in chat. Revoke access and confirm the old connection can no longer read the page.
