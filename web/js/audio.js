import { $ } from "./ui.js";

export function createAudio(player) {
  let audio, speaker, gain, settingUp, audioBlocked = false;
  function volume() {
    const n = Number($("volume").value);
    $("level").textContent = n + "%";
    $("volume").style.setProperty("--level", n + "%");
    if (gain) gain.gain.setTargetAtTime($("mute").checked ? 0 : n / 100, audio.currentTime, .008);
  }
  $("volume").oninput = volume;
  $("mute").onchange = volume;
  async function setupAudio() {
    if (!audio.audioWorklet) throw Error("AudioWorklet unavailable");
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
        try { await audio.audioWorklet.addModule(candidate); loaded = true; break; }
        catch (e) { last = e; }
      }
      if (!loaded) throw last;
    } finally { URL.revokeObjectURL(url); }
    speaker = new AudioWorkletNode(audio, "nes-speaker", { numberOfInputs: 0, outputChannelCount: [1] });
    gain = audio.createGain();
    volume();
    speaker.connect(gain).connect(audio.destination);
    init();
  }
  async function unlockAudio() {
    if (audioBlocked || (speaker && audio.state === "running")) return;
    try {
      audio ??= new AudioContext({ latencyHint: "interactive" });
      // Issue resume inside the activation event, before awaiting module loading.
      const resume = audio.state === "running" ? undefined : audio.resume();
      settingUp ??= setupAudio();
      await Promise.all([resume, settingUp]);
    } catch {
      audioBlocked = true;
      $("audio-note").textContent = "Audio unavailable here (当前环境无法播放声音)";
      // Not before the click that brought us here is over: the note moves the
      // buttons below it, and the click would miss.
      setTimeout(() => { $("audio-note").hidden = false; }, 400);
    }
  }
  function sendAudio(mute = false) {
    if (!speaker) return;
    const { wasm } = player;
    const n = wasm.audio_take();
    if (mute || !n || audio.state !== "running") return;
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
