(() => {
  const toggle = document.getElementById("extraction");
  const status = document.getElementById("extraction-status");
  const error = document.getElementById("extraction-error");
  const retry = document.getElementById("extraction-retry");
  let busy = false;
  let confirmed = null;

  async function request(message) {
    const response = await chrome.runtime.sendMessage(message);
    if (response?.ok !== true || typeof response.extractionEnabled !== "boolean") {
      throw new Error("Unconfirmed extraction state");
    }
    return response.extractionEnabled;
  }

  function render() {
    toggle.checked = confirmed === true;
    toggle.disabled = busy || confirmed === null;
    retry.hidden = confirmed !== null;
    retry.disabled = busy;
    status.textContent = confirmed === null
      ? "Extraction state unknown"
      : confirmed ? "Extraction enabled" : "Extraction disabled";
  }

  async function synchronize(enabled) {
    if (busy) return;
    // Only a confirmed state permits a user mutation; unknown is not OFF.
    if (enabled !== undefined && confirmed === null) {
      toggle.checked = false;
      return;
    }
    busy = true;
    toggle.disabled = true;
    retry.disabled = true;
    toggle.checked = confirmed === true;
    status.textContent = enabled === undefined ? "Loading..." : "Updating...";
    try {
      confirmed = await request(enabled === undefined
        ? { type: "GET_EXTRACTION_STATE" }
        : { type: "SET_EXTRACTION_ENABLED", enabled });
      if (enabled !== undefined) {
        error.textContent = "";
        error.hidden = true;
      }
    } catch {
      confirmed = null;
      // Never display worker or transport errors that might contain page data.
      error.textContent = "Unable to verify page extraction. Retry to check its state.";
      error.hidden = false;
      try {
        confirmed = await request({ type: "GET_EXTRACTION_STATE" });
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
})();
