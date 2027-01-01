// What differs between browsers. Everything else in this extension is the same for all of them.
//
// Chromium identifies each document. Firefox does not in every version, so there a random name
// that the content script chose for itself takes its place. It only tells documents of one tab
// apart. The tab, the frame, the address and the kind of window always come from the browser.
const chromium = () => chrome.runtime.getURL("").startsWith("chrome-extension:");
const own = (value) => typeof value === "string" && /^[0-9a-f]{32}$/.test(value);

// The document that sent a message, or null if it cannot be relied on.
export function documentOf(sender, message) {
  if (typeof sender.documentId === "string") {
    return sender.documentLifecycle === "active" || (!chromium() && sender.documentLifecycle === undefined) ? sender.documentId : null;
  }
  return !chromium() && own(message.document) ? message.document : null;
}

// An address as a page sees its own one. The browser reports two parts that it hides from the
// page: the text a link points to (":~:", common in search results), and a name with a password.
function visible(address) {
  if (!URL.canParse(address)) return null;
  const url = new URL(address);
  url.username = url.password = "";
  url.hash = url.hash.split(":~:")[0];
  return url.href.replace(/#$/, "");
}

// Whether the frame still shows the document of the sender at the same address.
export function sameDocument(frame, sender, sourceUrl) {
  if (!frame || (frame.url !== sourceUrl && (visible(frame.url) ?? "") !== visible(sourceUrl))) return false;
  return frame.documentId === sender.documentId && (chromium() ? typeof frame.documentId === "string" : true);
}

// Options that reach only one document, where the browser supports it.
export const toDocument = (documentId) => (typeof documentId === "string" ? { documentId, frameId: 0 } : { frameId: 0 });
