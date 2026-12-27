// Shows how long the current session lasts. Websites can embed this page in a frame,
// so the information appears only when Chrome shows this page in a tab of its own.
if (globalThis.top === globalThis.self) {
  chrome.runtime.sendMessage({ type: "GET_DESKTOP_STATUS" }).then((status) => {
    if (status?.ok !== true || !status.sessionActive) return;
    document.getElementById("session").textContent = status.sessionEndsAt === null
      ? "A focus session is active."
      : `Your focus session ends at ${new Date(status.sessionEndsAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })}.`;
  }).catch(() => {});
}
