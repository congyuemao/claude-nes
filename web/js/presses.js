// Buttons held down by keys or fingers, each press with an id of its own. One
// can begin and end between two looks of the game, when the finger is quick or
// the page busy. Such a tap counts at the next look, and only there.
export function createPresses() {
  const held = new Map(), fresh = new Map();
  const all = presses => [...presses.values()].reduce((bits, more) => bits | more, 0);
  return {
    // Also for a finger that slides to another button.
    press(id, bits) {
      if (!held.has(id) || fresh.has(id)) fresh.set(id, bits);
      held.set(id, bits);
    },
    release(id) { held.delete(id); },
    // The browser took the finger for something else: not a tap.
    cancel(id) { held.delete(id); fresh.delete(id); },
    look() {
      const bits = all(held) | all(fresh);
      fresh.clear();
      return bits;
    },
    held: () => all(held),
    // Taps from a time in which the game did not run.
    forgetTaps() { fresh.clear(); },
    clear() { held.clear(); fresh.clear(); }
  };
}
