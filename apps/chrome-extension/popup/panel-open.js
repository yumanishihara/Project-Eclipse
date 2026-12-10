(() => {
  const button = document.getElementById("open-side-panel");
  const error = document.getElementById("panel-open-error");
  let windowId = null;
  let pending = false;

  function showError() {
    error.textContent = "Unable to open the side panel. Try reopening the popup.";
    error.hidden = false;
  }

  button.addEventListener("click", async () => {
    if (windowId === null || pending) return;
    pending = true;
    button.disabled = true;
    error.textContent = "";
    error.hidden = true;
    try {
      // Keep the API call in the click's user-activation stack.
      await chrome.sidePanel.open({ windowId });
    } catch {
      showError();
    } finally {
      pending = false;
      button.disabled = false;
    }
  });

  async function initialize() {
    button.disabled = true;
    try {
      const current = await chrome.windows.getCurrent();
      if (!Number.isInteger(current?.id) || current.id < 0) {
        showError();
        return;
      }
      windowId = current.id;
      button.disabled = false;
    } catch {
      showError();
    }
  }

  initialize();
})();
