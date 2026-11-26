(() => {
  const helpers = globalThis.EclipseExtraction ??= {};
  const providers = [
    ["Google", ["google.com", "www.google.com"], "/search", "q"],
    ["Bing", ["bing.com", "www.bing.com"], "/search", "q"],
    ["DuckDuckGo", ["duckduckgo.com", "www.duckduckgo.com"], "/", "q"],
    ["Yahoo", ["search.yahoo.com"], "/search", "p"],
    ["YouTube", ["youtube.com", "www.youtube.com", "m.youtube.com"], "/results", "search_query"]
  ];

  function parseURL(raw) {
    if (typeof raw !== "string" || raw.length > 65536 || /[\u0000-\u0020\u007f]/.test(raw)) return null;
    try {
      const url = new URL(raw);
      return ["http:", "https:"].includes(url.protocol) && !/%(?![\da-f]{2})/i.test(raw) ? url : null;
    } catch { return null; }
  }

  helpers.sanitizeURL = (raw) => {
    const url = parseURL(raw);
    if (!url) return null;
    const parts = url.pathname.split("/");
    for (let index = 0; index < parts.length; index += 1) {
      let part;
      try { part = decodeURIComponent(parts[index]); } catch { return null; }
      // Drop the rest of an obvious credential/reset route, not just its next segment.
      if (/(?:^|[-_.=])(?:tokens?|passwords?|passwd|secrets?|credentials?|reset|resetpassword|passwordreset|auth|oauth|sessions?|api[-_]?keys?)(?:$|[-_.=])/i.test(part)
          || /@/.test(part) || /^[a-f\d]{32,}$/i.test(part)
          || /^[A-Za-z0-9_-]{20,}\.[A-Za-z0-9_-]{20,}\./.test(part)) {
        parts.splice(index, parts.length - index, "[redacted]");
        break;
      }
    }
    const sanitized = url.origin + parts.join("/");
    const origin = `${url.origin}/`;
    return sanitized.length <= 2048 ? sanitized : origin.length <= 2048 ? origin : null;
  };

  helpers.parseSearchQuery = (raw) => {
    const empty = { searchQuery: null, searchProvider: null };
    const url = parseURL(raw);
    if (!url || url.username || url.password || url.port) return empty;
    const provider = providers.find(([, hosts, path]) => hosts.includes(url.hostname) && path === url.pathname);
    if (!provider) return empty;
    const values = url.searchParams.getAll(provider[3]);
    if (values.length !== 1 || values[0].length > 500 || /\uFFFD/.test(values[0])) return empty;
    const query = values[0].replace(/\s+/g, " ").trim();
    return query ? { searchQuery: query, searchProvider: provider[0] } : empty;
  };
})();
