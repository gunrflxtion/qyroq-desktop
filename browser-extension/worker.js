"use strict";
// Access starts with a real user gesture. No content script or host permission.
let shared;
function stop(link, badge = "") {
  if (!link || shared !== link) return;
  shared = undefined;
  link.port.disconnect();
  chrome.action.setBadgeText({text: badge});
}
async function inspect(link, message) {
  const {id, op} = message;
  if (!Number.isSafeInteger(id) || !["text", "network", "check"].includes(op))
    throw new Error("Invalid operation");
  const tab = await chrome.tabs.get(link.tab);
  if (!tab.active || tab.url !== link.url) throw new Error("Tab changed");
  const [frame] = await chrome.scripting.executeScript({
    target: {tabId: link.tab, documentIds: [link.document]},
    args: [op, link.url],
    func: (operation, approved) => {
      if (location.href !== approved || document.visibilityState !== "visible")
        return {error: "Tab changed"};
      if (document.querySelector('input[type=password],input[autocomplete="one-time-code"]'))
        return {error: "Complete authentication manually before sharing."};
      if (operation === "network") {
        if (!["localhost","127.0.0.1","[::1]"].includes(location.hostname))
          return {error: "Localhost only"};
        const rows = [...performance.getEntriesByType("navigation"), ...performance.getEntriesByType("resource")]
          .filter(r => new URL(r.name).origin === location.origin)
          .slice(-64).map(r => [r.responseStatus || 0, Math.round(r.duration)]);
        return {text: JSON.stringify({columns:["status_or_zero","duration_ms"],entries:rows})};
      }
      if (operation === "check") return {text: location.origin};
      const selection = window.getSelection()?.toString().trim();
      // Do not inspect input values, storage, frames or the network payload.
      const visible = selection || document.body.innerText;
      return {text: visible.slice(0, 8192)};
    }
  });
  if (shared !== link || frame.documentId !== link.document || !frame.result)
    throw new Error("Stale document");
  link.port.postMessage({id,...frame.result});
}
chrome.action.onClicked.addListener(async tab => {
  if (shared) return stop(shared);
  try {
    const url = new URL(tab.url);
    if (!["https:", "http:"].includes(url.protocol) || url.username || url.password || tab.incognito)
      throw new Error("Unsupported tab");
    const [frame] = await chrome.scripting.executeScript({
      target: {tabId: tab.id}, func: () => location.href
    });
    if (!frame.documentId || frame.result !== tab.url || shared) return;
    const port = chrome.runtime.connectNative("io.qyroq.tab");
    const link = {port, tab: tab.id, url: tab.url, document: frame.documentId};
    shared = link;
    port.onDisconnect.addListener(() => {
      void chrome.runtime.lastError;
      stop(link, "");
    });
    port.onMessage.addListener(msg => {
      if (msg.paired === true && shared === link) {
        chrome.action.setBadgeText({text: "ON"});
        return;
      }
      inspect(link,msg).catch(() => stop(link));
    });
    port.postMessage({origin:url.origin,tab:tab.id});
  } catch {
    chrome.action.setBadgeText({text:"!"});
  }
});
chrome.tabs.onRemoved.addListener(id => {if (shared?.tab === id) stop(shared);});
chrome.tabs.onUpdated.addListener((id, change) => {
  if (shared?.tab === id && (change.url || change.status === "loading")) stop(shared);
});
chrome.tabs.onActivated.addListener(info => {
  if (shared && info.tabId !== shared.tab) stop(shared);
});
