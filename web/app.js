// Bumping this makes browsers that cached an older build fetch the new one.
import init, * as wasm from "./pkg/i82_client.js?v=356";

const canvas = document.getElementById("i82-canvas");
const splash = document.getElementById("boot-splash");
const bootStatus = document.getElementById("boot-status");
const mobileOverlay = document.getElementById("mobile-controls");
const dirInput = document.getElementById("file-picker-dir");
const msaInput = document.getElementById("file-picker-msa");

// A laptop with a touchscreen gets the buttons only once somebody touches it.
const canTouch = "ontouchstart" in window || navigator.maxTouchPoints > 0;
let isTouchDevice =
  window.matchMedia?.("(pointer: coarse)").matches ||
  (canTouch && !window.matchMedia?.("(any-pointer: fine)").matches);

const IMA_INDEX_TABLE = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];
const IMA_STEP_TABLE = [
  7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31,
  34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143,
  157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658,
  724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024,
  3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899,
  15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

function decodeImaAdpcmWavToPcm16(bytes) {
  if (!bytes || bytes.length < 44) return bytes;
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (dv.getUint32(0, false) !== 0x52494646 || dv.getUint32(8, false) !== 0x57415645) return bytes;
  let fmtTag = 0, channels = 1, sampleRate = 22050, blockAlign = 0, bits = 0;
  let dataOff = -1, dataLen = 0, pos = 12;
  while (pos + 8 <= bytes.length) {
    const id = dv.getUint32(pos, false);
    const sz = dv.getUint32(pos + 4, true);
    const body = pos + 8;
    if (id === 0x666d7420 && body + 16 <= bytes.length) {
      fmtTag = dv.getUint16(body, true);
      channels = dv.getUint16(body + 2, true);
      sampleRate = dv.getUint32(body + 4, true);
      blockAlign = dv.getUint16(body + 12, true);
      bits = dv.getUint16(body + 14, true);
    } else if (id === 0x64617461) {
      dataOff = body;
      dataLen = Math.min(sz, bytes.length - body);
      break;
    }
    pos = body + sz + (sz & 1);
  }
  if (fmtTag !== 0x0011 || bits !== 4 || channels !== 1 || blockAlign < 4 || dataOff < 0) return bytes;
  const samples = [];
  const end = dataOff + dataLen;
  for (let bOff = dataOff; bOff + 4 <= end; bOff += blockAlign) {
    const bEnd = Math.min(bOff + blockAlign, end);
    let pred = dv.getInt16(bOff, true);
    let idx = Math.max(0, Math.min(88, bytes[bOff + 2]));
    samples.push(pred);
    for (let i = bOff + 4; i < bEnd; i += 1) {
      const byte = bytes[i];
      for (let shift = 0; shift < 8; shift += 4) {
        const nib = (byte >> shift) & 0x0f;
        const step = IMA_STEP_TABLE[idx];
        let diff = step >> 3;
        if (nib & 1) diff += step >> 2;
        if (nib & 2) diff += step >> 1;
        if (nib & 4) diff += step;
        pred = nib & 8 ? pred - diff : pred + diff;
        if (pred > 32767) pred = 32767;
        else if (pred < -32768) pred = -32768;
        idx = Math.max(0, Math.min(88, idx + IMA_INDEX_TABLE[nib]));
        samples.push(pred);
      }
    }
  }
  const pcmLen = samples.length * 2;
  const out = new Uint8Array(44 + pcmLen);
  const odv = new DataView(out.buffer);
  odv.setUint32(0, 0x52494646, false);
  odv.setUint32(4, 36 + pcmLen, true);
  odv.setUint32(8, 0x57415645, false);
  odv.setUint32(12, 0x666d7420, false);
  odv.setUint32(16, 16, true);
  odv.setUint16(20, 1, true);
  odv.setUint16(22, 1, true);
  odv.setUint32(24, sampleRate, true);
  odv.setUint32(28, sampleRate * 2, true);
  odv.setUint16(32, 2, true);
  odv.setUint16(34, 16, true);
  odv.setUint32(36, 0x64617461, false);
  odv.setUint32(40, pcmLen, true);
  for (let i = 0; i < samples.length; i += 1) {
    odv.setInt16(44 + i * 2, samples[i], true);
  }
  return out;
}

const webAudio = {
  ctx: null,
  buffers: new Map(),
  loading: new Map(),
  missing: new Set(),
  retryAt: new Map(),
  localFiles: new Map(),
  localFolderMounted: false,
  noticeDismissed: false,
  loops: new Map(),
  positional: new Map(),
  activeVoices: new Set(),
  activeByKey: new Map(),
  voAudio: null,
  voObjectUrl: null,
  voSeq: 0,
  musicEl: null,
  musicPlayer: null,
  musicObjectUrl: null,
  musicIsLocal: false,
  currentTrack: 0,
  creditsVoice: null,
  creditsCancelled: false,
};

function getAudioNoticeElements() {
  let box = document.getElementById("audio-notice");
  let text = document.getElementById("audio-notice-text");
  if (!box && document.body) {
    box = document.createElement("div");
    box.id = "audio-notice";
    box.setAttribute("role", "status");
    text = document.createElement("span");
    text.id = "audio-notice-text";
    const close = document.createElement("button");
    close.id = "audio-notice-close";
    close.type = "button";
    close.textContent = "x";
    box.append(text, close);
    document.body.appendChild(box);
  }
  const closeBtn = document.getElementById("audio-notice-close");
  if (closeBtn && !closeBtn.dataset.bound) {
    closeBtn.dataset.bound = "1";
    closeBtn.addEventListener("click", () => {
      webAudio.noticeDismissed = true;
      box?.classList.remove("is-visible");
    });
  }
  return { box, text };
}

function showAudioNotice(message) {
  if (webAudio.noticeDismissed) return;
  const { box, text } = getAudioNoticeElements();
  if (!box || !text) return;
  text.textContent = message;
  box.classList.add("is-visible");
}

function hideAudioNotice() {
  const box = document.getElementById("audio-notice");
  box?.classList.remove("is-visible");
}

async function readLocalAudioBytes(key) {
  const localFile = webAudio.localFiles.get(key);
  if (localFile) {
    return new Uint8Array(await localFile.arrayBuffer());
  }
  // Unpacked ZFS members (e.g. wav.zfs) live in WASM's overlay provider.
  if (typeof wasm.read_overlay_file === "function") {
    const bytes = wasm.read_overlay_file(key);
    if (bytes && bytes.length > 0) return bytes;
  }
  return null;
}

function onLocalFilesMounted(sawZfs) {
  webAudio.localFolderMounted = true;
  webAudio.noticeDismissed = false;
  webAudio.missing.clear();
  webAudio.retryAt.clear();
  hideAudioNotice();
  if (webAudio.musicEl && !webAudio.musicIsLocal) {
    webAudio.musicEl.pause();
    webAudio.musicEl = null;
    webAudio.currentTrack = 0;
  }
  if (sawZfs && typeof wasm.read_overlay_file !== "function") {
    showAudioNotice(
      "Audio unavailable from .zfs archives: this WASM build lacks read_overlay_file. Rebuild web/pkg or supply loose .wav/.ogg files.",
    );
  }
}

function ensureAudioContext() {
  if (!webAudio.ctx) {
    const Ctx = window.AudioContext || window.webkitAudioContext;
    if (Ctx) webAudio.ctx = new Ctx();
  }
  if (webAudio.ctx?.state === "suspended") {
    webAudio.ctx.resume().catch(() => {});
  }
}

window.addEventListener("pointerdown", () => {
  ensureAudioContext();
  canvas?.focus({ preventScroll: true });
}, { passive: true });

// A finger going down is not a "tap" to the browser; lifting it is.
for (const type of ["pointerup", "touchend", "click"]) {
  window.addEventListener(type, ensureAudioContext, { passive: true });
}

// An iPhone only lets the game start music and voices on players that a tap has started once.
const SILENCE = "data:audio/wav;base64,UklGRnQAAABXQVZFZm10IBAAAAABAAEAQB8AAEAfAAABAAgAZGF0YVAAAACAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgA==";
function unlockPlayers() {
  for (const name of ["voAudio", "musicPlayer"]) {
    if (webAudio[name]) continue;
    webAudio[name] = new Audio(SILENCE);
    webAudio[name].play().catch(() => {});
  }
}
for (const type of ["touchend", "click"]) {
  window.addEventListener(type, unlockPlayers, { passive: true });
}

// The audio loop stops with the page, so a hidden tab would drone on forever.
document.addEventListener("visibilitychange", () => {
  const ctx = webAudio.ctx;
  const line = webAudio.voLine ? webAudio.voAudio : null;
  if (document.hidden) {
    releaseTouch();
    ctx?.suspend().catch(() => {});
    webAudio.musicEl?.pause();
    if (line && !line.paused) {
      line.pause();
      webAudio.voHeld = true;
    }
  } else {
    ctx?.resume().catch(() => {});
  }
});

window.addEventListener("keydown", (e) => {
  ensureAudioContext();
  if (e.key === "Escape" && !e.repeat) {
    e.preventDefault();
    e.stopImmediatePropagation();
    wasm.press_shell_escape?.();
  }
}, { capture: true });

async function loadWavBuffer(rawKey) {
  const key = (rawKey || "").trim().toLowerCase();
  if (!key || webAudio.missing.has(key)) return null;
  if (performance.now() < (webAudio.retryAt.get(key)?.at ?? 0)) return null;
  if (webAudio.buffers.has(key)) return webAudio.buffers.get(key);
  if (webAudio.loading.has(key)) return webAudio.loading.get(key);
  const p = (async () => {
    let downloaded = false;
    try {
      let raw = await readLocalAudioBytes(key);
      if (!raw) {
        let resp = await fetch(`/assets/file/${encodeURIComponent(key)}`);
        if (!resp.ok) resp = await fetch(`/assets/vo/${encodeURIComponent(key)}`);
        if (!resp.ok && (resp.status >= 500 || resp.status === 429)) {
          throw new Error(`HTTP ${resp.status}`);
        }
        if (!resp.ok) {
          webAudio.missing.add(key);
          console.warn(`[open82 audio] Missing audio asset ${key} (HTTP ${resp.status})`);
          if (webAudio.buffers.size === 0) {
            showAudioNotice(
              webAudio.localFolderMounted
                ? `Audio unavailable: "${key}" was not found in the selected folder (expected wav.zfs / Data/VO/*.wav) or asset server.`
                : `Audio unavailable: asset server did not serve "${key}". Pick your local Interstate '82 folder for sound.`,
            );
          }
          return null;
        }
        raw = new Uint8Array(await resp.arrayBuffer());
      }
      downloaded = true;
      const pcm = decodeImaAdpcmWavToPcm16(raw);
      const copy = pcm.buffer.slice(pcm.byteOffset, pcm.byteOffset + pcm.byteLength);
      const buf = await webAudio.ctx.decodeAudioData(copy);
      webAudio.buffers.set(key, buf);
      hideAudioNotice();
      return buf;
    } catch (err) {
      // A dropped connection or a restarting server is worth another try; a broken file is not.
      const tries = (webAudio.retryAt.get(key)?.tries ?? 0) + 1;
      if (downloaded || tries > 8) webAudio.missing.add(key);
      else webAudio.retryAt.set(key, { tries, at: performance.now() + 3000 * tries });
      console.warn(`[open82 audio] Failed to load audio ${key}:`, err);
      if (webAudio.buffers.size === 0) {
        showAudioNotice(
          webAudio.localFolderMounted
            ? `Audio unavailable: failed to load "${key}" from the selected folder (${err?.message || err}).`
            : `Audio unavailable: could not fetch "${key}" (${err?.message || err}). Pick your local Interstate '82 folder for sound.`,
        );
      }
      return null;
    } finally {
      webAudio.loading.delete(key);
    }
  })();
  webAudio.loading.set(key, p);
  return p;
}

function stopLoopSlot(slotName) {
  const cur = webAudio.loops.get(slotName);
  if (!cur) return;
  webAudio.loops.delete(slotName);
  try {
    const now = webAudio.ctx?.currentTime ?? 0;
    cur.gain.gain.cancelScheduledValues(now);
    cur.gain.gain.setTargetAtTime(0.0001, now, 0.03);
    cur.src.stop(now + 0.12);
  } catch {}
}

function syncLoopVoice(slotName, wavName, vol, pitch = 1.0) {
  const ctx = webAudio.ctx;
  const key = (wavName || "").trim().toLowerCase();
  const effVol = Math.max(0, Math.min(1, Number(vol) || 0));
  const cur = webAudio.loops.get(slotName);
  if (!ctx || ctx.state !== "running" || !key || effVol <= 0.003 || webAudio.missing.has(key)) {
    if (cur) stopLoopSlot(slotName);
    return;
  }
  const now = ctx.currentTime;
  const targetPitch = Math.max(0.25, Math.min(2.6, Number(pitch) || 1.0));
  if (cur && cur.wav === key) {
    cur.gain.gain.setTargetAtTime(effVol, now, 0.03);
    cur.src.playbackRate.setTargetAtTime(targetPitch, now, 0.04);
    return;
  }
  const buf = webAudio.buffers.get(key);
  if (!buf) {
    loadWavBuffer(key);
    return;
  }
  if (cur) stopLoopSlot(slotName);
  const src = ctx.createBufferSource();
  const gain = ctx.createGain();
  src.buffer = buf;
  src.loop = true;
  src.playbackRate.setValueAtTime(targetPitch, now);
  gain.gain.setValueAtTime(0.0001, now);
  gain.gain.setTargetAtTime(effVol, now, 0.025);
  src.connect(gain);
  gain.connect(ctx.destination);
  src.start(now);
  webAudio.loops.set(slotName, { wav: key, src, gain });
}

function stopPositionalVoice(id) {
  const v = webAudio.positional.get(id);
  if (!v) return;
  webAudio.positional.delete(id);
  try {
    const now = webAudio.ctx?.currentTime ?? 0;
    v.gain.gain.cancelScheduledValues(now);
    v.gain.gain.setTargetAtTime(0.0001, now, 0.03);
    v.src.stop(now + 0.11);
  } catch {}
}

function syncPositionalVoices(voices, muted) {
  const ctx = webAudio.ctx;
  if (!ctx || ctx.state !== "running" || muted || !Array.isArray(voices) || voices.length === 0) {
    for (const id of Array.from(webAudio.positional.keys())) stopPositionalVoice(id);
    return;
  }
  const now = ctx.currentTime;
  const seen = new Set();
  for (const item of voices) {
    if (!item?.id || !item?.wav) continue;
    const id = String(item.id);
    const key = String(item.wav).trim().toLowerCase();
    const effVol = Math.max(0, Math.min(1, Number(item.vol) || 0));
    if (!key || effVol <= 0.003 || webAudio.missing.has(key)) continue;
    seen.add(id);
    const targetPitch = Math.max(0.25, Math.min(2.5, Number(item.pitch) || 1.0));
    const targetPan = Math.max(-0.95, Math.min(0.95, Number(item.pan) || 0.0));
    const cur = webAudio.positional.get(id);
    if (cur && cur.wav === key) {
      cur.gain.gain.setTargetAtTime(effVol, now, 0.035);
      cur.src.playbackRate.setTargetAtTime(targetPitch, now, 0.045);
      if (cur.panner) cur.panner.pan.setTargetAtTime(targetPan, now, 0.04);
      continue;
    }
    const buf = webAudio.buffers.get(key);
    if (!buf) {
      loadWavBuffer(key);
      continue;
    }
    if (cur) stopPositionalVoice(id);
    const src = ctx.createBufferSource();
    const gain = ctx.createGain();
    src.buffer = buf;
    src.loop = true;
    src.playbackRate.setValueAtTime(targetPitch, now);
    gain.gain.setValueAtTime(0.0001, now);
    gain.gain.setTargetAtTime(effVol, now, 0.03);
    src.connect(gain);
    let panner = null;
    if (typeof ctx.createStereoPanner === "function") {
      panner = ctx.createStereoPanner();
      panner.pan.setValueAtTime(targetPan, now);
      gain.connect(panner);
      panner.connect(ctx.destination);
    } else {
      gain.connect(ctx.destination);
    }
    src.start(now);
    webAudio.positional.set(id, { wav: key, src, gain, panner });
  }
  for (const id of Array.from(webAudio.positional.keys())) {
    if (!seen.has(id)) stopPositionalVoice(id);
  }
}

function stopCreditsAudio() {
  const cur = webAudio.creditsVoice;
  if (!cur) return;
  webAudio.creditsVoice = null;
  try {
    const now = webAudio.ctx?.currentTime ?? 0;
    cur.gain.gain.cancelScheduledValues(now);
    cur.gain.gain.setTargetAtTime(0.0001, now, 0.04);
    cur.src.stop(now + 0.14);
  } catch {}
}

function playCreditsWav(volume = 0.65, wav = "credits.wav") {
  stopCreditsAudio();
  const ctx = webAudio.ctx;
  if (!ctx || ctx.state !== "running" || webAudio.missing.has(wav)) return;
  const buf = webAudio.buffers.get(wav);
  if (!buf) {
    loadWavBuffer(wav).then((b) => {
      if (b && !webAudio.creditsCancelled) playCreditsWav(volume, wav);
    });
    return;
  }
  const rawVol = Number(volume);
  const effVol = Math.max(0, Math.min(1, Number.isFinite(rawVol) ? rawVol : 0.65));
  if (effVol <= 0.004) return;
  const now = ctx.currentTime;
  const src = ctx.createBufferSource();
  const gain = ctx.createGain();
  src.buffer = buf;
  gain.gain.setValueAtTime(effVol, now);
  src.connect(gain);
  gain.connect(ctx.destination);
  const voice = { src, gain };
  webAudio.creditsVoice = voice;
  src.onended = () => {
    if (webAudio.creditsVoice === voice) webAudio.creditsVoice = null;
  };
  src.start(now);
}

function playOneShotWav(wav, volume = 0.75, pan = 0, rate = 1) {
  const ctx = webAudio.ctx;
  const key = (wav || "").trim().toLowerCase();
  if (!ctx || ctx.state !== "running" || !key || webAudio.missing.has(key)) return;
  const buf = webAudio.buffers.get(key);
  if (!buf) {
    // A sound that arrives long after its moment is worse than none.
    const asked = performance.now();
    loadWavBuffer(key).then((b) => {
      if (b && performance.now() - asked < 300) playOneShotWav(key, volume, pan, rate);
    });
    return;
  }
  if (webAudio.activeVoices.size >= 24) return;
  const kc = webAudio.activeByKey.get(key) || 0;
  // As in the original: at most two copies of one sound (0x101eefae).
  if (kc >= 2) return;
  const rawVol = Number(volume);
  const effVol = Math.max(0, Math.min(1, Number.isFinite(rawVol) ? rawVol : 0.75));
  if (effVol <= 0.004) return;
  const now = ctx.currentTime;
  const src = ctx.createBufferSource();
  const gain = ctx.createGain();
  src.buffer = buf;
  src.playbackRate.value = rate;
  gain.gain.setValueAtTime(effVol, now);
  src.connect(gain);
  const clampedPan = Number.isFinite(pan) ? Math.max(-1, Math.min(1, pan)) : 0;
  if (Math.abs(clampedPan) > 0.02 && typeof ctx.createStereoPanner === "function") {
    const panner = ctx.createStereoPanner();
    panner.pan.setValueAtTime(clampedPan, now);
    gain.connect(panner);
    panner.connect(ctx.destination);
  } else {
    gain.connect(ctx.destination);
  }
  webAudio.activeVoices.add(src);
  webAudio.activeByKey.set(key, kc + 1);
  src.onended = () => {
    webAudio.activeVoices.delete(src);
    const n = (webAudio.activeByKey.get(key) || 1) - 1;
    if (n <= 0) webAudio.activeByKey.delete(key);
    else webAudio.activeByKey.set(key, n);
  };
  src.start(now);
}

// `line` numbers a mission line. The game waits for its length, so it is always reported.
async function playVoClip(clipName, vol = 0.8, line = 0) {
  const clean = String(clipName || "").split(/[\\/]/).pop()?.trim() || "";
  if (!clean) return;
  const rawVol = Number(vol);
  const effVol = Math.max(0, Math.min(1, Number.isFinite(rawVol) ? rawVol : 0.8));
  if (effVol <= 0.004 && !line) return;
  const seq = ++webAudio.voSeq;
  const key = clean.toLowerCase();
  const localRaw = await readLocalAudioBytes(key);
  if (seq !== webAudio.voSeq) return;
  if (!webAudio.voAudio) webAudio.voAudio = new Audio();
  webAudio.voAudio.pause();
  webAudio.voAudio.volume = effVol;
  webAudio.voLine = line;
  webAudio.voHeld = false;
  const report = (seconds) => {
    if (line && seq === webAudio.voSeq) wasm.report_voice_length?.(line, seconds);
  };
  webAudio.voAudio.onloadedmetadata = () => {
    if (Number.isFinite(webAudio.voAudio.duration)) report(webAudio.voAudio.duration);
  };
  webAudio.voAudio.onended = () => report(0);
  webAudio.voAudio.onerror = () => report(0);
  if (webAudio.voObjectUrl) {
    URL.revokeObjectURL(webAudio.voObjectUrl);
    webAudio.voObjectUrl = null;
  }
  if (localRaw) {
    const pcm = decodeImaAdpcmWavToPcm16(localRaw);
    const url = URL.createObjectURL(new Blob([pcm], { type: "audio/wav" }));
    webAudio.voObjectUrl = url;
    webAudio.voAudio.src = url;
  } else {
    webAudio.voAudio.src = `/assets/vo/${encodeURIComponent(clean)}`;
  }
  webAudio.voAudio.play().catch((err) => {
    // Without a length the scene would wait out its long timeout in silence.
    if (err?.name !== "AbortError") report(0);
    console.warn(`[open82 audio] Failed to play VO ${clean}:`, err);
    if (!localRaw && webAudio.buffers.size === 0) {
      showAudioNotice(
        webAudio.localFolderMounted
          ? `Audio unavailable: voice clip "${clean}" was not found in the selected folder or asset server.`
          : `Audio unavailable: could not load voice clip "${clean}". Pick your local Interstate '82 folder for sound.`,
      );
    }
  });
}

function exportSave() {
  const text = wasm.export_save?.();
  if (!text) {
    alert("There is nothing saved in this browser yet.");
    return;
  }
  const url = URL.createObjectURL(new Blob([text], { type: "application/json" }));
  const link = document.createElement("a");
  link.href = url;
  link.download = `open82-save-${new Date().toISOString().slice(0, 10)}.json`;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

function importSave() {
  const input = document.createElement("input");
  input.type = "file";
  input.accept = ".json,application/json";
  input.onchange = async () => {
    const file = input.files?.[0];
    if (!file) return;
    try {
      if (file.size > 1_000_000) throw "This is not an Open82 save file.";
      const text = await file.text();
      const what = wasm.describe_save(text);
      if (confirm(`Replace the progress in this browser with this save file?\n\n${what}`)) {
        wasm.import_save(text);
      }
    } catch (err) {
      alert(typeof err === "string" ? err : `The save file could not be read: ${err}`);
    }
  };
  input.click();
}

setInterval(() => {
  if (!window.__open82WasmExports) return;
  const request = wasm.take_save_request?.();
  if (request === 1) exportSave();
  if (request === 2) importSave();
}, 100);

function syncMusicTrack(trackNum, pausedOrMuted, musicVol = 0.35) {
  if (!trackNum || trackNum <= 0 || pausedOrMuted || musicVol <= 0.005) {
    if (webAudio.musicEl && !webAudio.musicEl.paused) webAudio.musicEl.pause();
    return;
  }
  const num = String(trackNum).padStart(2, "0");
  if (webAudio.currentTrack !== trackNum || !webAudio.musicEl) {
    // The menu's soundtrack and the level's music each go on where they were.
    const resumeAt = webAudio.parkedMusic?.track === trackNum ? webAudio.parkedMusic.time : 0;
    if (webAudio.musicEl && webAudio.currentTrack) {
      webAudio.parkedMusic = { track: webAudio.currentTrack, time: webAudio.musicEl.currentTime };
    }
    webAudio.currentTrack = trackNum;
    if (webAudio.musicEl) webAudio.musicEl.pause();
    if (webAudio.musicObjectUrl) {
      URL.revokeObjectURL(webAudio.musicObjectUrl);
      webAudio.musicObjectUrl = null;
    }
    const trackKey = `track${num}.ogg`;
    const localFile = webAudio.localFiles.get(trackKey);
    let src = `/assets/file/Track${num}.ogg`;
    let isLocal = false;
    if (localFile) {
      webAudio.musicObjectUrl = URL.createObjectURL(localFile);
      src = webAudio.musicObjectUrl;
      isLocal = true;
    } else if (typeof wasm.read_overlay_file === "function") {
      const bytes = wasm.read_overlay_file(trackKey);
      if (bytes && bytes.length > 0) {
        webAudio.musicObjectUrl = URL.createObjectURL(new Blob([bytes], { type: "audio/ogg" }));
        src = webAudio.musicObjectUrl;
        isLocal = true;
      }
    }
    webAudio.musicIsLocal = isLocal;
    webAudio.musicPlayer ??= new Audio();
    webAudio.musicEl = webAudio.musicPlayer;
    webAudio.musicEl.loop = true;
    webAudio.musicEl.onerror = () => {
      if (!isLocal && (webAudio.buffers.size === 0 || wasm.is_shell_menu_open?.())) {
        showAudioNotice(
          webAudio.localFolderMounted
            ? `Audio unavailable: music Track${num}.ogg was not found in the selected folder or asset server.`
            : `Audio unavailable: could not load Track${num}.ogg. Pick your local Interstate '82 folder for sound.`,
        );
      }
    };
    webAudio.musicEl.src = src;
    webAudio.musicEl.currentTime = resumeAt;
  }
  webAudio.musicEl.volume = Math.max(0, Math.min(1, Number(musicVol) || 0.35));
  if (webAudio.ctx?.state === "running" && webAudio.musicEl.paused) {
    webAudio.musicEl.play().catch(() => {});
  }
}

function tickAudioFrame() {
  requestAnimationFrame(tickAudioFrame);
  try {
    const audioRunning = Boolean(webAudio.ctx && webAudio.ctx.state === "running");
    let sfxScale = 1.0;
    let speechScale = 1.0;
    let muted = false;
    const stRaw = wasm.get_audio_state_json?.();
    if (stRaw) {
      const st = JSON.parse(stRaw);
      muted = Boolean(st.muted);
      const menuOpen = wasm.is_shell_menu_open?.() ?? false;
      const silenceLoops = muted || menuOpen || !audioRunning;
      sfxScale = Number.isFinite(st.sfxVol) ? Math.max(0, Math.min(1.5, st.sfxVol / 0.65)) : 1.0;
      speechScale = Number.isFinite(st.speechVol) ? st.speechVol / 0.65 : 1.0;
      syncLoopVoice("engine", st.engineWav, silenceLoops ? 0 : st.engineVol * sfxScale, st.enginePitch || 1.0);
      syncLoopVoice("skid", st.skidWav, silenceLoops ? 0 : st.skidVol * sfxScale, 1.0);
      syncLoopVoice("roadNoise", st.roadWav, silenceLoops ? 0 : st.roadVol * sfxScale, st.roadPitch || 1.0);
      syncLoopVoice("ambient", st.ambientWav, silenceLoops ? 0 : st.ambientVol * sfxScale, 1.0);
      syncLoopVoice("sticky", st.stickyWav, silenceLoops ? 0 : st.stickyVol * sfxScale, 1.0);
      syncLoopVoice("siren", st.sirenWav, silenceLoops ? 0 : st.sirenVol * sfxScale, 1.0);
      syncLoopVoice("fireLoop", st.fireLoopWav, silenceLoops ? 0 : st.fireLoopVol * sfxScale, 1.0);
      syncLoopVoice("weaponLoop", silenceLoops ? "" : st.weaponLoopWav, silenceLoops ? 0 : (st.weaponLoopVol ?? 0.42) * sfxScale, 1.0);
      syncPositionalVoices(st.voices, silenceLoops);
      syncMusicTrack(st.musicTrack || 0, muted || Boolean(st.musicPaused) || !audioRunning, st.musicVol ?? 0.30);
    }
    // The game waits in the menu, so a mission line does too.
    const line = webAudio.voLine ? webAudio.voAudio : null;
    if (line) {
      const menuOpen = wasm.is_shell_menu_open?.() ?? false;
      if (menuOpen && !line.paused) {
        line.pause();
        webAudio.voHeld = true;
      } else if (!menuOpen && webAudio.voHeld) {
        webAudio.voHeld = false;
        line.play().catch(() => {});
      }
    }
    // Always drain events so hovers never pile up while AudioContext is still locked!
    const evRaw = wasm.drain_audio_events_json?.();
    if (muted && webAudio.creditsVoice) {
      stopCreditsAudio();
    }
    if (evRaw && evRaw !== "[]") {
      for (const ev of JSON.parse(evRaw)) {
        if (ev?.stopCredits) {
          webAudio.creditsCancelled = true;
          stopCreditsAudio();
          continue;
        }
        if (ev?.stopLine) {
          if (webAudio.voLine) {
            webAudio.voSeq++;
            webAudio.voAudio?.pause();
          }
          webAudio.voLine = 0;
          continue;
        }
        if (ev?.line) {
          playVoClip(ev.vo, (ev.vol ?? 0.8) * speechScale, ev.line);
          continue;
        }
        if (!audioRunning || muted) continue;
        if (ev?.wav && /^(credits|end)\.wav$/i.test(ev.wav)) {
          webAudio.creditsCancelled = false;
          playCreditsWav(ev.vol ?? 0.65, ev.wav.toLowerCase());
          continue;
        }
        const isUiSfx = ev?.wav === "btover.wav" || ev?.wav === "btclick.wav" || ev?.wav === "listclick.wav" || ev?.wav === "notfit.wav" || /^fit[0-2]\.wav$/i.test(ev?.wav || "");
        const mult = isUiSfx ? 1.0 : sfxScale;
        if (ev?.vo) playVoClip(ev.vo, (ev.vol ?? 0.8) * speechScale);
        if (ev?.wav) playOneShotWav(ev.wav, (ev.vol ?? 0.7) * mult, ev.pan ?? 0, ev.rate ?? 1);
      }
    }
  } catch {}
}

const OVERLAY_ASSET_RE =
  /\.(msa|mrm|mr~|stf|sbx|six|vdf|cdf|wdf|def|txt|cfg|rim|tga|bmp|wav|zfs|vol|ldl|slc)$/;

async function mountLocalAssetFile(file) {
  const low = file.name.toLowerCase();
  // Keep local audio files directly in JS so folder mode plays sound without a server.
  if (low.endsWith(".ogg")) {
    webAudio.localFiles.set(low, file);
    return { mounted: true, isZfs: false };
  }
  if (low.endsWith(".wav")) {
    webAudio.localFiles.set(low, file);
  }
  if (OVERLAY_ASSET_RE.test(low)) {
    const bytes = new Uint8Array(await file.arrayBuffer());
    wasm.load_overlay_file(file.name, bytes);
    return { mounted: true, isZfs: low.endsWith(".zfs") };
  }
  return { mounted: false, isZfs: false };
}

async function mountDirectoryHandle(dirHandle) {
  let count = 0;
  let sawZfs = false;
  async function walk(handle) {
    for await (const [, entry] of handle.entries()) {
      if (entry.kind === "file") {
        const file = await entry.getFile();
        const res = await mountLocalAssetFile(file);
        if (res.mounted) count++;
        if (res.isZfs) sawZfs = true;
      } else if (entry.kind === "directory") {
        await walk(entry);
      }
    }
  }
  await walk(dirHandle);
  if (count > 0) {
    onLocalFilesMounted(sawZfs);
    wasm.refresh_shell_catalog?.();
  }
}

async function openLocalFolderPicker() {
  if (window.showDirectoryPicker) {
    try {
      const handle = await window.showDirectoryPicker();
      await mountDirectoryHandle(handle);
      return;
    } catch {
      return;
    }
  }
  dirInput?.click();
}

dirInput?.addEventListener("change", async () => {
  const files = Array.from(dirInput.files || []);
  let count = 0;
  let sawZfs = false;
  for (const f of files) {
    const res = await mountLocalAssetFile(f);
    if (res.mounted) count++;
    if (res.isZfs) sawZfs = true;
  }
  if (count > 0) {
    onLocalFilesMounted(sawZfs);
    wasm.refresh_shell_catalog?.();
  }
  dirInput.value = "";
});

msaInput?.addEventListener("change", async () => {
  const file = msaInput.files?.[0];
  if (!file) return;
  const bytes = new Uint8Array(await file.arrayBuffer());
  wasm.load_overlay_file(file.name, bytes);
  wasm.refresh_shell_catalog?.();
  if (wasm.launch_custom_map) {
    wasm.launch_custom_map(file.name);
  } else {
    wasm.switch_arena(file.name);
  }
  msaInput.value = "";
});

// Drag-and-drop support for custom .msa/.mrm/.mr~/.zfs packs and .vdf car builds (P1-26)
window.addEventListener("dragover", (e) => {
  e.preventDefault();
});
window.addEventListener("drop", async (e) => {
  e.preventDefault();
  const files = Array.from(e.dataTransfer?.files || []);
  if (!files.length) return;
  let msaToLaunch = null;
  let vdfToImport = null;
  let mountedAudio = false;
  let sawZfs = false;
  for (const f of files) {
    const low = f.name.toLowerCase();
    if (low.endsWith(".vdf") && files.length === 1) {
      vdfToImport = { name: f.name, text: await f.text() };
      continue;
    }
    const res = await mountLocalAssetFile(f);
    if (res.mounted) {
      if (low.endsWith(".msa")) msaToLaunch = f.name;
      if (low.endsWith(".wav") || low.endsWith(".ogg") || res.isZfs) mountedAudio = true;
      if (res.isZfs) sawZfs = true;
    }
  }
  if (vdfToImport && wasm.import_shell_vdf) {
    wasm.import_shell_vdf(vdfToImport.name, vdfToImport.text);
    return;
  }
  if (mountedAudio) onLocalFilesMounted(sawZfs);
  wasm.refresh_shell_catalog?.();
  if (msaToLaunch) {
    if (wasm.launch_custom_map) wasm.launch_custom_map(msaToLaunch);
    else wasm.switch_arena(msaToLaunch);
  }
});

const touch = { steer: 0, gas: 0, brake: 0, handbrake: false, fire: false, spec: false, active: false };
// A tap can be over before the next 60 ms sample; it is remembered until it was sent once.
const tapped = { fire: false, spec: false };
const gpPrevButtons = new Map();
let gpWasDriving = false;

let gpIndex = null;
let gpBackUsed = false;
function pollPhysicalGamepad(menuOpen) {
  if (!navigator.getGamepads) return false;
  // Keyboards and wheels can report themselves as a first, silent pad: take the one in use.
  const pads = [...navigator.getGamepads()].filter((p) => p?.connected);
  const inUse = (p) => p.buttons.some((b) => b?.pressed) || p.axes.some((a) => Math.abs(a) > 0.5);
  const pad =
    pads.find((p) => p.mapping === "standard" && inUse(p)) ||
    pads.find((p) => p.index === gpIndex) ||
    pads.find((p) => p.mapping === "standard") ||
    pads[0];
  gpIndex = pad?.index ?? null;
  if (!pad) {
    // A pad that is unplugged mid-look would leave the view turned.
    wasm.set_gamepad_look?.(0, 0);
    if (gpWasDriving) {
      gpWasDriving = false;
      wasm.set_gamepad_input?.(0, 0, 0, false, false, false, false);
    }
    return false;
  }
  const btn = (i) => Boolean(pad.buttons?.[i]?.pressed);
  const val = (i) => Number(pad.buttons?.[i]?.value || 0);
  const prev = gpPrevButtons.get(pad.index) || [];
  const justPressed = (i) => btn(i) && !prev[i];

  // The game keeps its last input, so let go of everything when the menu opens.
  if (menuOpen && gpWasDriving) {
    gpWasDriving = false;
    wasm.set_gamepad_input?.(0, 0, 0, false, false, false, false);
  }
  // Start (9) is Escape, as on the desktop: it skips a film, and opens and closes the menu.
  if (justPressed(9)) {
    wasm.press_shell_escape?.();
  }
  if (menuOpen) {
    for (let button = 0; button < 16; button++) if (button !== 9 && justPressed(button)) wasm.menu_pad?.(button);
  }
  // The player's own layout: the real button for each job, which is named by its normal button.
  const map = wasm.pad_map?.() ?? [];
  const at = (job) => map[job] ?? job;
  const look = (i) => (menuOpen ? 0 : Number(pad.axes?.[i] || 0));
  wasm.set_gamepad_look?.(look(2), -look(3));
  if (!menuOpen) {
    const rawSteer = Number(pad.axes?.[0] || 0);
    const steer = Math.abs(rawSteer) < 0.12 ? 0 : Math.max(-1, Math.min(1, rawSteer));
    const gas = Math.max(0, Math.min(1, val(at(7))));
    const brake = Math.max(0, Math.min(1, val(at(6))));
    const handbrake = btn(at(2));
    const fire = btn(at(0)) || btn(at(5));
    const spec = btn(at(1)) || btn(at(4));
    const anyInput = Math.abs(steer) > 0.01 || gas > 0.01 || brake > 0.01 || handbrake || fire || spec;
    if (anyInput || gpWasDriving) {
      wasm.set_gamepad_input?.(gas, brake, steer, handbrake, fire, spec, Math.abs(steer) > 0.01);
      gpWasDriving = anyInput;
    }
    // Same layout as the desktop's gamepad.rs. Back held gives the second set; alone, the scores.
    const back = btn(at(8));
    const actions = back
      ? { 2: "respawn", 12: "map", 13: "headlights", 14: "group_weapons", 15: "target_friendly", 3: "poetry", 11: "start_engine" }
      : { 3: "exit_enter", 15: "cycle_weapon", 14: "cycle_special", 12: "cycle_camera", 13: "horn", 11: "target_enemy" };
    if (justPressed(at(8))) gpBackUsed = false;
    for (const [job, action] of Object.entries(actions)) {
      if (!justPressed(at(job))) continue;
      gpBackUsed ||= back;
      wasm.trigger_action?.(action);
    }
    if (!back && prev[at(8)] && !gpBackUsed) wasm.trigger_action?.("scoreboard");
  }
  gpPrevButtons.set(pad.index, pad.buttons.map((b) => Boolean(b?.pressed)));
  return gpWasDriving;
}

// Also tells the game, which otherwise keeps driving on the last input it got.
function releaseTouch() {
  if (!isTouchDevice || !touch.active) return;
  Object.assign(touch, { gas: 0, brake: 0, steer: 0, handbrake: false, fire: false, spec: false, active: false });
  tapped.fire = tapped.spec = false;
  for (const el of mobileOverlay.querySelectorAll(".is-active")) el.classList.remove("is-active");
  const knob = document.getElementById("mc-steer-knob");
  if (knob) knob.style.transform = "translateX(-50%)";
  wasm.set_gamepad_input?.(0, 0, 0, false, false, false, false);
}

// The game draws its own text boxes, which never raise a phone's keyboard.
// Type into a hidden field instead and pass the difference on as key presses.
const TYPING_PAD = " ".repeat(24);
let typedSoFar = TYPING_PAD;
function bindTouchKeyboard() {
  const box = document.getElementById("mc-text");
  const button = document.getElementById("mc-keyboard");
  const press = (key, code = "") => {
    for (const type of ["keydown", "keyup"]) {
      canvas.dispatchEvent(new KeyboardEvent(type, { key, code, bubbles: false }));
    }
  };
  const reset = () => {
    box.value = typedSoFar = TYPING_PAD;
    box.setSelectionRange(box.value.length, box.value.length);
  };
  const open = () => {
    reset();
    box.focus({ preventScroll: true });
  };
  // Both, because some phones only raise the keyboard from a finished tap.
  button.addEventListener("click", open);
  button.addEventListener("pointerdown", (e) => e.stopPropagation());
  // Everybody, the team, or one player.
  document.getElementById("mc-channel").addEventListener("pointerdown", (e) => {
    e.preventDefault();
    press("Tab", "Tab");
  });
  box.addEventListener("input", () => {
    const now = box.value;
    let same = 0;
    while (same < now.length && same < typedSoFar.length && now[same] === typedSoFar[same]) same++;
    for (let i = typedSoFar.length; i > same; i--) press("Backspace", "Backspace");
    for (const ch of now.slice(same)) press(ch);
    typedSoFar = now;
    if (now.length < 8) reset();
  });
  box.addEventListener("keydown", (e) => {
    if (e.key !== "Enter") return;
    e.preventDefault();
    press("Enter", "Enter");
    box.blur();
  });
}

let touchState = -1;
function syncTouchLabels() {
  wasm.set_touch_buttons?.(isTouchDevice);
  const state = wasm.touch_state?.() ?? 0;
  if (state === touchState) return;
  const wasTyping = touchState > 0 && (touchState & 1) !== 0;
  touchState = state;
  const typing = (state & 1) !== 0;
  const foot = (state & 2) !== 0;
  document.body.classList.toggle("is-typing", typing);
  document.body.classList.toggle("is-chatting", (state & 8) !== 0);
  if (wasTyping && !typing) document.getElementById("mc-text")?.blur();
  mobileOverlay.classList.toggle("on-foot", foot);
  mobileOverlay.classList.toggle("is-online", (state & 4) !== 0);
  const label = (id, text) => {
    const el = document.getElementById(id);
    if (el) el.textContent = text;
  };
  label("mc-gas", foot ? "WALK" : "GAS");
  label("mc-brake", foot ? "BACK" : "BRAKE");
  label("mc-spec", foot ? "JUMP" : "SPEC");
  label("mc-drift", foot ? "RUN" : "DRIFT");
  label("mc-steer-label", foot ? "SLIDE TO TURN" : "SLIDE TO STEER");
}

function bindMobileControls() {
  if (!isTouchDevice) {
    window.addEventListener("touchstart", () => {
      isTouchDevice = true;
      bindMobileControls();
    }, { once: true, passive: true });
    return;
  }
  document.body.classList.add("is-touch");
  const track = document.getElementById("mc-steer-track");
  const knob = document.getElementById("mc-steer-knob");
  const setSteerFromClientX = (clientX) => {
    const rect = track.getBoundingClientRect();
    const norm = Math.max(-1, Math.min(1, ((clientX - rect.left) / rect.width) * 2 - 1));
    touch.steer = norm;
    touch.active = true;
    const travel = rect.width * 0.36;
    knob.style.transform = `translateX(calc(-50% + ${(norm * travel).toFixed(1)}px))`;
  };
  let steerPointer = null;
  track.addEventListener("pointerdown", (e) => {
    steerPointer = e.pointerId;
    track.setPointerCapture(e.pointerId);
    setSteerFromClientX(e.clientX);
  });
  track.addEventListener("pointermove", (e) => {
    if (e.pointerId === steerPointer) setSteerFromClientX(e.clientX);
  });
  const resetSteer = (e) => {
    if (e.pointerId !== steerPointer) return;
    steerPointer = null;
    touch.steer = 0;
    knob.style.transform = "translateX(-50%)";
  };
  track.addEventListener("pointerup", resetSteer);
  track.addEventListener("pointercancel", resetSteer);
  track.addEventListener("lostpointercapture", resetSteer);

  const bindHold = (id, onChange) => {
    const el = document.getElementById(id);
    if (!el) return;
    const set = (v) => {
      el.classList.toggle("is-active", v);
      onChange(v);
      touch.active = true;
    };
    el.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      el.setPointerCapture(e.pointerId);
      set(true);
    });
    for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) {
      el.addEventListener(type, () => set(false));
    }
  };
  bindHold("mc-gas", (v) => (touch.gas = v ? 1 : 0));
  bindHold("mc-brake", (v) => (touch.brake = v ? 1 : 0));
  bindHold("mc-drift", (v) => (touch.handbrake = v));
  for (const job of ["fire", "spec"]) {
    bindHold(`mc-${job}`, (v) => {
      touch[job] = v;
      if (v) tapped[job] = true;
    });
  }

  const bindTap = (id, action) => {
    const el = document.getElementById(id);
    if (!el) return;
    el.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      wasm.trigger_action?.(action);
    });
  };
  bindTap("mc-cam", "cycle_camera");
  bindTap("mc-wep", "cycle_weapon");
  bindTap("mc-exit", "exit_enter");
  bindTap("mc-horn", "horn");
  bindTap("mc-score", "scoreboard");
  bindTap("mc-respawn", "respawn");
  bindTap("mc-target", "target_enemy");
  bindTap("mc-nextspec", "cycle_special");
  bindTap("mc-roll-l", "roll_left");
  bindTap("mc-roll-r", "roll_right");
  bindTap("mc-map", "map");
  bindTap("mc-lights", "headlights");
  bindTap("mc-group", "group_weapons");
  bindTap("mc-friend", "target_friendly");
  bindTap("mc-poetry", "poetry");
  // pointerdown: the browser sends no click while another finger is down.
  document.getElementById("mc-more")?.addEventListener("pointerdown", (e) => {
    const more = mobileOverlay.classList.toggle("show-more");
    e.currentTarget.textContent = more ? "LESS" : "MORE";
  });
  document.getElementById("mc-chat")?.addEventListener("pointerdown", () => wasm.open_ingame_chat?.());
  bindTouchKeyboard();

  document.getElementById("mc-menu")?.addEventListener("pointerdown", () => {
    wasm.open_shell_menu?.();
  });
}

