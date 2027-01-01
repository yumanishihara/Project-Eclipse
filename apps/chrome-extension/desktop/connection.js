// The connection to the Eclipse desktop application through Chrome Native Messaging.
// An open port keeps the service worker alive. Nothing here logs message content.

const HOST = "com.project_eclipse.host";
const VERSION = 1;
const RETRY_MS = [1000, 5000, 15000, 60000];

export class DesktopError extends Error {
  constructor(code, message) {
    super(message);
    this.code = code;
  }
}

export function createConnection({ onPolicy, onStatus }) {
  let port = null;
  let nextId = 1;
  let attempt = 0;
  let timer = null;
  // "connecting", "connected", "desktop_offline", "host_missing", "incompatible" (another
  // protocol version) or "policy_invalid" (the previous rules stay for a limited time)
  let status = "connecting";
  const pending = new Map();

  function setStatus(value) {
    if (status === value) return;
    status = value;
    onStatus(value);
  }

  function settle(id, action) {
    const entry = pending.get(id);
    if (!entry) return; // A late answer to a request that already timed out.
    pending.delete(id);
    clearTimeout(entry.timer);
    action(entry);
  }

  function rejectAll(code) {
    for (const id of [...pending.keys()]) {
      settle(id, ({ reject }) => reject(new DesktopError(code, "The connection to Eclipse was lost.")));
    }
  }

  function receive(message) {
    if (!message || typeof message !== "object") return;
    if (message.v !== VERSION || message.error?.code === "unsupported_version") {
      setStatus("incompatible");
      rejectAll("incompatible");
      return;
    }
    if (message.event === "host") {
      // The host is running. "connected" follows with the first policy.
      if (message.payload?.desktop !== true) {
        setStatus("desktop_offline");
        rejectAll("desktop_unavailable");
      }
    } else if (message.event === "policy") {
      attempt = 0;
      setStatus(onPolicy(message.payload) === false ? "policy_invalid" : "connected");
    } else if (typeof message.replyTo === "string") {
      settle(message.replyTo, ({ resolve, reject }) => {
        if (message.ok === true) resolve(message.payload);
        else reject(new DesktopError(String(message.error?.code ?? "failed"), String(message.error?.message ?? "The request failed.")));
      });
    }
  }

  function connect() {
    clearTimeout(timer);
    timer = null;
    if (port) return;
    let opened;
    try { opened = chrome.runtime.connectNative(HOST); }
    catch { return disconnected("host_missing"); }
    port = opened;
    opened.onMessage.addListener((message) => { if (port === opened) receive(message); });
    opened.onDisconnect.addListener(() => {
      const reason = chrome.runtime.lastError?.message ?? "";
      if (port !== opened) return;
      port = null;
      disconnected(/not found|forbidden|not allowed/i.test(reason) ? "host_missing" : "desktop_offline");
    });
  }

  function disconnected(reason) {
    setStatus(reason);
    rejectAll("desktop_unavailable");
    // The worker may be suspended before a long timer fires. An alarm in the
    // enforcement module and every page visit also call connect().
    timer = setTimeout(connect, RETRY_MS[Math.min(attempt, RETRY_MS.length - 1)]);
    attempt += 1;
  }

  function request(type, payload = {}, timeoutMs = 5000) {
    connect();
    if (!port) return Promise.reject(new DesktopError("desktop_unavailable", "Eclipse is not running."));
    const id = String(nextId++);
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(() => settle(id, (entry) => entry.reject(new DesktopError("timeout", "Eclipse did not answer in time."))), timeoutMs);
      pending.set(id, { resolve, reject, timer: timeout });
      try { port.postMessage({ v: VERSION, id, type, payload }); }
      catch { settle(id, (entry) => entry.reject(new DesktopError("desktop_unavailable", "The connection to Eclipse was lost."))); }
    });
  }

  return { connect, request, status: () => status };
}
