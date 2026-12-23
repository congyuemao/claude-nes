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