function startHostBridgeLoop() {
  setInterval(() => {
    try {
      const actionsRaw = wasm.drain_shell_host_actions?.();
      if (actionsRaw && actionsRaw !== "[]") {
        for (const act of JSON.parse(actionsRaw)) {
          if (act === "pick_folder") openLocalFolderPicker();
          else if (act === "pick_msa") msaInput?.click();
          else if (act === "toggle_debug") {
            debugState.enabled = !debugState.enabled;
            try {
              localStorage.setItem("open82_debug", debugState.enabled ? "1" : "0");
            } catch {}
            if (debugState.enabled) startDebugWatchdog();
            renderDebugOverlay();
          }
          else if (act === "pick_paint") {
            const inp = document.createElement("input");
            inp.type = "file";
            inp.accept = ".tga,.TGA,.bmp,.BMP";
            inp.onchange = async () => {
              const f = inp.files?.[0];
              if (!f) return;
              try {
                wasm.import_shell_paint(f.name, new Uint8Array(await f.arrayBuffer()));
              } catch (err) {
                console.error("paint import failed", err);
                window.alert(`${f.name} could not be read: ${err?.message || err}`);
              }
            };
            inp.click();
          }
          else if (act === "pick_vdf") {
            const inp = document.createElement("input");
            inp.type = "file";
            inp.accept = ".vdf,.VDF";
            inp.onchange = async () => {
              const f = inp.files?.[0];
              if (!f) return;
              try {
                wasm.import_shell_vdf?.(f.name, await f.text());
              } catch (err) {
                console.error("car import failed", err);
                window.alert(`${f.name} could not be read: ${err?.message || err}`);
              }
            };
            inp.click();
          }
          else if (typeof act === "string" && act.startsWith("{")) {
            try {
              const obj = JSON.parse(act);
              if (obj.action === "download_vdf" && obj.content) {
                const blob = new Blob([obj.content], { type: "text/plain" });
                const url = URL.createObjectURL(blob);
                const a = document.createElement("a");
                a.href = url;
                a.download = obj.filename || "custom.vdf";
                a.click();
                setTimeout(() => URL.revokeObjectURL(url), 2000);
              } else if (obj.action === "download_paint" && obj.content) {
                const bytes = Uint8Array.from(obj.content, (c) => c.charCodeAt(0));
                const url = URL.createObjectURL(new Blob([bytes], { type: "image/x-tga" }));
                const a = document.createElement("a");
                a.href = url;
                a.download = obj.filename || "paint.tga";
                a.click();
                setTimeout(() => URL.revokeObjectURL(url), 2000);
              } else if (obj.action === "gamepad_rumble") {
                if (isTouchDevice && Number(obj.strong) >= 0.3) {
                  navigator.vibrate?.(Math.max(20, Math.min(300, Number(obj.ms) || 60)));
                }
                for (const gp of navigator.getGamepads?.() ?? []) {
                  if (gp?.vibrationActuator?.playEffect) {
                    gp.vibrationActuator
                      .playEffect("dual-rumble", {
                        startDelay: 0,
                        duration: Math.max(40, Math.min(800, Number(obj.ms) || 120)),
                        strongMagnitude: Math.max(0, Math.min(1, Number(obj.strong) || 0.5)),
                        weakMagnitude: Math.max(0, Math.min(1, Number(obj.weak) || 0.3)),
                      })
                      .catch(() => {});
                  }
                }
              }
            } catch (err) {
              console.error("host action failed", act, err);
              if (act.includes('"download_paint"')) {
                window.alert(`The paint could not be saved: ${err?.message || err}`);
              }
              if (act.includes('"download_vdf"')) {
                window.alert(`The car file could not be saved: ${err?.message || err}`);
              }
            }
          }
        }
      }
      const menuOpen = wasm.is_shell_menu_open?.() ?? false;
      mobileOverlay.classList.toggle("is-visible", isTouchDevice && !menuOpen);
      if (isTouchDevice) {
        syncTouchLabels();
        if (menuOpen) releaseTouch();
      }
      const gpDriving = pollPhysicalGamepad(menuOpen);
      if (!gpDriving && isTouchDevice && !menuOpen && touch.active) {
        wasm.set_gamepad_input?.(
          touch.gas,
          touch.brake,
          touch.steer,
          touch.handbrake,
          touch.fire || tapped.fire,
          touch.spec || tapped.spec,
          true,
        );
        tapped.fire = tapped.spec = false;
      }
    } catch {}
  }, 60);
}

