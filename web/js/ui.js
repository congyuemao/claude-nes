export function $(id) {
  return document.getElementById(id);
}

export function focusScreen() {
  $("screen").focus({ preventScroll: true });
}

export function error(title, cause) {
  $("error-title").textContent = title;
  $("error-text").textContent = cause.message || String(cause);
  $("error").hidden = false;
}

// A yes-or-no question over the page; closing it means no. Not confirm(): a
// sandboxed frame answers that with no before anyone has seen it.
export function ask(text, chinese, yes) {
  const dialog = $("question");
  $("question-text").textContent = text;
  $("question-text-zh").textContent = chinese;
  $("question-yes").textContent = yes;
  return new Promise(resolve => {
    dialog.returnValue = "no";
    dialog.onclose = () => resolve(dialog.returnValue === "yes");
    dialog.showModal();
    $("question-no").focus();
  });
}
