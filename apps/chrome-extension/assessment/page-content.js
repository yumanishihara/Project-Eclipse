// Selects a short text sample from the visible main content of a page.
//
// Runs only after the desktop application asked for page content. Never reads form
// fields, editable areas, hidden text, frames, navigation or advertising.
(() => {
  const helpers = globalThis.EclipseAssessment ??= {};
  const skipped = "nav,footer,aside,menu,dialog,form,button,select,textarea,input,[contenteditable]:not([contenteditable='false' i]),script,style,noscript,template,iframe,svg,canvas,"
    + "[role=navigation],[role=banner],[role=complementary],[role=contentinfo],[role=toolbar],[role=menu],[role=dialog],[role=alertdialog],[role=log],[role=textbox],"
    + "[hidden],[inert],[aria-hidden=true i],[class*=cookie i],[id*=cookie i],[class*=advert i],[class*=sponsor i],[class*=related i],[class*=recommend i],[class*=comment i],[id*=comment i]";
  const MAX_ELEMENTS = 600;
  const MIN_CHARS = 25;

  function visible(element) {
    return typeof element.checkVisibility !== "function"
      || element.checkVisibility({ opacityProperty: true, visibilityProperty: true, contentVisibilityAuto: false });
  }

  // Text of an element without the parts that must not be read.
  function textOf(element, limit) {
    const walker = element.ownerDocument.createTreeWalker(element, 5 /* elements and text */, {
      acceptNode: (node) => (node.nodeType === 1 && node.matches(skipped) ? 2 /* reject subtree */ : 1)
    });
    let text = "";
    while (text.length < limit && walker.nextNode()) {
      if (walker.currentNode.nodeType === 3) text += walker.currentNode.nodeValue.slice(0, limit);
      else if (walker.currentNode.tagName === "BR") text += " ";
    }
    return text.replace(/\s+/g, " ").trim();
  }

  helpers.excerpt = (document, limit) => {
    if (!document.body || !(limit > 0)) return "";
    const root = document.querySelector("main,[role=main]") ?? document.querySelector("article") ?? document.body;
    const parts = [];
    const seen = new Set();
    let length = 0;
    let count = 0;
    for (const element of root.querySelectorAll("p,li,blockquote,pre,dd,figcaption,yt-formatted-string,[itemprop=description]")) {
      if (++count > MAX_ELEMENTS || length >= limit) break;
      if (element.closest(skipped) || !visible(element)) continue;
      const text = textOf(element, limit);
      // Short pieces are mostly labels and links. Repeated ones add nothing.
      if (text.length < MIN_CHARS || seen.has(text)) continue;
      seen.add(text);
      parts.push(text);
      length += text.length + 1;
    }
    let result = parts.join(" ").slice(0, limit);
    if (/[\uD800-\uDBFF]$/.test(result)) result = result.slice(0, -1);
    return result.trimEnd();
  };

  // A visible password field marks a login page. Only its presence is checked.
  helpers.hasPasswordField = (document) =>
    [...document.querySelectorAll("input[type=password i]")].slice(0, 20).some(visible);
})();
