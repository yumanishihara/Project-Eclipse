// The indicator and the blocking overlay, in a closed shadow root.
//
// All text is set with textContent. The page can neither read the overlay nor the
// keys typed into it.
(() => {
  const helpers = globalThis.EclipseAssessment ??= {};
  const styles = `
    :host { all: initial !important; position: fixed !important; z-index: 2147483647 !important; }
    :host([data-kind=cover]) { inset: 0 !important; }
    :host([data-kind=note]) { right: 16px !important; bottom: 16px !important; }
    * { box-sizing: border-box; margin: 0; font-family: system-ui, sans-serif; }
    .cover { position: absolute; inset: 0; overflow: auto; display: grid; place-items: center; padding: 24px; background: #f4f4f4; color: #171717; font-size: 16px; line-height: 1.6; }
    .card { width: 100%; max-width: 36rem; padding: 28px; border: 1px solid #d9d9d9; border-radius: 16px; background: #fff; }
    .brand { font-size: 14px; font-weight: 600; color: #595959; }
    h1 { font-size: 28px; font-weight: 600; line-height: 1.2; margin: 8px 0 12px; }
    .actions { display: flex; flex-wrap: wrap; gap: 12px; margin-top: 24px; }
    button { font: inherit; font-weight: 600; min-height: 44px; padding: 8px 18px; border-radius: 10px; border: 1px solid #171717; background: #171717; color: #fff; cursor: pointer; }
    button.plain { background: transparent; border-color: #d9d9d9; color: #171717; }
    button:disabled { opacity: .6; cursor: default; }
    button:focus-visible, textarea:focus-visible { outline: 3px solid #1a73e8; outline-offset: 2px; }
    form { margin-top: 24px; }
    [hidden] { display: none !important; }
    label { display: block; font-weight: 600; margin-bottom: 6px; }
    textarea { width: 100%; min-height: 88px; font: inherit; padding: 10px; border: 1px solid #8a8a8a; border-radius: 10px; background: #fff; color: #171717; resize: vertical; }
    .result { margin-top: 16px; font-weight: 600; }
    .note { max-width: 320px; padding: 10px 16px; border: 1px solid #d9d9d9; border-radius: 12px; background: #fff; color: #171717; font-size: 14px; line-height: 1.4; box-shadow: 0 2px 12px rgb(0 0 0 / .2); }
    @media (prefers-color-scheme: dark) {
      .cover { background: #101010; color: #f5f5f5; }
      .card, .note { background: #1b1b1b; border-color: #3a3a3a; color: #f5f5f5; }
      .brand { color: #b3b3b3; }
      button { background: #f5f5f5; border-color: #f5f5f5; color: #171717; }
      button.plain { background: transparent; border-color: #3a3a3a; color: #f5f5f5; }
      button:focus-visible, textarea:focus-visible { outline-color: #8ab4f8; }
      textarea { background: #101010; color: #f5f5f5; border-color: #777; }
    }`;

  const TITLES = { strict: "This website is blocked", limit: "This website is blocked for today", gate: "Your focus session is waiting", waiting: "This page is paused" };

  helpers.createOverlay = (document, { onDispute, onOpen }) => {
    const view = document.defaultView;
    let host = null;
    let root = null;
    let kind = "none"; // "none", "note", "assessing" or "blocked"
    let noteTimer = null;
    let observer = null;
    let overflow = null;

    // Keys typed into the overlay must not reach the page. This script runs before the
    // page's scripts, so its listener comes first. Typing itself still works.
    for (const type of ["keydown", "keypress", "keyup", "beforeinput", "input", "paste", "copy", "cut", "compositionstart", "compositionupdate", "compositionend"]) {
      view.addEventListener(type, (event) => { if (host && event.target === host) event.stopImmediatePropagation(); }, true);
    }

    function pause(media) {
      try { media.pause(); } catch { /* Some players refuse. */ }
    }

    // Players often start the next video by themselves behind the overlay.
    view.addEventListener("play", (event) => { if (kind === "blocked") pause(event.target); }, true);

    function element(tag, text, className) {
      const node = document.createElement(tag);
      if (text !== undefined) node.textContent = text;
      if (className) node.className = className;
      return node;
    }

    function clear() {
      clearTimeout(noteTimer);
      observer?.disconnect();
      observer = null;
      host?.remove();
      host = root = null;
      if (overflow !== null) document.documentElement.style.overflow = overflow;
      overflow = null;
      kind = "none";
    }

    function mount(next, content) {
      clear();
      if (!document.documentElement) return;
      kind = next;
      host = element("div");
      host.dataset.kind = next === "note" ? "note" : "cover";
      root = host.attachShadow({ mode: "closed" });
      root.append(element("style", styles), content);
      document.documentElement.append(host);
      if (next !== "note") {
        overflow = document.documentElement.style.overflow;
        document.documentElement.style.overflow = "hidden";
        // Some frameworks replace the whole document while loading.
        let restored = 0;
        observer = new view.MutationObserver(() => {
          if (host && !host.isConnected && restored++ < 20) document.documentElement.append(host);
        });
        observer.observe(document.documentElement, { childList: true });
      }
    }

    function card(title, text) {
      const cover = element("div", undefined, "cover");
      const inner = element("div", undefined, "card");
      inner.setAttribute("role", "dialog");
      inner.setAttribute("aria-label", title);
      inner.append(element("p", "Eclipse", "brand"), element("h1", title), element("p", text));
      cover.append(inner);
      return { cover, inner };
    }

    function note(text, milliseconds) {
      const box = element("div", text, "note");
      box.setAttribute("role", "status");
      mount("note", box);
      if (milliseconds) noteTimer = setTimeout(() => { if (kind === "note") clear(); }, milliseconds);
    }

    return {
      clear,
      note,
      kind: () => kind,
      assessing(display) {
        if (display === "overlay") mount("assessing", card("Checking this page", "Eclipse compares this page with your current tasks.").cover);
        else if (display === "indicator") note("Eclipse is checking this page…");
        else clear();
      },
      blocked({ message, assessmentId, source }) {
        const { cover, inner } = card(TITLES[source] ?? "This page is blocked", message);
        const actions = element("div", undefined, "actions");
        const back = element("button", "Go back");
        back.type = "button";
        back.addEventListener("click", (event) => {
          if (!event.isTrusted) return;
          if (view.history.length > 1) view.history.back();
          else view.location.replace("about:blank");
        });
        actions.append(back);
        if (source === "gate") {
          const eclipse = element("button", "Open Eclipse");
          eclipse.type = "button";
          eclipse.addEventListener("click", (event) => { if (event.isTrusted) void onOpen(); });
          actions.prepend(eclipse);
        }
        inner.append(actions);
        if (assessmentId) {
          const open = element("button", "This page is relevant", "plain");
          open.type = "button";
          const form = element("form");
          form.hidden = true;
          const label = element("label", "How does this page help with your task?");
          label.htmlFor = "explanation";
          const input = element("textarea");
          input.id = "explanation";
          input.maxLength = 500;
          input.required = true;
          const row = element("div", undefined, "actions");
          const submit = element("button", "Check again");
          submit.type = "submit";
          row.append(submit);
          const result = element("p", undefined, "result");
          result.setAttribute("role", "status");
          form.append(label, input, row, result);
          open.addEventListener("click", () => {
            open.hidden = true;
            form.hidden = false;
            input.focus();
          });
          form.addEventListener("submit", async (event) => {
            event.preventDefault();
            const explanation = input.value.trim();
            if (!event.isTrusted || !explanation || submit.disabled) return;
            submit.disabled = true;
            result.textContent = "Checking your explanation…";
            const outcome = await onDispute(assessmentId, explanation);
            submit.disabled = false;
            result.textContent = outcome.message;
          });
          actions.append(open);
          inner.append(form);
        } else if (source === "strict") {
          inner.append(element("p", "You can change your blocklist in the Eclipse application."));
        } else if (source === "limit") {
          inner.append(element("p", "You can change your limits in the Eclipse application."));
        }
        mount("blocked", cover);
        back.focus({ preventScroll: true });
        document.querySelectorAll("video,audio").forEach(pause);
        // A full-screen element would cover the overlay.
        if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
      }
    };
  };
})();
