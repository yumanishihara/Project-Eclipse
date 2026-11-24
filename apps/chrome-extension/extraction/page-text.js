(() => {
  const helpers = globalThis.EclipseExtraction ??= {};
  const excluded = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "TEMPLATE", "NAV", "FOOTER", "HEADER", "ASIDE", "FORM", "INPUT", "TEXTAREA", "SELECT", "OPTION", "BUTTON", "DATALIST", "IFRAME", "FRAME", "OBJECT", "EMBED", "SVG", "CANVAS"]);
  const chromeRoles = new Set(["navigation", "banner", "complementary", "contentinfo", "toolbar", "menu", "menubar", "dialog", "alertdialog"]);
  const normalize = (text, limit) => String(text ?? "").slice(0, limit).replace(/\s+/g, " ").trim();

  helpers.extractPage = (document) => {
    const result = { title: normalize(document.title, 4096).slice(0, 512).trim(), headings: [], excerpt: "", wordCount: 0 };
    const body = document.body;
    if (!body) return result;
    const view = document.defaultView;
    function eligible(element) {
      if (excluded.has(element.tagName) || element.hidden || element.inert || element.isContentEditable
          || element.hasAttribute("hidden") || element.hasAttribute("inert")
          || element.getAttribute("aria-hidden")?.toLowerCase() === "true"
          || (element.hasAttribute("contenteditable") && element.getAttribute("contenteditable")?.toLowerCase() !== "false")
          || chromeRoles.has(element.getAttribute("role")?.toLowerCase())) return false;
      const style = view?.getComputedStyle(element);
      return !style || (style.display !== "none" && !["hidden", "collapse"].includes(style.visibility)
        && style.contentVisibility !== "hidden" && style.opacity !== "0");
    }
    let ancestor = body;
    for (let depth = 0; ancestor; depth += 1, ancestor = ancestor.parentElement) {
      if (depth >= 256 || !eligible(ancestor)) return result;
    }
    const records = [];
    const candidates = [];
    const stack = [{ node: body, roots: [], heading: null, depth: 0 }];
    let visited = 0;
    let textNodes = 0;
    let characters = 0;
    // Bound all nodes (including empty elements), depth, text nodes, and source characters.
    while (stack.length && visited < 20000 && textNodes < 10000 && characters < 120000) {
      const entry = stack.pop();
      const { node, depth } = entry;
      visited += 1;
      if (node !== body && entry.siblings !== false && node.nextSibling) stack.push({ ...entry, node: node.nextSibling });
      if (node.nodeType === 3) {
        textNodes += 1;
        const source = String(node.nodeValue ?? "").slice(0, Math.min(12000, 120000 - characters));
        characters += source.length;
        const text = normalize(source, source.length);
        if (text) records.push({ text, roots: entry.roots, heading: entry.heading });
      } else if (node.nodeType === 1 && depth < 256 && eligible(node)) {
        let roots = entry.roots;
        if (candidates.length < 30 && (["MAIN", "ARTICLE"].includes(node.tagName) || node.getAttribute("role") === "main")) {
          const candidate = { size: 0 };
          candidates.push(candidate);
          roots = [...roots, candidate];
        }
        const heading = /^H[1-3]$/.test(node.tagName) ? node : entry.heading;
        if (node.tagName === "DETAILS" && !node.hasAttribute("open")) {
          // Closed details renders only its first direct summary, regardless of computed styles.
          let summary = node.firstChild;
          while (summary && visited < 20000) {
            visited += 1;
            if (summary.nodeType === 1 && summary.tagName === "SUMMARY") break;
            summary = summary.nextSibling;
          }
          if (summary && visited < 20000) stack.push({ node: summary, roots, heading, depth: depth + 1, siblings: false });
        } else if (node.firstChild) {
          stack.push({ node: node.firstChild, roots, heading, depth: depth + 1 });
        }
      }
    }
    for (const record of records) for (const root of record.roots) root.size += record.text.length;
    const bodySize = records.reduce((size, record) => size + record.text.length, 0);
    const root = candidates.find((candidate) => candidate.size >= 80 || (candidate.size > 0 && candidate.size >= bodySize / 2));
    const selected = root ? records.filter((record) => record.roots.includes(root)) : records;
    const headings = new Map();
    for (const record of selected) {
      if (record.heading && (headings.has(record.heading) || headings.size < 100)) {
        headings.set(record.heading, normalize(`${headings.get(record.heading) ?? ""} ${record.text}`, 1000));
      }
    }
    result.headings = [...new Set([...headings.values()].map((heading) => heading.slice(0, 250).trim()).filter(Boolean))].slice(0, 30);
    const words = selected.map((record) => record.text).join(" ").split(/\s+/).filter(Boolean).slice(0, 1000);
    const excerptWords = [];
    let length = 0;
    for (const word of words) {
      if (length + word.length + (excerptWords.length ? 1 : 0) > 12000) break;
      excerptWords.push(word);
      length += word.length + (excerptWords.length > 1 ? 1 : 0);
    }
    result.excerpt = excerptWords.join(" ");
    result.wordCount = excerptWords.length;
    return result;
  };
})();
