// Buttons held down by keys or fingers, each press with an id of its own. One
// can begin and end between two frames, when the finger is quick or the page
// busy, and a game that is busy itself does not look at the controller in every
// frame. So a press stays down until the game has looked, unless that takes
// longer than anybody holds a button for a tap.
//
// `shown` counts the frames so far, `seen` says that the game has looked.
export function isOver(shown, seen) {
  return shown > 0 && seen || shown >= 6;
}

export function createPresses() {
  const held = new Map(), fresh = new Map(); // Fresh: { bits, shown }.
  return {
    // Also for a finger that slides to another button.
    press(id, bits) {
      if (!held.has(id)) fresh.set(id, { bits, shown: 0 });
      else if (fresh.has(id)) fresh.get(id).bits = bits;
      held.set(id, bits);
    },
    release(id) { held.delete(id); },
    // The browser took the finger for something else: not a tap.
    cancel(id) { held.delete(id); fresh.delete(id); },
    // For the next frames. `seen`: the game has looked since the last time.
    look(seen = true) {
      let bits = this.held();
      for (const [id, press] of fresh) {
        if (isOver(press.shown, seen)) fresh.delete(id);
        else {
          press.shown++;
          bits |= press.bits;
        }
      }
      return bits;
    },
    held: () => [...held.values()].reduce((bits, more) => bits | more, 0),
    // Taps from a time in which the game did not run.
    forgetTaps() { fresh.clear(); },
    clear() { held.clear(); fresh.clear(); }
  };
}
