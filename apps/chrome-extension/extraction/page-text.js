(() => {
  const helpers = globalThis.EclipseExtraction ??= {};
  const excluded = new Set(["SCRIPT", "STYLE", "NOSCRIPT", "TEMPLATE", "NAV", "FOOTER", "ASIDE", "MENU", "DIALOG", "FORM", "INPUT", "TEXTAREA", "SELECT", "OPTION", "BUTTON", "DATALIST", "IFRAME", "FRAME", "OBJECT", "EMBED", "SVG", "CANVAS"]);
  const chromeRoles = new Set(["navigation", "banner", "complementary", "contentinfo", "toolbar", "menu", "menubar", "dialog", "alertdialog"]);
  const ancillary = new Set(["ad", "ads", "advert", "advertisement", "advertisements", "advertising", "ad-slot", "ad-container", "ad-banner", "recommendation", "recommendations", "recommended", "recommended-content", "related", "related-content", "related-posts", "related-articles", "sidebar", "cookie", "cookies", "cookie-banner", "cookie-notice", "cookie-consent", "consent-banner"]);
  const blocks = new Set(["DIV", "P", "BR", "HR", "SECTION", "UL", "OL", "LI", "TABLE", "TR", "TD", "PRE"]);
  const blockDisplays = new Set(["block", "flow-root", "flex", "grid", "table", "table-row", "table-cell", "list-item", "inline-block", "inline-flex", "inline-grid", "inline-table"]);

  function normalize(value, limit) {
    let text = String(value ?? "").replace(/\s+/g, " ").trim().slice(0, limit);
    // Limits use UTF-16 units, but must not cut a supplementary character in half.
    if (/[\uD800-\uDBFF]$/.test(text)) text = text.slice(0, -1);
    return text.trimEnd();
  }

  // `isVisible` decides in addition about every heading and what is inside it. Whatever has no known
  // style does not count as visible.
  helpers.extractPage = (document, isVisible = () => true) => {
    const result = { title: normalize(document.title, 200), metaDescription: null, headings: [] };
    let visited = 0;
    let metaCount = 0;
    let ogDescription = null;
    // Share a 10k-node budget across head inspection, ancestry and heading discovery.
    const headStack = document.head?.firstChild ? [{ node: document.head.firstChild, depth: 0 }] : [];
    while (headStack.length && visited < 10000 && metaCount < 100) {
      const { node, depth } = headStack.pop();
      visited += 1;
      if (node.nextSibling) headStack.push({ node: node.nextSibling, depth });
      if (node.nodeType !== 1) continue;
      if (node.tagName === "META") {
        metaCount += 1;
        const standard = node.getAttribute("name")?.toLowerCase() === "description";
        const og = node.getAttribute("property")?.toLowerCase() === "og:description";
        if (standard || og) {
          const value = normalize(node.getAttribute("content"), 500);
          if (value && standard) { result.metaDescription = value; break; }
          if (value && og && !ogDescription) ogDescription = value;
        }
      } else if (!excluded.has(node.tagName) && depth < 256 && node.firstChild) {
        headStack.push({ node: node.firstChild, depth: depth + 1 });
      }
    }
    result.metaDescription ??= ogDescription;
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
      const signals = `${element.getAttribute("id") ?? ""} ${element.getAttribute("class") ?? ""}`.toLowerCase().split(/\s+/);
      if (signals.some((signal) => ancillary.has(signal.replace(/_/g, "-")))) return false;
      const style = view?.getComputedStyle(element);
      return style && (style.display !== "none" && !["hidden", "collapse"].includes(style.visibility)
        && style.contentVisibility !== "hidden" && style.opacity !== "0") ? style : false;
    }
    for (let ancestor = body, depth = 0; ancestor; ancestor = ancestor.parentElement, depth += 1) {
      visited += 1;
      if (visited >= 10000 || depth >= 256 || !eligible(ancestor)) return result;
    }
    const headings = [];
    const stack = [{ node: body, depth: 0, main: false, article: false, heading: null }];
    while (stack.length && visited < 10000) {
      const entry = stack.pop();
      if (entry.exit) { if (entry.heading && entry.block) entry.heading.text += " "; continue; }
      const { node, depth } = entry;
      visited += 1;
      if (node !== body && entry.siblings !== false && node.nextSibling) stack.push({ ...entry, node: node.nextSibling });
      if (node.nodeType === 3) {
        // Never access paragraph/body nodeValue, even for root selection.
        if (entry.heading && entry.heading.characters < 1000) {
          const value = String(node.nodeValue ?? "").slice(0, 1000 - entry.heading.characters);
          entry.heading.text += value;
          entry.heading.characters += value.length;
        }
        continue;
      }
      if (node.nodeType !== 1) continue;
      const style = depth < 256 && eligible(node, entry.main || entry.article);
      if (!style) { if (entry.heading) entry.heading.text += " "; continue; }
      const main = entry.main || node.tagName === "MAIN" || node.getAttribute("role")?.toLowerCase() === "main";
      const article = entry.article || node.tagName === "ARTICLE";
      let heading = entry.heading;
      if (!heading && /^H[1-3]$/.test(node.tagName)) {
        if (headings.length >= 100 || !isVisible(node)) continue;
        heading = { text: "", characters: 0, main, article };
        headings.push(heading);
      } else if (heading && !isVisible(node)) {
        heading.text += " ";
        continue;
      }
      const block = node.tagName === "BR" || (style.display
        ? style.display.split(/\s+/).some((display) => blockDisplays.has(display)) : blocks.has(node.tagName));
      if (heading && block) heading.text += " ";
      stack.push({ exit: true, heading, block });
      if (node.tagName === "DETAILS" && !node.hasAttribute("open")) {
        let summary = node.firstChild;
        while (summary && visited < 10000) {
          visited += 1;
          if (summary.nodeType === 1 && summary.tagName === "SUMMARY") break;
          summary = summary.nextSibling;
        }
        if (summary) stack.push({ node: summary, depth: depth + 1, main, article, heading, siblings: false });
      } else if (node.firstChild) stack.push({ node: node.firstChild, depth: depth + 1, main, article, heading });
    }
    const nonempty = headings.map((heading) => ({ ...heading, text: normalize(heading.text, 200) })).filter((heading) => heading.text);
    // Prefer all heading-bearing main regions, then articles, then body. No prose scores.
    const preferred = nonempty.some((heading) => heading.main) ? nonempty.filter((heading) => heading.main)
      : nonempty.some((heading) => heading.article) ? nonempty.filter((heading) => heading.article) : nonempty;
    result.headings = [...new Set(preferred.map((heading) => heading.text))].slice(0, 15);
    return result;
  };
})();
