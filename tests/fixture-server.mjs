import { createServer } from "node:http";
import { readFile } from "node:fs/promises";

// Manual-only loopback fixture server. No browsing data is collected or logged.
const fixture = new URL("fixtures/extraction.html", import.meta.url);
const v2Fixture = new URL("fixtures/extraction-v2.html", import.meta.url);
const panelFixture = new URL("fixtures/sidepanel.html", import.meta.url);
const server = createServer(async (request, response) => {
  try {
    const path = new URL(request.url, "http://127.0.0.1:8765").pathname;
    if (path === "/favicon.ico") {
      response.writeHead(204).end();
      return;
    }
    response.writeHead(200, { "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store" });
    response.end(path === "/empty" ? "<!doctype html><html lang=\"en\"><title></title><body></body></html>"
      : await readFile(path === "/p4" || path.startsWith("/p4/") ? panelFixture
        : path === "/v2" || path.startsWith("/v2/") ? v2Fixture : fixture));
  } catch {
    response.destroy();
  }
});
server.listen(8765, "127.0.0.1", () => {
  console.log("Synthetic Eclipse fixture: http://127.0.0.1:8765/ (Ctrl+C to stop)");
});