const debugEl = document.getElementById("debug-overlay");
const bootT0 = performance.now();
const debugState = {
  enabled:
    new URLSearchParams(location.search).get("debug") === "1" ||
    (() => {
      try {
        return localStorage.getItem("open82_debug") === "1";
      } catch {
        return false;
      }
    })(),
  webgl: "probing...",
  swRender: false,
  stage: "boot",
  fps: 0,
  frameCount: 0,
  lastFpsT: performance.now(),
  httpErrors: [],
  jsErrors: [],
  log: [],
  prevStall: (() => {
    try {
      const prev = localStorage.getItem("open82_last_stage") || "";
      if (prev && !prev.startsWith("running") && !prev.startsWith("wasm_ready")) return prev;
    } catch {}
    return "";
  })(),
  watchdog: null,
};

function saveStageBreadcrumb(stage) {
  try {
    localStorage.setItem("open82_last_stage", stage);
  } catch {}
  if (debugState.watchdog) {
    try {
      debugState.watchdog.postMessage({ type: "stage", stage });
    } catch {}
  }
}

function startDebugWatchdog() {
  if (debugState.watchdog || typeof Worker === "undefined") return;
  try {
    const code = `
      let lastPong = Date.now();
      let stage = "boot";
      let warned = false;
      self.onmessage = (e) => {
        if (e.data?.type === "pong") { lastPong = Date.now(); warned = false; }
        if (e.data?.type === "stage") { stage = e.data.stage || stage; lastPong = Date.now(); }
      };
      setInterval(() => {
        const dt = Date.now() - lastPong;
        if (dt >= 3000 && !warned) {
          warned = true;
          console.error("[OPEN82 WATCHDOG] Main thread stalled " + (dt / 1000).toFixed(1) + "s at stage: " + stage);
        }
        self.postMessage({ type: "ping" });
      }, 1000);
    `;
    const w = new Worker(URL.createObjectURL(new Blob([code], { type: "application/javascript" })));
    w.onmessage = (e) => {
      if (e.data?.type === "ping") w.postMessage({ type: "pong" });
    };
    debugState.watchdog = w;
  } catch {}
}

