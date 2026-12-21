// jsdom has no modal dialog. This stands in for the browser's: showModal opens, close closes and
// fires "close", Escape fires "cancel". The headless browser check exercises the real one.
if (typeof HTMLDialogElement !== "undefined" && !("showModal" in HTMLDialogElement.prototype && typeof HTMLDialogElement.prototype.showModal === "function")) {
  HTMLDialogElement.prototype.showModal = function showModal(this: HTMLDialogElement) {
    this.setAttribute("open", "");
  };
  HTMLDialogElement.prototype.close = function close(this: HTMLDialogElement) {
    if (!this.hasAttribute("open")) return;
    this.removeAttribute("open");
    this.dispatchEvent(new Event("close"));
  };
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    const open = document.querySelector("dialog[open]");
    open?.dispatchEvent(new Event("cancel", { cancelable: true }));
  });
}
