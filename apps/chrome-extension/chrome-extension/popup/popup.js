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
  toggle.checked = confirmed === true;
  toggle.disabled = busy || confirmed === null;
  retry.hidden = confirmed !== null;
  retry.disabled = busy;
  status.textContent = confirmed === null ? "Blocking state unknown" : confirmed ? "Blocking enabled" : "Blocking disabled";
}

async function synchronize(enabled) {
  if (busy) return;
  busy = true;
  toggle.disabled = true;
  retry.disabled = true;
  // Do not present the user's tentative checkbox value as a confirmed change.
  toggle.checked = confirmed === true;
  status.textContent = enabled === undefined ? "Loading..." : "Updating...";
  try {
    confirmed = await request(enabled === undefined
      ? { type: "GET_BLOCKING_STATE" }
      : { type: "SET_BLOCKING_ENABLED", enabled });
    if (enabled !== undefined) {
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

toggle.addEventListener("change", () => synchronize(toggle.checked));
retry.addEventListener("click", () => synchronize());
window.addEventListener("focus", () => synchronize());
synchronize();