function dbgLog(msg) {
  const dt = Math.round(performance.now() - bootT0);
  debugState.stage = msg;
  saveStageBreadcrumb(msg);
  debugState.log.push(`+${dt}ms ${msg}`);
  if (debugState.log.length > 6) debugState.log.shift();
  renderDebugOverlay();
}

function probeWebGl2() {
  try {
    const c = document.createElement("canvas");
    const gl = c.getContext("webgl2");
    if (!gl) {
      debugState.webgl = "NO WEBGL2 CONTEXT";
      debugState.swRender = true;
      return;
    }
    const ext = gl.getExtension("WEBGL_debug_renderer_info");
    const renderer = ext
      ? gl.getParameter(ext.UNMASKED_RENDERER_WEBGL)
      : gl.getParameter(gl.RENDERER);
    const vendor = ext
      ? gl.getParameter(ext.UNMASKED_VENDOR_WEBGL)
      : gl.getParameter(gl.VENDOR);
    debugState.webgl = `${renderer} (${vendor})`;
    debugState.swRender = /swiftshader|llvmpipe|software|basic render/i.test(String(renderer || ""));
  } catch (e) {
    debugState.webgl = `probe err: ${e?.message || e}`;
  }
}

function renderDebugOverlay() {
  if (!debugEl) return;
  debugEl.classList.toggle("is-visible", debugState.enabled);
  if (!debugState.enabled) return;
  let wasmLine = "WASM: initializing...";
  try {
    const raw = wasm.get_debug_info_json?.();
    if (raw) {
      const d = JSON.parse(raw);
      wasmLine = `Stage: ${d.stage} | Arena: ${d.level} (${d.mode}) | GFX: ${d.gfx}\nFetch: ${d.in_flight} in-flight / ${d.requested} req | Veh: ${d.vehicles} | t=${d.sim_time}s | Menu: ${d.menu_open}`;
    }
  } catch {}
  const swWarn = debugState.swRender
    ? "\n!! WARNING: Software WebGL2 detected (enable Chrome Hardware Acceleration) !!"
    : "";
  const errLines = [
    ...debugState.jsErrors.slice(-2).map((e) => `ERR: ${e}`),
    ...debugState.httpErrors.slice(-2).map((e) => `HTTP: ${e}`),
  ];
  debugEl.classList.toggle("has-warn", debugState.swRender || errLines.length > 0 || Boolean(debugState.prevStall));
  const prevLine = debugState.prevStall ? `\nPrev session stalled at: ${debugState.prevStall}` : "";
  const memMb = performance?.memory?.usedJSHeapSize
    ? ` | JS Heap: ${(performance.memory.usedJSHeapSize / 1048576).toFixed(0)}MB`
    : "";
  const wasmMb = window.__open82WasmExports?.memory?.buffer?.byteLength
    ? ` | WASM RAM: ${(window.__open82WasmExports.memory.buffer.byteLength / 1048576).toFixed(0)}MB`
    : "";
  debugEl.textContent =
    `OPEN82 DEBUG [F9 / ?debug=1] | FPS: ${debugState.fps.toFixed(1)}${wasmMb}${memMb}\n` +
    `GPU: ${debugState.webgl}${swWarn}${prevLine}\n` +
    `${wasmLine}\n` +
    `Trace: ${debugState.log.join(" -> ")}` +
    (errLines.length ? `\n${errLines.join("\n")}` : "");
}

