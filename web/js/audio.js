import { $ } from "./ui.js";

export function createAudio(player) {
  let audio, speaker, gain, settingUp, telling, failures = 0, notBefore = 0;
  function volume() {
    const n = Number($("volume").value);
    $("level").textContent = n + "%";
    $("volume").style.setProperty("--level", n + "%");
    if (gain) gain.gain.setTargetAtTime($("mute").checked ? 0 : n / 100, audio.currentTime, .008);
  }
  $("volume").oninput = volume;
  $("mute").onchange = volume;
  volume(); // Firefox keeps the slider where it was over a reload.
  // Gives `context` its loudspeaker.
  async function setupAudio(context) {
    // The speaker lives in speaker-worklet.js; the build also embeds its text in
    // the page. Hosted multi-file builds load the file (works under strict CSPs);
    // the single-file build, and pages that can't fetch it, use blob: or data: URLs.
    const source = $("speaker-worklet")?.textContent ?? "";
    const url = URL.createObjectURL(new Blob([source], { type: "text/javascript" }));
    const candidates = $("nes-wasm") ? [] : ["speaker-worklet.js"];
    if (source) candidates.push(url, "data:text/javascript," + encodeURIComponent(source));
    try {
      let loaded = false, last;
      for (const candidate of candidates) {
        try { await context.audioWorklet.addModule(candidate); loaded = true; break; }
        catch (e) { last = e; }
      }
      if (!loaded) throw last;
    } finally { URL.revokeObjectURL(url); }
    if (context !== audio) return; // Given up meanwhile.
    const node = new AudioWorkletNode(context, "nes-speaker", { numberOfInputs: 0, outputChannelCount: [1] });
    const knob = context.createGain();
    node.connect(knob).connect(context.destination);
    speaker = node;
    gain = knob;
    volume();
    init();
  }
  function giveUp() {
    const context = audio;
    audio = speaker = gain = settingUp = undefined;
    try { context?.close().catch(() => {}); } catch { /* Closed already. */ }
  }
  // Not before the click that brought us here is over: the note moves the
  // buttons below it, and the click would miss.
  function tell(broken) {
    clearTimeout(telling);
    if (broken) $("audio-note").textContent = "Audio unavailable here (当前环境无法播放声音)";
    telling = setTimeout(() => { $("audio-note").hidden = !broken; }, 400);
  }
  // Every press of a key or button comes here until there is sound: browsers
  // don't allow any before the first one. What goes wrong may do so only once,
  // as when a sound card is busy or a file doesn't arrive, so the next press
  // tries again, but after a few failures only now and then.
  async function unlockAudio() {
    if (audio?.state === "closed") giveUp(); // By the browser.
    if (speaker && audio.state === "running" || performance.now() < notBefore) return;
    let context;
    try {
      if (typeof AudioContext === "undefined") throw Error("No sound here");
      context = audio ??= new AudioContext({ latencyHint: "interactive" });
      if (!context.audioWorklet) throw Error("AudioWorklet unavailable");
      // Issue resume inside the activation event, before awaiting module loading.
      const resume = context.state === "running" ? undefined : context.resume();
      settingUp ??= setupAudio(context);
      await Promise.all([resume, settingUp]);
      if (context !== audio) return;
      failures = 0;
      tell(false);
    } catch {
      if (context !== audio) return; // Another press has seen to it.
      const hopeless = typeof AudioContext === "undefined" || context && !context.audioWorklet;
      giveUp();
      failures++;
      notBefore = hopeless ? Infinity : failures < 4 ? 0 : performance.now() + 10000;
      tell(true);
    }
  }
  function sendAudio(mute = false) {
    const { wasm } = player;
    const n = wasm.audio_take(); // Even if nobody hears them: the core keeps them all.
    if (mute || !n || !speaker || audio.state !== "running") return;
    const samples = new Float32Array(wasm.memory.buffer, wasm.audio_ptr(), n).slice();
    speaker.port.postMessage(samples, [samples.buffer]);
  }
  document.addEventListener("pointerdown", unlockAudio, { capture: true });
  document.addEventListener("pointerup", unlockAudio, { capture: true });
  document.addEventListener("keydown", unlockAudio, { capture: true });

  function init() {
    if (speaker) player.wasm?.audio_init(audio.sampleRate);
  }
  function flush() {
    speaker?.port.postMessage("flush");
  }
  return { init, flush, sendAudio, unlockAudio };
}
