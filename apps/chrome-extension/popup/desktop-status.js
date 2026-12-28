(() => {
  const session = document.getElementById("desktop-session");
  const detail = document.getElementById("desktop-detail");
  const open = document.getElementById("desktop-open");
  const error = document.getElementById("desktop-error");
  const AI = {
    off: "AI page checks are off.",
    noModel: "AI is unavailable: no model is selected.",
    noRuntime: "AI is unavailable: the llama.cpp runtime is missing.",
    idle: "AI is available. The model loads when it is needed.",
    loading: "The AI model is loading.",
    ready: "AI is ready.",
    suspended: "AI is paused because the computer is short of resources.",
    failed: "AI is unavailable because of an error. Open Eclipse for details."
  };

  function remaining(end) {
    const minutes = Math.max(0, Math.ceil((end - Date.now()) / 60000));
    const hours = Math.floor(minutes / 60);
    return hours ? `${hours} h ${minutes % 60} min` : `${minutes} min`;
  }

  function render(status) {
    if (status?.ok !== true) {
      session.textContent = "Status unavailable";
      detail.textContent = "";
    } else if (status.connection !== "connected") {
      session.textContent = { host_missing: "Desktop application not found", connecting: "Connecting to Eclipse..." }[status.connection] ?? "Eclipse is not running";
      detail.textContent = status.strictHeld
        ? "The blocklist of your last session stays active for a limited time."
        : status.connection === "host_missing" ? "Install or start the Eclipse desktop application, then reopen this popup." : "Pages are not checked.";
    } else {
      session.textContent = !status.sessionActive ? "No active session"
        : status.sessionEndsAt === null ? "Session active, no end time" : `Session active, ${remaining(status.sessionEndsAt)} left`;
      const tasks = status.sessionActive && !status.hasTasks ? "Add a task in Eclipse to check pages. " : "";
      detail.textContent = `${tasks}${AI[status.ai?.phase] ?? "AI state unknown."}`;
    }
    open.hidden = status?.connection === "host_missing";
  }

  async function refresh() {
    render(await chrome.runtime.sendMessage({ type: "GET_DESKTOP_STATUS" }).catch(() => null));
  }

  open.addEventListener("click", async () => {
    open.disabled = true;
    const response = await chrome.runtime.sendMessage({ type: "OPEN_DESKTOP" }).catch(() => null);
    open.disabled = false;
    error.hidden = response?.ok === true;
    error.textContent = response?.ok === true ? "" : "Eclipse could not be opened. Start it from the Windows Start menu.";
  });

  refresh();
  // The popup closes as soon as it loses focus, so this timer is short-lived.
  setInterval(refresh, 1000);
})();