window.addEventListener("keydown", (e) => {
  if (e.code === "F9") {
    e.preventDefault();
    debugState.enabled = !debugState.enabled;
    try {
      localStorage.setItem("open82_debug", debugState.enabled ? "1" : "0");
    } catch {}
    if (debugState.enabled) startDebugWatchdog();
    renderDebugOverlay();
  }
});
// The game cannot go on. Says so over the loading picture, with a way out.
function showFatal(text) {
  if (bootStatus.classList.contains("is-error")) return;
  bootStatus.classList.add("is-error");
  const reload = document.createElement("button");
  reload.textContent = "Reload the page";
  reload.style.cssText = "display: block; margin: 8px auto 0; padding: 6px 14px; font: inherit; cursor: pointer;";
  reload.addEventListener("click", () => location.reload());
  bootStatus.replaceChildren(text, reload);
  splash.classList.remove("is-hidden");
}
canvas.addEventListener("webglcontextlost", () => {
  showFatal("The browser took the graphics card away from the game. Progress up to your last finished mission is kept.");
});
window.addEventListener("error", (e) => {
  // The engine leaves the page's event loop with ordinary exceptions; only a wasm trap is a crash.
  if (e?.error instanceof WebAssembly.RuntimeError) {
    showFatal(`The game crashed (${e.error.message}). Progress up to your last finished mission is kept.`);
  }
  debugState.jsErrors.push(e?.message || String(e));
  renderDebugOverlay();
});
window.addEventListener("unhandledrejection", (e) => {
  debugState.jsErrors.push(e?.reason?.message || String(e?.reason || e));
  renderDebugOverlay();
});
// What the main menu draws with. The rest (car paints, effects) can arrive behind it.
const menuFiles = { asked: 0, done: 0 };
if (typeof window.fetch === "function") {
  const origFetch = window.fetch.bind(window);
  window.fetch = async (...args) => {
    const urlStr = typeof args[0] === "string" ? args[0] : args[0]?.url || String(args[0]);
    const forMenu = /\/assets\/(ui\/|file\/font\.tga)/.test(urlStr);
    if (forMenu) menuFiles.asked += 1;
    const resp = await origFetch(...args).finally(() => {
      if (forMenu) menuFiles.done += 1;
    });
    if (!resp.ok && !urlStr.includes("favicon")) {
      const shortUrl = urlStr.replace(/^https?:\/\/[^/]+/, "");
      debugState.httpErrors.push(`${resp.status} ${shortUrl.slice(0, 64)}`);
      if (debugState.enabled) renderDebugOverlay();
    }
    return resp;
  };
}

