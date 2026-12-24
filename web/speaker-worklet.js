// AudioWorklet ring-buffer speaker for claude-nes. The worklet owns its ring:
// prime about 55 ms before playback and discard the oldest samples if a catch-up
// burst overfills it. scripts/build-web.mjs also embeds this file in the page,
// for players that cannot load it by URL.
//
// The game runs by the page's clock and the sound card by its own, which differ
// by some millionths. Play up to 0.5% faster or slower, by the average fill, so
// that the ring neither overflows nor runs dry (the desktop player does the
// same). It stays about as full as at the start, 55 ms: with less, a short stall
// of the page is heard more often.
class Speaker extends AudioWorkletProcessor {
  constructor() {
    super();
    this.ring = new Float32Array(Math.ceil(sampleRate * .1));
    this.prime = Math.ceil(sampleRate * .055);
    this.last = this.bridge = 0;
    this.clear();
    this.port.onmessage = ({ data }) => {
      if (data === "flush") { this.clear(); return; }
      const size = this.ring.length;
      const src = data.subarray(Math.max(0, data.length - size));
      const tail = Math.min(src.length, size - this.write);
      this.ring.set(src.subarray(0, tail), this.write);
      this.ring.set(src.subarray(tail), 0);
      this.write = (this.write + src.length) % size;
      const lost = this.count + src.length - size;
      if (lost > 0) this.cut = true;
      this.count = Math.min(size, this.count + src.length);
    };
  }
  clear() {
    this.write = this.count = this.phase = 0;
    this.primed = false;
    this.cut = true;
  }
  process(_, outputs) {
    const out = outputs[0][0];
    if (!out) return true;
    const { ring, prime } = this, size = ring.length;
    if (!this.primed && this.count >= prime) {
      this.primed = this.cut = true;
      this.fill = prime;
    }
    // Averaged over about a second, so that single frames do not bend the pitch.
    if (this.primed) this.fill += (this.count - this.fill) * out.length / sampleRate;
    const drift = Math.max(-.005, Math.min(.005, (this.fill / prime - 1) * .01));
    const fade = 1 - 1 / (sampleRate * .003);
    for (let i = 0; i < out.length; i++) {
      let value = 0;
      if (this.primed && this.count < 4) {
        this.primed = false;
        this.cut = true;
      }
      if (this.primed) {
        // Cubic (Catmull-Rom) between the middle two of four samples.
        const at = this.write - this.count + size, t = this.phase;
        const a = ring[at % size], b = ring[(at + 1) % size], c = ring[(at + 2) % size], d = ring[(at + 3) % size];
        value = b + t / 2 * (c - a + t * (2 * a - 5 * b + 4 * c - d + t * (3 * (b - c) + d - a)));
        this.phase += 1 + drift;
        const whole = Math.floor(this.phase);
        this.phase -= whole;
        this.count -= whole;
      }
      // Wherever the sound breaks off or starts, slide over from the last sample
      // in a few milliseconds instead of jumping, which would click.
      if (this.cut) { this.bridge = this.last - value; this.cut = false; }
      this.last = out[i] = value + this.bridge;
      this.bridge *= fade;
      if (Math.abs(this.bridge) < 1e-6) this.bridge = 0;
    }
    return true;
  }
}
registerProcessor("nes-speaker", Speaker);
