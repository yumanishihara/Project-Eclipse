(() => {
  const session = document.getElementById("desktop-session");
  const detail = document.getElementById("desktop-detail");
  const page = document.getElementById("desktop-page");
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

  // Whether this page was really checked, and by what.
  function describePage(value, status) {
    const result = value?.blocked ? "blocked" : "allowed";
    switch (value?.state) {
      case "checked": return `This page: checked by AI and ${result}.`;
      case "pending": return "This page: being checked.";
      case "unchecked": return `This page: not checked. ${value.message}`;
      case "failed": return `This page: the check failed, so it is allowed. ${value.message}`;
      case "strict": return "This page: blocked by your blocklist, without AI.";
      case "limit": return "This page: blocked, because your time for this website is used up for today.";
      case "gate": return "This page: waiting, because a scheduled session needs your task.";
      case "whitelist": return "This page: allowed by your whitelist, without AI.";
      case "privacy": case "private": return "This page: private, so it is not read or checked.";
      case "override": return "This page: allowed after your explanation.";
      case "unreachable": return "This page: not checked. It was opened before Eclipse was ready, or Chrome does not allow access. Reload it.";
      case "unsupported": return "This page: cannot be checked, because it is not a website.";
      case "rule": return "This page: blocked by your blocklist or a used-up daily limit. In Incognito windows Chrome shows its own message for this.";
      default: return status.sessionActive ? "This page: not checked." : "";
    }
  }

  function remaining(end) {
    const minutes = Math.max(0, Math.ceil((end - Date.now()) / 60000));
    const hours = Math.floor(minutes / 60);
    return hours ? `${hours} h ${minutes % 60} min` : `${minutes} min`;
  }

  function render(status) {
    if (status?.ok !== true) {
      session.textContent = "Status unavailable";
      detail.textContent = "";
      page.textContent = "";
    } else if (status.connection !== "connected") {
      session.textContent = {
        host_missing: "Desktop application not found", connecting: "Connecting to Eclipse...",
        incompatible: "Eclipse and this extension have different versions", policy_invalid: "Eclipse sent settings this extension cannot use"
      }[status.connection] ?? "Eclipse is not running";
      detail.textContent = status.strictHeld
        ? "The blocklist of your last session stays active for a limited time."
        : status.limitHeld ? "Used-up daily limits stay active for a limited time."
        : status.connection === "host_missing" ? "Install or start the Eclipse desktop application, then reopen this popup." : "Pages are not checked.";
    } else {
      session.textContent = status.gate ? "A scheduled session is waiting for your task" : !status.sessionActive ? "No active session"
        : status.sessionEndsAt === null ? "Session active" : `Session active, ${remaining(status.sessionEndsAt)} left`;
      const tasks = status.sessionActive && !status.hasTasks ? "Add a task in Eclipse to check pages. " : "";
      detail.textContent = `${tasks}${AI[status.ai?.phase] ?? "AI state unknown."}`;
    }
    if (status?.ok === true) {
      const lines = [status.connection === "connected" ? describePage(status.page, status) : ""];
      if (status.rulesOk === false) lines.push("Chrome did not accept the blocklist rules. Eclipse keeps trying.");
      if (status.incognitoAccess === false) {
        lines.push("Incognito windows are not covered: nothing is checked, blocked or counted there. To change this, open chrome://extensions, choose Details for Project Eclipse and turn on Allow in Incognito. Then reload open pages.");
      } else if (status.page?.incognito) {
        lines.push("Incognito windows follow the same rules as others. Eclipse saves nothing about their pages.");
      }
      page.textContent = lines.filter(Boolean).join(" ");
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