const bootBar = document.getElementById("boot-bar");
let bootFrac = 0.06;
function bootProgress(frac, text) {
  if (bootStatus.classList.contains("is-error")) return;
  bootFrac = Math.max(bootFrac, Math.min(frac, 1));
  bootBar.style.width = `${bootFrac * 100}%`;
  bootStatus.textContent = text;
}

// The engine is 0-80% of the bar. The browser still compiles it while it streams in.
async function fetchEngine(url) {
  const resp = await fetch(url);
  if (!resp.ok) throw new Error(`Game engine download failed (HTTP ${resp.status})`);
  if (!resp.body) return resp;
  // A compressing proxy drops Content-Length; the server repeats it in its own header.
  const total = Number(resp.headers.get("x-file-size") || 0);
  const mb = (n) => (n / 1048576).toFixed(1);
  let got = 0;
  const counted = resp.body.pipeThrough(
    new TransformStream({
      transform(chunk, out) {
        got += chunk.byteLength;
        bootProgress(
          total ? 0.8 * (got / total) : 0,
          `Downloading game engine... ${mb(got)}${total ? ` of ${mb(total)}` : ""} MB`,
        );
        out.enqueue(chunk);
      },
      flush() {
        bootProgress(0.8, "Starting game engine...");
      },
    }),
  );
  return new Response(counted, { headers: { "Content-Type": "application/wasm" } });
}

