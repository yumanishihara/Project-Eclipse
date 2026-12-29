// Matches a page with an entry of a website list. The desktop application has the same
// function in core/src/rules.rs; tests/fixtures/url-matching.json keeps both equal.
//
// - A domain also covers its subdomains. The scheme, port, query and fragment do not matter.
// - A path covers itself and everything below it. It ends at the end of the address or at a
//   character that Chrome treats as a separator, so "/shorts" does not match "/shortsale".
// - Letter case does not matter.
export function matchesPattern(pattern, address) {
  let url;
  try { url = new URL(address); } catch { return false; }
  if (!/^https?:$/.test(url.protocol)) return false;
  const slash = pattern.indexOf("/");
  const domain = slash < 0 ? pattern : pattern.slice(0, slash);
  const host = url.hostname.toLowerCase().replace(/\.+$/, "");
  if (host !== domain && !host.endsWith(`.${domain}`)) return false;
  if (slash < 0) return true;
  const prefix = pattern.slice(slash);
  const path = url.pathname.toLowerCase();
  return path.startsWith(prefix) && !/^[a-z0-9_.%-]/.test(path.slice(prefix.length));
}
