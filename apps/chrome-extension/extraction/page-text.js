(() => {
  const helpers = globalThis.EclipseExtraction ??= {};
  const excluded = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "TEMPLATE", "NAV", "FOOTER", "ASIDE", "MENU", "DIALOG", "FORM", "INPUT", "TEXTAREA", "SELECT", "OPTION", "BUTTON", "DATALIST", "IFRAME", "FRAME", "OBJECT", "EMBED", "SVG", "CANVAS"]);
  const chromeRoles = new Set(["navigation", "banner", "complementary", "contentinfo", "toolbar", "menu", "menubar", "dialog", "alertdialog"]);
  const ancillary = new Set(["ad", "ads", "advert", "advertisement", "advertisements", "advertising", "ad-slot", "ad-container", "ad-banner", "recommendation", "recommendations", "recommended", "recommended-content", "related", "related-content", "related-posts", "related-articles", "sidebar", "cookie", "cookies", "cookie-banner", "cookie-notice", "cookie-consent", "consent-banner"]);
  const blocks = new Set(["BODY", "MAIN", "ARTICLE", "SECTION", "DIV", "HEADER", "P", "H1", "H2", "H3", "H4", "H5", "H6", "UL", "OL", "LI", "DL", "DT", "DD", "TABLE", "TR", "TD", "TH", "PRE", "BLOCKQUOTE", "DETAILS", "SUMMARY", "BR", "HR"]);
  const blockDisplays = new Set(["block", "flow-root", "flex", "grid", "table", "table-row", "table-cell", "table-caption", "table-row-group", "table-header-group", "table-footer-group", "list-item", "inline-block", "inline-flex", "inline-grid", "inline-table"]);
  const normalize = (text, limit) => String(text ?? "").slice(0, limit).replace(/\s+/g, " ").trim();

  helpers.collectPage = (document) => {
    const result = { title: normalize(document.title, 4096).slice(0, 512).trim(), headings: [], words: [] };
    const body = document.body;
    if (!body) return result;
    const view = document.defaultView;
    function eligible(element, content = false) {
      if (excluded.has(element.tagName) || element.hidden || element.inert || element.isContentEditable
          || (element.tagName === "HEADER" && !content)
          || element.hasAttribute("hidden") || element.hasAttribute("inert")
          || element.getAttribute("aria-hidden")?.toLowerCase() === "true"
          || (element.hasAttribute("contenteditable") && element.getAttribute("contenteditable")?.toLowerCase() !== "false")
          || (element.getAttribute("role") ?? "").toLowerCase().split(/\s+/).some((role) => chromeRoles.has(role))) return false;
      // Match complete identifiers/class tokens, never substrings such as "adventure".
      const signals = `${element.getAttribute("id") ?? ""} ${element.getAttribute("class") ?? ""}`.toLowerCase().split(/\s+/);
      if (signals.some((signal) => ancillary.has(signal.replace(/_/g, "-")))) return false;
      const style = view?.getComputedStyle(element);
      return !style || (style.display !== "none" && !["hidden", "collapse"].includes(style.visibility)
        && style.contentVisibility !== "hidden" && style.opacity !== "0") ? (style ?? {}) : false;
    }
    let ancestor = body;
    for (let depth = 0; ancestor; depth += 1, ancestor = ancestor.parentElement) {
      if (depth >= 256 || !eligible(ancestor)) return result;
    }
    const records = [];
    const bodyRoot = { size: 0, paragraphs: 0, links: 0, headings: 0, start: 0, end: 0 };
    const candidates = [];
    const stack = [{ node: body, roots: [bodyRoot], heading: null, paragraph: false, link: false, depth: 0 }];
    let visited = 0;
    let textNodes = 0;
    let characters = 0;
    // One DOM pass, shared by selection and collection: 20k nodes, 10k text
    // nodes, depth 256, 30 roots, 250k source characters (including whitespace).
    // Structural budgets are deterministic; no wall-clock cutoff in synthetic DOMs.
    let clipped = false;
    while (stack.length && visited < 20000 && textNodes < 10000 && characters < 250000) {
      const entry = stack.pop();
      if (entry.exit) {
        if (entry.block) records.push({ text: " ", heading: entry.heading });
        if (entry.candidate) entry.candidate.end = records.length;
        continue;
      }
      const { node, depth } = entry;
      visited += 1;
      if (node !== body && entry.siblings !== false && node.nextSibling) stack.push({ ...entry, node: node.nextSibling });
      if (node.nodeType === 3) {
        textNodes += 1;
        const raw = String(node.nodeValue ?? "");
        const source = raw.slice(0, 250000 - characters);
        clipped = source.length < raw.length;
        characters += source.length;
        // Keep inline whitespace until after joining, including split words.
        if (source) records.push({ text: source, heading: entry.heading });
        const size = source.replace(/\s+/g, " ").trim().length;
        for (const root of entry.roots) {
          root.size += size;
          if (entry.paragraph) root.paragraphs += size;
          if (entry.link) root.links += size;
          if (entry.heading) root.headings += size;
        }
      } else if (node.nodeType === 1 && depth < 256) {
        const style = eligible(node, entry.content);
        if (!style) {
          records.push({ text: " ", heading: entry.heading });
          continue;
        }
        let roots = entry.roots;
        let candidate;
        const block = node.tagName === "BR" || (style.display
          ? style.display.split(/\s+/).some((display) => blockDisplays.has(display)) : blocks.has(node.tagName));
        const semantic = ["MAIN", "ARTICLE"].includes(node.tagName) || node.getAttribute("role")?.toLowerCase() === "main";
        const content = entry.content || semantic;
        if (block) records.push({ text: " ", heading: entry.heading });
        if (candidates.length < 30 && semantic) {
          candidate = { size: 0, paragraphs: 0, links: 0, headings: 0, start: records.length, end: records.length, tag: node.tagName, parents: roots };
          candidates.push(candidate);
          roots = [...roots, candidate];
        }
        const heading = /^H[1-3]$/.test(node.tagName) ? node : entry.heading;
        const paragraph = entry.paragraph || node.tagName === "P";
        const link = entry.link || node.tagName === "A";
        stack.push({ exit: true, candidate, block, heading });
        if (node.tagName === "DETAILS" && !node.hasAttribute("open")) {
          // Closed details renders only its first direct summary, regardless of computed styles.
          let summary = node.firstChild;
          while (summary && visited < 20000) {
            visited += 1;
            if (summary.nodeType === 1 && summary.tagName === "SUMMARY") break;
            summary = summary.nextSibling;
          }
          if (summary && visited < 20000) stack.push({ node: summary, roots, heading, paragraph, link, content, depth: depth + 1, siblings: false });
        } else if (node.firstChild) {
          stack.push({ node: node.firstChild, roots, heading, paragraph, link, content, depth: depth + 1 });
        }
      } else if (node.nodeType === 1) {
        records.push({ text: " ", heading: entry.heading });
      }
    }
    const interrupted = clipped || stack.some((entry) => !entry.exit);
    // Unclosed roots still cover the bounded prefix collected so far.
    for (const entry of stack) if (entry.exit && entry.candidate) entry.candidate.end = records.length;
    bodyRoot.end = records.length;
    // Volume dominates; paragraph/headings help, links carry only a soft penalty.
    // No absolute minimum discards legitimate short pages or linked search results.
    const score = (root) => root.size + 0.35 * root.paragraphs + 0.1 * Math.min(root.headings, root.size / 4) - 0.25 * root.links;
    let root = candidates.reduce((best, candidate) => score(candidate) > score(best) ? candidate : best, { size: 0, paragraphs: 0, links: 0, headings: 0 });
    if (!root.size || score(root) < score(bodyRoot) * 0.45) root = bodyRoot;
    // A dominant prose article inside main is better than its surrounding chrome.
    // Otherwise keep main intact for multiple articles, docs and search results.
    const article = candidates.filter((candidate) => candidate.tag === "ARTICLE" && candidate.parents.includes(root)
      && candidate.size >= root.size * 0.7 && candidate.paragraphs >= candidate.size * 0.2)
      .reduce((best, candidate) => !best || score(candidate) > score(best) ? candidate : best, null);
    if (article) root = article;
    const selected = records.slice(root.start, root.end);
    const headings = new Map();
    for (const record of selected) {
      if (record.heading && (headings.has(record.heading) || headings.size < 100)) {
        headings.set(record.heading, `${headings.get(record.heading) ?? ""}${record.text}`.slice(0, 1000));
      }
    }
    result.headings = [...new Set([...headings.values()].map((heading) => normalize(heading, 1000).slice(0, 250).trim()).filter(Boolean))].slice(0, 30);
    let text = selected.map((record) => record.text).join("");
    if (interrupted && root.end === records.length) text = text.replace(/\S+$/, "");
    result.words = text.split(/\s+/).filter(Boolean);
    return result;
  };

  helpers.sampleExcerpt = (words, random = Math.random) => {
    const maxStart = Math.max(0, words.length - 1000);
    const start = maxStart ? Math.floor(random() * (maxStart + 1)) : 0;
    const excerptWords = [];
    let length = 0;
    for (let index = start; index < Math.min(words.length, start + 1000); index += 1) {
      const word = words[index];
      if (length + word.length + (excerptWords.length ? 1 : 0) > 12000) break;
      excerptWords.push(word);
      length += word.length + (excerptWords.length > 1 ? 1 : 0);
    }
    return { excerpt: excerptWords.join(" "), wordCount: excerptWords.length };
  };

  helpers.extractPage = (document, random = Math.random) => {
    const { title, headings, words } = helpers.collectPage(document);
    return { title, headings, ...helpers.sampleExcerpt(words, random) };
  };
})();
