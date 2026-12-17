(expected => {
  if (location.origin !== "https://x.com") return "wrong-page";
  if (location.pathname.startsWith("/i/flow/login") || location.pathname === "/login") return "login";
  const current = new URL(location.href);
  const goal = new URL(expected);
  if (current.pathname !== "/search" || goal.origin !== current.origin ||
      ["q", "f"].some(key => current.searchParams.get(key) !== goal.searchParams.get(key))) return "wrong-page";
  const posts = new Map();
  for (const article of document.querySelectorAll('article[data-testid="tweet"]')) {
    if (!article.getClientRects().length) continue;
    const time = article.querySelector("time");
    const path = time?.closest("a")?.pathname;
    const text = article.querySelector('[data-testid="tweetText"]')?.innerText.trim();
    if (!text || !/^\/[\w]{1,15}\/status\/\d+$/.test(path) || !Number.isFinite(Date.parse(time.dateTime))) continue;
    posts.set(path, time.dateTime + " https://x.com" + path + "\n" + text.slice(0, 800));
    if (posts.size === 5) break;
  }
  if (posts.size) return [...posts.values()].join("\n\n");
  if (document.querySelector('[data-testid="emptyState"]')) return "empty";
  return null;
})
