// Selects a short text sample from the visible main content of a page.
//
// Runs only after the desktop application asked for page content. Never reads form
// fields, editable areas, hidden text, frames, navigation or advertising. Every element
// on the way to a text is checked, not only the paragraph that contains it, and work is
// limited on large pages.
(() => {
  const helpers = globalThis.EclipseAssessment ??= {};
  const skipped = "nav,footer,aside,menu,dialog,form,button,select,textarea,input,output,[contenteditable]:not([contenteditable='false' i]),script,style,noscript,template,iframe,object,embed,svg,canvas,"
    + "[role=navigation],[role=banner],[role=complementary],[role=contentinfo],[role=toolbar],[role=menu],[role=dialog],[role=alertdialog],[role=log],[role=textbox],[role=searchbox],[role=combobox],"
    + "[hidden],[inert],[aria-hidden=true i],[class*=cookie i],[id*=cookie i],[class*=advert i],[class*=sponsor i],[class*=related i],[class*=recommend i],[class*=comment i],[id*=comment i]";
  const blocks = "p,li,blockquote,pre,dd,figcaption,yt-formatted-string,[itemprop=description]";
  const secrets = "input[type=password i],input[autocomplete~=current-password i],input[autocomplete~=new-password i],input[autocomplete~=one-time-code i]";
  const MAX_ELEMENTS = 1500;
  const MAX_NODES = 6000;
  const MAX_DEPTH = 256;
  const MIN_CHARS = 25;
  // Chrome before 121 knows only the last two names.
  const options = { opacityProperty: true, visibilityProperty: true, contentVisibilityAuto: false, checkOpacity: true, checkVisibilityCSS: true };

  // The computed style of an element whose content the user can see, or null. Without the
  // necessary browser function nothing counts as visible.
  function visibleStyle(element, view) {
    if (typeof element.checkVisibility !== "function" || !element.checkVisibility(options)) return null;
    const style = view.getComputedStyle(element);
    if (Number(style.opacity) < 0.1 || parseFloat(style.fontSize) < 2 || parseFloat(style.textIndent) < -500) return null;
    if (/^rgba\(.*, 0\)$|^transparent$/.test(style.color)) return null;
    // Texts for screen readers are cut off, moved out of the page or one pixel large.
    if (/^rect\((0|1)px,? (0|1)px,? (0|1)px,? (0|1)px\)$/.test(style.clip) || /^inset\((50|100)%/.test(style.clipPath)) return null;
    if (style.display !== "contents" && !style.display.startsWith("inline")) {
      const box = element.getBoundingClientRect();
      if (box.right + view.scrollX <= 0 || box.bottom + view.scrollY <= 0) return null;
      if ((box.width <= 1 || box.height <= 1) && /hidden|clip/.test(`${style.overflowX} ${style.overflowY}`)) return null;
    }
    return style;
  }

  helpers.visible = (element) => visibleStyle(element, element.ownerDocument.defaultView) !== null;

  // Text can be hidden without a hidden element around it: in closed details, or in an
  // element whose shadow tree does not show it.
  function rendered(text, range) {
    const parent = text.parentElement;
    if (parent.tagName === "DETAILS" && !parent.open) return false;
    range.selectNodeContents(text);
    return range.getClientRects().length > 0;
  }

  helpers.excerpt = (document, limit) => {
    const view = document.defaultView;
    if (!view || !document.body || !(limit > 0) || document.designMode === "on") return "";
    const root = document.querySelector("main,[role=main]") ?? document.querySelector("article") ?? document.body;
    if (root.closest(skipped)) return "";
    const range = document.createRange();
    const found = []; // One entry for each paragraph, in page order.
    let elements = 0;
    let nodes = 0;
    let length = 0;
    const stack = [{ node: root, block: null, depth: 0 }];
    while (stack.length && nodes < MAX_NODES && elements < MAX_ELEMENTS && length < limit) {
      const { node, block, depth, end } = stack.pop();
      if (end) { if (block) block.text += " "; continue; }
      nodes += 1;
      if (node !== root && node.nextSibling) stack.push({ node: node.nextSibling, block, depth });
      if (node.nodeType === 3) {
        if (!block || block.text.length >= limit || !node.nodeValue.trim()) { if (block) block.text += " "; continue; }
        if (!rendered(node, range)) continue;
        const text = node.nodeValue.slice(0, limit);
        block.text += text;
        length += text.trim().length;
        continue;
      }
      if (node.nodeType !== 1 || depth >= MAX_DEPTH) continue;
      elements += 1;
      if (node.tagName === "BR") { if (block) block.text += " "; continue; }
      const style = node.matches(skipped) ? null : visibleStyle(node, view);
      if (!style) { if (block) block.text += " "; continue; }
      let inside = block;
      if (node.matches(blocks)) found.push(inside = { text: "" });
      if (!style.display.startsWith("inline")) stack.push({ end: true, block: inside });
      if (node.firstChild) stack.push({ node: node.firstChild, block: inside, depth: depth + 1 });
    }
    // Short pieces are mostly labels and links. Repeated ones add nothing.
    const texts = new Set(found.map(({ text }) => text.replace(/\s+/g, " ").trim()).filter((text) => text.length >= MIN_CHARS));
    let result = [...texts].join(" ").slice(0, limit);
    if (/[\uD800-\uDBFF]$/.test(result)) result = result.slice(0, -1);
    return result.trimEnd();
  };

  // A visible field for a password or a code marks a login page. Only its presence is checked.
  helpers.hasPasswordField = (document) => [...document.querySelectorAll(secrets)].some((field) =>
    typeof field.checkVisibility !== "function" || field.checkVisibility(options));

  // Counters and clocks in a title change without a new topic.
  helpers.stableTitle = (title) => title.replace(/\b\d{1,2}(?::\d{2}){1,2}\b/g, "").replace(/^\s*[([]\d+\+?[)\]]\s*/, "").replace(/\s+/g, " ").trim();

  // Whether new content is about something else, and not only a few new words.
  helpers.changed = (before, after) => {
    if (!before) return true;
    if (helpers.stableTitle(before.title) !== helpers.stableTitle(after.title) || before.description !== after.description) return true;
    const headings = (page) => page.headings.map((text) => text.replace(/\d+/g, "#")).join("\n");
    if (headings(before) !== headings(after)) return true;
    const words = (text) => new Set(text.toLowerCase().split(/[^\p{L}]+/u).filter(Boolean));
    // Languages without spaces have few "words", so the text itself is compared there.
    const [old, now] = [words(before.excerpt), words(after.excerpt)];
    if (now.size < 8 || old.size < 8) return before.excerpt.replace(/\d+/g, "#") !== after.excerpt.replace(/\d+/g, "#");
    return [...now].filter((word) => !old.has(word)).length / now.size > 0.35;
  };
})();
