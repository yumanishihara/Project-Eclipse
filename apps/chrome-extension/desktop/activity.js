// Reports which websites with a daily limit are in use. Only identifiers of limits that the
// user created are sent, never an address, and nothing at all while no website has a limit.
//
// "In use" means: the selected tab of the window that has the focus. Incognito windows count
// like others, so both share one limit. The desktop application counts the time, so a missing
// report counts nothing.
import { matchesPattern } from "./matching.js";

const INTERVAL_MS = 5000; // The desktop application forgets a report after 12 seconds.
const DEBOUNCE_MS = 100;

export function createActivity({ connection, enforcement }) {
  let timer = null;
  let running = 0;

  const limits = () => (enforcement.connected() ? enforcement.policy().limits : []);

  async function inUse() {
    try {
      const [tab] = await chrome.tabs.query({ active: true, lastFocusedWindow: true });
      if (!tab?.url) return [];
      const window = await chrome.windows.get(tab.windowId);
      if (!window.focused || window.state === "minimized") return [];
      return limits().filter(({ pattern }) => matchesPattern(pattern, tab.url)).map(({ id }) => id);
    } catch {
      return []; // Closed meanwhile.
    }
  }

  async function report() {
    const id = ++running;
    if (!limits().length) return;
    const ids = await inUse();
    if (id !== running || !limits().length) return; // A newer report is on its way.
    connection.request("activity", { limits: ids }).catch(() => {});
    schedule(INTERVAL_MS);
  }

  function schedule(delay) {
    clearTimeout(timer);
    timer = setTimeout(() => { void report(); }, delay);
  }

  return { report, changed: () => schedule(DEBOUNCE_MS) };
}
