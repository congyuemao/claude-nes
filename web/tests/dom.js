// As much of a page as the input and sound code asks for.
export function createPage() {
  const elements = new Map();
  const get = id => {
    // The parts that only the single-file build has.
    if (id === "nes-wasm" || id === "speaker-worklet") return null;
    if (!elements.has(id)) {
      elements.set(id, Object.assign(new EventTarget(), {
        style: { setProperty() {} }, dataset: {}, value: "0", hidden: true, focus() {}, querySelectorAll: () => [],
        setPointerCapture(pointer) { this.captured = pointer; },
        hasPointerCapture(pointer) { return this.captured === pointer; },
        getBoundingClientRect: () => ({ left: 0, top: 0, width: 100, height: 100 })
      }));
    }
    return elements.get(id);
  };
  globalThis.document = Object.assign(new EventTarget(), { getElementById: get });
  globalThis.window = new EventTarget();
  return get;
}