// The menu's artwork is 80-100%. A level started directly has its own loading screen.
function hideSplashWhenReady() {
  let idle = 0;
  let last = "";
  let lastChange = performance.now();
  const timer = setInterval(() => {
    let info = null;
    try {
      info = JSON.parse(wasm.get_debug_info_json() || "null");
    } catch {}
    const { asked, done } = menuFiles;
    const key = `${done}/${asked}`;
    if (key !== last) {
      last = key;
      lastChange = performance.now();
    }
    if (asked > 0) {
      bootProgress(0.8 + 0.2 * (done / asked), `Loading menu artwork... ${done} of ${asked}`);
      idle = done === asked ? idle + 1 : 0;
    }
    const stalled = performance.now() - lastChange > 15000;
    if (stalled) console.warn(`[open82] Loading stalled at ${key} files; showing the game anyway`);
    if (stalled || idle >= 5 || (info && !info.menu_open)) {
      clearInterval(timer);
      if (!bootStatus.classList.contains("is-error")) splash.classList.add("is-hidden");
    }
  }, 100);
}

async function main() {
  try {
    probeWebGl2();
    if (debugState.webgl === "NO WEBGL2 CONTEXT") {
      showFatal(
        "This browser cannot draw the game: it needs WebGL 2. Turn on hardware acceleration in the browser settings, or use a recent Chrome, Edge, Firefox or Safari.",
      );
      return;
    }
    if (debugState.enabled) startDebugWatchdog();
    dbgLog("boot");
    bindMobileControls();
    dbgLog("wasm_init");
    // Yield one animation frame so the GPU probe + wasm_init breadcrumb paints before WASM compiles.
    await new Promise((resolve) => requestAnimationFrame(resolve));
    const wasmExports = await init({
      module_or_path: fetchEngine(new URL("./pkg/i82_client_bg.wasm?v=356", import.meta.url)),
    });
    window.__open82WasmExports = wasmExports;
    dbgLog("wasm_ready");
    window.__open82Wasm = wasm;
    canvas.focus();
    hideSplashWhenReady();
    const tickDebugFps = () => {
      debugState.frameCount += 1;
      const now = performance.now();
      const dt = now - debugState.lastFpsT;
      if (dt >= 500) {
        debugState.fps = (debugState.frameCount * 1000) / dt;
        debugState.frameCount = 0;
        debugState.lastFpsT = now;
        if (debugState.enabled) renderDebugOverlay();
        if (debugState.fps > 1) saveStageBreadcrumb("running");
      }
      requestAnimationFrame(tickDebugFps);
    };
    requestAnimationFrame(tickDebugFps);
    requestAnimationFrame(tickAudioFrame);
    startHostBridgeLoop();
  } catch (err) {
    debugState.jsErrors.push(err?.message || String(err));
    debugState.enabled = true;
    renderDebugOverlay();
    showFatal(`The game could not start: ${err?.message || err}`);
    console.error(err);
  }
}

main();
