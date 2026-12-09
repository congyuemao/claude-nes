// AudioWorklet ring-buffer speaker for claude-nes. The worklet owns its ring:
// prime about 55 ms before playback, keep at most 75 ms, and discard the oldest
// samples if a catch-up burst overfills it. scripts/build-web.mjs also embeds
// this file in the page, for players that cannot load it by URL.
class Speaker extends AudioWorkletProcessor {
  constructor() {
    super();
    this.ring = new Float32Array(Math.ceil(sampleRate * .075));
    this.prime = Math.ceil(sampleRate * .055);
    this.clear();
    this.port.onmessage = ({ data }) => {
      if (data === "flush") { this.clear(); return; }
      const src = data.subarray(Math.max(0, data.length - this.ring.length));
      const tail = Math.min(src.length, this.ring.length - this.write);
      this.ring.set(src.subarray(0, tail), this.write);
      this.ring.set(src.subarray(tail), 0);
      this.write = (this.write + src.length) % this.ring.length;
      this.count = Math.min(this.ring.length, this.count + src.length);
    };
  }
  clear() { this.write = 0; this.count = 0; this.primed = false; }
  process(_, outputs) {
    const out = outputs[0][0];
    if (!out) return true;
    out.fill(0);
    if (this.count >= this.prime) this.primed = true;
    if (!this.primed) return true;
    const n = Math.min(this.count, out.length);
    const start = (this.write - this.count + this.ring.length) % this.ring.length;
    const tail = Math.min(n, this.ring.length - start);
    out.set(this.ring.subarray(start, start + tail));
    out.set(this.ring.subarray(0, n - tail), tail);
    this.count -= n;
    if (n < out.length) this.primed = false;
    return true;
  }
}
registerProcessor("nes-speaker", Speaker);
