import assert from "node:assert/strict";
import test from "node:test";
import { createConnection } from "../../apps/chrome-extension/desktop/connection.js";

function setup(t, accept) {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const ports = [];
  const log = { policies: [], statuses: [] };
  globalThis.chrome = { runtime: { lastError: undefined, connectNative() {
    const port = { sent: [], onMessage: { addListener(f) { port.receive = f; } }, onDisconnect: { addListener(f) { port.drop = f; } }, postMessage(m) { port.sent.push(m); } };
    ports.push(port);
    return port;
  } } };
  t.after(() => { delete globalThis.chrome; });
  const connection = createConnection({ onPolicy: accept ?? ((value) => log.policies.push(value)), onStatus: (value) => log.statuses.push(value) });
  return { ports, log, connection };
}

test("requests are matched to their answers in any order", async (t) => {
  const { ports, connection } = setup(t);
  connection.connect();
  connection.connect();
  assert.equal(ports.length, 1);
  const first = connection.request("get_policy");
  const second = connection.request("preflight", { page: {} });
  const [a, b] = ports[0].sent;
  assert.deepEqual([a.v, a.type, b.type], [1, "get_policy", "preflight"]);
  ports[0].receive({ v: 1, replyTo: b.id, ok: true, payload: "second" });
  ports[0].receive({ v: 1, replyTo: "unknown", ok: true, payload: "ignored" });
  ports[0].receive({ v: 1, replyTo: a.id, ok: false, error: { code: "superseded", message: "Old." } });
  assert.equal(await second, "second");
  await assert.rejects(first, { code: "superseded", message: "Old." });
});

test("messages of another version or type are not used", (t) => {
  const { ports, log, connection } = setup(t);
  connection.connect();
  for (const message of [null, "x", { v: 1, event: "other" }]) ports[0].receive(message);
  assert.deepEqual(log, { policies: [], statuses: [] });
  ports[0].receive({ v: 2, event: "policy", payload: {} });
  assert.deepEqual(log, { policies: [], statuses: ["incompatible"] });
});

test("an invalid policy is reported instead of a working connection", (t) => {
  const { ports, connection } = setup(t, () => false);
  connection.connect();
  ports[0].receive({ v: 1, event: "policy", payload: {} });
  assert.equal(connection.status(), "policy_invalid");
});

test("a request without an answer ends", async (t) => {
  const { connection } = setup(t);
  const request = connection.request("get_policy", {}, 1000);
  t.mock.timers.tick(1000);
  await assert.rejects(request, { code: "timeout" });
});

test("the connection reports its state and is restored with growing delays", async (t) => {
  const { ports, log, connection } = setup(t);
  connection.connect();
  ports[0].receive({ v: 1, event: "policy", payload: { revision: 1 } });
  const pending = connection.request("get_policy");
  ports[0].receive({ v: 1, event: "host", payload: { desktop: false } });
  await assert.rejects(pending, { code: "desktop_unavailable" });
  chrome.runtime.lastError = { message: "Specified native messaging host not found." };
  ports[0].drop();
  t.mock.timers.tick(999);
  assert.equal(ports.length, 1);
  t.mock.timers.tick(1);
  assert.equal(ports.length, 2);
  ports[1].drop();
  t.mock.timers.tick(4999);
  assert.equal(ports.length, 2);
  t.mock.timers.tick(1);
  ports[2].receive({ v: 1, event: "policy", payload: { revision: 2 } });
  ports[1].receive({ v: 1, event: "policy", payload: { revision: 99 } }); // A closed port has no say.
  assert.deepEqual(log.policies.map(({ revision }) => revision), [1, 2]);
  assert.deepEqual(log.statuses, ["connected", "desktop_offline", "host_missing", "connected"]);
});
