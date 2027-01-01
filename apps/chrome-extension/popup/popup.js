// The switch of versions before the desktop application managed all blocking. It is shown only
// while it is on or its state is unknown, so that nobody loses protection without noticing.
const section = document.getElementById("legacy-blocking");
const move = document.getElementById("move");
const toggle = document.getElementById("blocking");
const status = document.getElementById("status");
const error = document.getElementById("error");
const retry = document.getElementById("retry");
let busy = false;
let confirmed = null;

async function request(message) {
  const response = await chrome.runtime.sendMessage(message);
  if (!response?.ok || typeof response.blockingEnabled !== "boolean") {
    const actual = response?.actualState;
    throw new Error(response?.error
      ? `${response.error}${actual ? ` Installed rule state: ${actual}.` : ""}`
      : "Unable to contact the blocking controller. Retry to verify state.");
  }
  return response.blockingEnabled;
}

function showError(message) {
  error.textContent = message;
  error.hidden = false;
}

function render() {
  section.hidden = confirmed === false && error.hidden;
  move.hidden = confirmed !== true;
  move.disabled = busy;
  toggle.checked = confirmed === true;
  toggle.disabled = busy || confirmed === null;
  retry.hidden = confirmed !== null;
  retry.disabled = busy;
  status.textContent = confirmed === null ? "Blocking state unknown" : confirmed ? "Blocking enabled" : "Blocking disabled";
}

async function synchronize(change) {
  if (busy) return;
  busy = true;
  toggle.disabled = true;
  retry.disabled = true;
  move.disabled = true;
  // Do not present the user's tentative checkbox value as a confirmed change.
  toggle.checked = confirmed === true;
  status.textContent = change === undefined ? "Loading..." : "Updating...";
  try {
    confirmed = await request(change ?? { type: "GET_BLOCKING_STATE" });
    if (change !== undefined) {
      error.textContent = "";
      error.hidden = true;
    }
  } catch (failure) {
    confirmed = null;
    showError(failure.message);
    // Exactly one recovery query, even if the popup lost the original acknowledgement.
    try {
      confirmed = await request({ type: "GET_BLOCKING_STATE" });
    } catch {
      confirmed = null;
    }
  } finally {
    busy = false;
    render();
  }
}

toggle.addEventListener("change", () => synchronize({ type: "SET_BLOCKING_ENABLED", enabled: toggle.checked }));
move.addEventListener("click", () => synchronize({ type: "MOVE_BLOCKING" }));
retry.addEventListener("click", () => synchronize());
window.addEventListener("focus", () => synchronize());
synchronize();
