import { TetrisGarage } from "./garage.js";

const SHIPPED_ARENAS = Array.from({ length: 15 }, (_, i) => `m${String(i + 1).padStart(2, "0")}`);
const ASSET_FILE_ROUTE = /\/assets\/file\/(.+)$/;
const ASSET_UI_ROUTE = /\/assets\/ui\/(.+)$/;
const ZFS3_MAGIC = [0x5a, 0x46, 0x53, 0x33];
const PRIORITY = { zfsMember: 0, loose: 1, addon: 2 };

const shell = {
  wasm: null,
  hosted: false,
  arenas: [],
  vehicles: [],
  garage: null,
  tetris: null,
  poetryClips: [],
  poetryAudio: null,
  voAudio: null,
  selectedGarageVdf: "litstock.vdf",
  userPickedGarageVdf: false,
  garageClassFilter: "All",
  pendingCustomVdf: null,
  local: null,
  overlay: new Set(),
  queuedOverlay: [],
  musicMuted: false,
  musicAudio: null,
  musicTrack: null,
  musicBlobUrl: null,
  mpWs: null,
  mpPeerId: null,
  mpHostPeerId: null,
  mpAiBots: 0,
  mpAiDifficulty: 1,
  mpMaxPlayers: 8,
  mpTeamCount: 0,
  mpBotNames: new Map(),
  mpReady: false,
  mpTeam: 1,
  mpRoom: "official-circle-trout",
  mpRoomName: "Circle of Death - Trout",
  mpRoomRules: null,
  mpRoomsList: [],
  mpSelectedRoomId: "official-circle-trout",
  mpName: `Driver-${Math.floor(100 + Math.random() * 899)}`,
  mpPeers: new Map(),
  mpPeerVdfs: new Map(),
  mpPeerConnGens: new Map(),
  mpUsingCustomVdf: false,
  mpPendingClearCustomVdf: false,
  mpTimer: null,
  soloEventTimer: null,
  matchOverShown: false,
  pendingMatchResult: null,
  matchOverAtMs: 0,
};

const webAudio = {
  ctx: null,
  buffers: new Map(),
  pending: new Map(),
  missing: new Set(),
  activeVoices: new Set(),
  activeByKey: new Map(),
  engine: null,
  skid: null,
  roadNoise: null,
  ambient: null,
  sticky: null,
  siren: null,
  fireLoop: null,
  stallLoop: null,
  weaponLoop: null,
  rafId: null,
};

function ensureAudioCtx() {
  if (!webAudio.ctx) {
    const AC = window.AudioContext || window.webkitAudioContext;
    if (!AC) return null;
    webAudio.ctx = new AC();
  }
  if (webAudio.ctx.state === "suspended") {
    webAudio.ctx.resume().catch(() => {});
  }
  return webAudio.ctx;
}

async function loadWavBuffer(wavName) {
  const key = (wavName || "").trim().toLowerCase();
  if (!key) return null;
  if (webAudio.buffers.has(key)) return webAudio.buffers.get(key);
  if (webAudio.missing.has(key)) return null;
  if (webAudio.pending.has(key)) return webAudio.pending.get(key);
  const overlayWav = shell.overlayWavBytes?.get(key);
  if (!overlayWav && !shell.local && !shell.hosted) return null;
  const ctx = ensureAudioCtx();
  if (!ctx) return null;
  const prom = (async () => {
    try {
      let ab = null;
      if (overlayWav) {
        ab = overlayWav.buffer.slice(overlayWav.byteOffset, overlayWav.byteOffset + overlayWav.byteLength);
      } else if (shell.local) {
        const found = localRead(shell.local.index, key);
        if (found) ab = (await readEntry(found.entry)).buffer;
      } else if (shell.hosted) {
        const res = await fetch(`${assetBaseUrl()}/assets/file/${encodeURIComponent(key)}`);
        if (res.ok) ab = await res.arrayBuffer();
      }
      if (ab) {
        const pcm = decodeImaAdpcmWavToPcm16(new Uint8Array(ab));
        const buf = await ctx.decodeAudioData(pcm.buffer.slice(pcm.byteOffset, pcm.byteOffset + pcm.byteLength));
        webAudio.buffers.set(key, buf);
        return buf;
      }
      webAudio.missing.add(key);
    } catch {
      webAudio.missing.add(key);
    } finally {
      webAudio.pending.delete(key);
    }
    return null;
  })();
  webAudio.pending.set(key, prom);
  return prom;
}

function stopLoopVoice(slotName) {
  const v = webAudio[slotName];
  if (!v) return;
  webAudio[slotName] = null;
  try {
    const now = webAudio.ctx?.currentTime ?? 0;
    v.gain.gain.cancelScheduledValues(now);
    v.gain.gain.setTargetAtTime(0.0001, now, 0.025);
    v.src.stop(now + 0.09);
  } catch {}
}

function syncLoopVoice(slotName, wavName, targetVol, targetPitch = 1.0) {
  const ctx = webAudio.ctx;
  if (!ctx || ctx.state !== "running") return;
  const key = (wavName || "").trim().toLowerCase();
  const cur = webAudio[slotName];
  const now = ctx.currentTime;

  const sfxScale = shell.volSfx ?? 1.0;
  const effVol = targetVol * sfxScale;
  if (!key || effVol <= 0.002) {
    if (cur) {
      if (slotName === "weaponLoop") {
        stopLoopVoice(slotName);
      } else {
        cur.gain.gain.setTargetAtTime(0.0, now, 0.035);
      }
    }
    return;
  }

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
  if (cur) stopLoopVoice(slotName);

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
  webAudio[slotName] = { wav: key, src, gain };
}

function stopPositionalVoice(id) {
  if (!webAudio.positionalVoices) return;
  const v = webAudio.positionalVoices.get(id);
  if (!v) return;
  webAudio.positionalVoices.delete(id);
  try {
    const now = webAudio.ctx?.currentTime ?? 0;
    v.gain.gain.cancelScheduledValues(now);
    v.gain.gain.setTargetAtTime(0.0001, now, 0.03);
    v.src.stop(now + 0.11);
  } catch {}
}

function syncPositionalVoices(voices, muted) {
  const ctx = webAudio.ctx;
  if (!webAudio.positionalVoices) webAudio.positionalVoices = new Map();
  if (!ctx || ctx.state !== "running" || muted || !Array.isArray(voices) || voices.length === 0) {
    for (const id of Array.from(webAudio.positionalVoices.keys())) {
      stopPositionalVoice(id);
    }
    return;
  }
  const now = ctx.currentTime;
  const sfxScale = shell.volSfx ?? 1.0;
  const seen = new Set();
  for (const item of voices) {
    if (!item || !item.id || !item.wav) continue;
    const id = String(item.id);
    const key = String(item.wav).trim().toLowerCase();
    const effVol = Math.max(0.0, Math.min(1.0, (Number(item.vol) || 0) * sfxScale));
    if (!key || effVol <= 0.003 || webAudio.missing.has(key)) continue;
    seen.add(id);
    const targetPitch = Math.max(0.25, Math.min(2.5, Number(item.pitch) || 1.0));
    const targetPan = Math.max(-0.95, Math.min(0.95, Number(item.pan) || 0.0));
    const cur = webAudio.positionalVoices.get(id);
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
    webAudio.positionalVoices.set(id, { wav: key, src, gain, panner });
  }
  for (const id of Array.from(webAudio.positionalVoices.keys())) {
    if (!seen.has(id)) stopPositionalVoice(id);
  }
}

function playWebAudioOneShot(wavName, vol, pan = 0) {
  if (shell.musicMuted) return;
  const ctx = webAudio.ctx;
  if (!ctx) return;
  const key = (wavName || "").trim().toLowerCase();
  if (!key || webAudio.missing.has(key)) return;
  if (ctx.state === "suspended") {
    ctx.resume().then(() => {
      if (ctx.state === "running") playWebAudioOneShot(key, vol, pan);
    }).catch(() => {});
    return;
  }
  if (ctx.state !== "running") return;
  const buf = webAudio.buffers.get(key);
  if (!buf) {
    loadWavBuffer(key).then((loaded) => {
      if (loaded) playWebAudioOneShot(key, vol, pan);
    });
    return;
  }
  // Voice cap: at most 24 concurrent one-shots total and 3 per wav key
  if (webAudio.activeVoices.size >= 24) return;
  const keyCount = webAudio.activeByKey.get(key) || 0;
  if (keyCount >= 3) return;
  const scaledVol = Math.max(0.0, Math.min(1.0, vol * (shell.volSfx ?? 1.0)));
  if (scaledVol <= 0.004) return;
  const now = ctx.currentTime;
  const src = ctx.createBufferSource();
  const gain = ctx.createGain();
  src.buffer = buf;
  gain.gain.setValueAtTime(scaledVol, now);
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
  webAudio.activeByKey.set(key, keyCount + 1);
  src.onended = () => {
    webAudio.activeVoices.delete(src);
    const cur = (webAudio.activeByKey.get(key) || 1) - 1;
    if (cur <= 0) webAudio.activeByKey.delete(key);
    else webAudio.activeByKey.set(key, cur);
  };
  src.start(now);
}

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
  let dataOff = -1, dataLen = 0;
  let pos = 12;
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
        idx += IMA_INDEX_TABLE[nib];
        if (idx < 0) idx = 0;
        else if (idx > 88) idx = 88;
        samples.push(pred);
      }
    }
  }
  const pcmBytes = samples.length * 2;
  const out = new Uint8Array(44 + pcmBytes);
  const odv = new DataView(out.buffer);
  out.set([0x52, 0x49, 0x46, 0x46], 0);
  odv.setUint32(4, 36 + pcmBytes, true);
  out.set([0x57, 0x41, 0x56, 0x45, 0x66, 0x6d, 0x74, 0x20], 8);
  odv.setUint32(16, 16, true);
  odv.setUint16(20, 1, true);
  odv.setUint16(22, 1, true);
  odv.setUint32(24, sampleRate, true);
  odv.setUint32(28, sampleRate * 2, true);
  odv.setUint16(32, 2, true);
  odv.setUint16(34, 16, true);
  out.set([0x64, 0x61, 0x74, 0x61], 36);
  odv.setUint32(40, pcmBytes, true);
  for (let i = 0; i < samples.length; i += 1) odv.setInt16(44 + i * 2, samples[i], true);
  return out;
}

const UNSHIPPED_SLC_VO = new Set([
  "an004v16.wav",
  "an005v22.wav",
  "an005v23.wav",
  "an009v21.wav",
  "an124v06.wav",
]);

function parseSubtitleTxt(text) {
  const map = new Map();
  const lines = String(text || "")
    .split(/\r?\n/)
    .map((l) => l.split("//")[0].trim())
    .filter(Boolean);
  for (let i = 0; i + 1 < lines.length; i += 2) {
    const key = lines[i].replace(/^"+|"+$/g, "").toLowerCase();
    const caption = lines[i + 1].replace(/^"+|"+$/g, "");
    if (key && caption) map.set(key, caption);
  }
  return map;
}

function clearVoSubtitle() {
  if (shell.voSubTimer) {
    clearTimeout(shell.voSubTimer);
    shell.voSubTimer = null;
  }
  const bar = document.getElementById("vo-subtitle-bar");
  if (bar) {
    bar.hidden = true;
    bar.textContent = "";
  }
}

function showVoSubtitle(clipName, maxMs = 6500) {
  clearVoSubtitle();
  if (shell.subtitlesEnabled === false || !(shell.subtitles instanceof Map)) return;
  const key = String(clipName || "").split(/[\\/]/).pop()?.trim().toLowerCase() || "";
  const caption = key ? shell.subtitles.get(key) : null;
  if (!caption) return;
  const bar = document.getElementById("vo-subtitle-bar");
  if (!bar) return;
  bar.textContent = caption;
  bar.hidden = false;
  shell.voSubTimer = setTimeout(clearVoSubtitle, Math.max(1800, maxMs));
}

function loadSubtitleText(text) {
  shell.subtitles = parseSubtitleTxt(text);
  return shell.subtitles.size;
}
window.__i82LoadSubtitleText = loadSubtitleText;

const PROFANITY_VO_PAIRS = new Set([
  "an001a05.wav", "an004a16.wav", "an005a01.wav", "an008a01.wav", "an008a11.wav",
  "an008a20.wav", "an012a07.wav", "an012a13.wav", "an012a15.wav", "an014a00.wav",
  "an016a02.wav", "an017a01.wav", "an017a03.wav", "an017a05.wav", "an017a10.wav",
  "an020a04.wav", "an021a00.wav", "an021a01.wav", "an021a04.wav", "an021a14.wav",
  "an023a06.wav", "an023a11.wav", "an025a06.wav", "an103a02.wav", "an103a05.wav",
  "an103a10.wav", "an114a06.wav", "an114a13.wav", "an116a01.wav", "an116a03.wav",
  "an116a06.wav", "an123a04.wav", "an124a04.wav", "ep006a01.wav", "gntaua63.wav",
]);

function resolveProfanityVoName(cleanName) {
  const low = cleanName.toLowerCase();
  if (shell.profanityVo && PROFANITY_VO_PAIRS.has(low) && low.length >= 10) {
    return `${cleanName.slice(0, 5)}x${cleanName.slice(6)}`;
  }
  return cleanName;
}

async function playVoClip(clipName, vol = 0.78, onEnded = null) {
  if (shell.musicMuted) return;
  const rawClean = String(clipName || "").split(/[\\/]/).pop()?.trim() || "";
  const clean = resolveProfanityVoName(rawClean);
  if (!clean || UNSHIPPED_SLC_VO.has(clean.toLowerCase())) return;
  if (!shell.voAudio) {
    shell.voAudio = new Audio();
  }
  shell.voAudio.onended = null;
  shell.voAudio.pause();
  shell.voAudio.currentTime = 0;
  const voScale = shell.volVo ?? 0.85;
  const effVo = Math.max(0.0, Math.min(1.0, (Number(vol) || 0.78) * voScale));
  if (effVo <= 0.005) return;
  shell.voAudio.muted = false;
  shell.voAudio.volume = effVo;
  if (shell.voBlobUrl) {
    URL.revokeObjectURL(shell.voBlobUrl);
    shell.voBlobUrl = null;
  }
  if (shell.local) {
    const found = localRead(shell.local.index, clean.toLowerCase());
    if (!found) return;
    const rawBytes = await readEntry(found.entry);
    const wavBytes = decodeImaAdpcmWavToPcm16(rawBytes);
    shell.voBlobUrl = URL.createObjectURL(new Blob([wavBytes], { type: "audio/wav" }));
    shell.voAudio.src = shell.voBlobUrl;
  } else if (shell.hosted) {
    shell.voAudio.src = `${assetBaseUrl()}/assets/vo/${encodeURIComponent(clean)}`;
  } else {
    return;
  }
  showVoSubtitle(clean);
  shell.voAudio.onended = () => {
    shell.voAudio.onended = null;
    clearVoSubtitle();
    if (typeof onEnded === "function") onEnded();
  };
  shell.voAudio.play().catch(() => {
    shell.poetryPlaying = false;
  });
}

// Retail master.vol Poetry_Data dialogue clips (Skye Request / Thanks / NotNow).
const POETRY_REQUEST_VO = "gnskyv35.wav";
const POETRY_THANKS_VO = ["gnskyv36.wav", "gnskyv37.wav", "gnskyv38.wav", "gnskyv39.wav", "gnskyv40.wav"];
const POETRY_NOT_NOW_VO = ["gnskyv41.wav", "gnskyv42.wav", "gnskyv43.wav"];

function playPoetrySequence(poemClip, vol = 0.84) {
  if (shell.musicMuted || !poemClip) return;
  if (shell.poetryPlaying) {
    const notNow = POETRY_NOT_NOW_VO[Math.floor(Math.random() * POETRY_NOT_NOW_VO.length)];
    shell.poetryPlaying = false;
    playVoClip(notNow, vol);
    return;
  }
  shell.poetryPlaying = true;
  const thanks = POETRY_THANKS_VO[Math.floor(Math.random() * POETRY_THANKS_VO.length)];
  playVoClip(POETRY_REQUEST_VO, vol, () => {
    if (!shell.poetryPlaying) return;
    playVoClip(poemClip, vol, () => {
      if (!shell.poetryPlaying) return;
      playVoClip(thanks, vol, () => {
        shell.poetryPlaying = false;
      });
    });
  });
}

window.__i82PlaySfx = (wav, vol = 0.5) => {
  ensureAudioCtx();
  playWebAudioOneShot(wav, vol);
};

function tickWebAudio() {
  webAudio.rafId = requestAnimationFrame(tickWebAudio);
  if (!shell.wasm || !webAudio.ctx || webAudio.ctx.state !== "running") return;
  const stRaw = shell.wasm.get_audio_state_json?.();
  if (stRaw) {
    try {
      const st = JSON.parse(stRaw);
      const muted = shell.musicMuted || Boolean(st.muted);
      syncLoopVoice("engine", st.engineWav, muted ? 0 : st.engineVol, st.enginePitch || 1.0);

      const desiredSkid = (st.skidWav || "").toLowerCase();
      syncLoopVoice("skid", desiredSkid, muted ? 0 : (st.skidVol || 0), 1.0);
      const desiredRoad = (st.roadWav || "").toLowerCase();
      syncLoopVoice("roadNoise", desiredRoad, muted ? 0 : (st.roadVol || 0), st.roadPitch || 1.0);
      syncLoopVoice("ambient", st.ambientWav || "", muted ? 0 : (st.ambientVol || 0), 1.0);
      syncLoopVoice("sticky", st.stickyWav || "", muted ? 0 : (st.stickyVol || 0), 1.0);
      syncLoopVoice("siren", st.sirenWav || "", muted ? 0 : (st.sirenVol || 0), 1.0);
      syncLoopVoice("fireLoop", st.fireLoopWav || "", muted ? 0 : (st.fireLoopVol || 0), 1.0);
      syncLoopVoice("stallLoop", st.stallLoopWav || "", muted ? 0 : (st.stallLoopVol || 0), 1.0);
      syncLoopVoice("weaponLoop", muted ? "" : st.weaponLoopWav, muted ? 0 : (st.weaponLoopVol ?? 0.42), 1.0);
      syncPositionalVoices(st.voices, muted);
      syncMissionMusicState(st.musicTrack || 0, Boolean(st.musicPaused));
    } catch {}
  }
  const evRaw = shell.wasm.drain_audio_events_json?.();
  if (evRaw && evRaw !== "[]") {
    try {
      for (const ev of JSON.parse(evRaw)) {
        if (ev.vo) {
          if (ev.poetry) {
            playPoetrySequence(ev.vo, ev.vol ?? 0.84);
          } else {
            shell.poetryPlaying = false;
            playVoClip(ev.vo, ev.vol ?? 0.78);
          }
        }
        if (ev.wav) {
          playWebAudioOneShot(ev.wav, ev.vol ?? 0.5, ev.pan ?? 0);
        }
      }
    } catch {}
  }
}

const dom = {};

const byArena = (a, b) =>
  Number(b.is_custom === true) - Number(a.is_custom === true) ||
  a.id.localeCompare(b.id, undefined, { numeric: true });

function cacheDom() {
  for (const [id, key] of [
    ["bar-toggle", "barToggle"],
    ["menu-toggle", "menuToggle"],
    ["arena-select", "arenaSelect"],
    ["mode-select", "modeSelect"],
    ["vehicle-select", "vehicleSelect"],
    ["team-select", "teamSelect"],
    ["music-toggle", "musicToggle"],
    ["mp-toggle", "mpToggle"],
    ["asset-source", "assetSource"],
    ["pick-folder", "pickFolder"],
    ["legend-toggle", "legendToggle"],
    ["legend", "legend"],
    ["overlay-status", "overlayStatus"],
    ["i82-canvas", "canvas"],
    ["dynadyne-overlay", "ddOverlay"],
    ["dd-console", "ddConsole"],
    ["dd-screen-main", "ddScreenMain"],
    ["dd-screen-instant", "ddScreenInstant"],
    ["dd-screen-mp", "ddScreenMp"],
    ["dd-screen-host", "ddScreenHost"],
    ["dd-screen-garage", "ddScreenGarage"],
    ["dd-screen-chassis", "ddScreenChassis"],
    ["dd-screen-repaint", "ddScreenRepaint"],
    ["dd-screen-lost", "ddScreenLost"],
    ["dd-screen-trip", "ddScreenTrip"],
    ["dd-screen-training", "ddScreenTraining"],
    ["dd-screen-options", "ddScreenOptions"],
    ["dd-screen-credits", "ddScreenCredits"],
    ["credits-stage", "creditsStage"],
    ["credits-scroll", "creditsScroll"],
    ["credits-roll", "creditsRoll"],
    ["credits-status", "creditsStatus"],
    ["credits-toggle", "creditsToggle"],
    ["credits-top", "creditsTop"],
    ["dd-splash-bay", "ddSplashBay"],
    ["dd-hero-art", "ddHeroArt"],
    ["dd-main-status", "ddMainStatus"],
    ["dd-audio-pill", "ddAudioPill"],
    ["dd-quick-arena", "ddQuickArena"],
    ["dd-quick-mode", "ddQuickMode"],
    ["dd-quick-bots", "ddQuickBots"],
    ["dd-quick-skill", "ddQuickSkill"],
    ["dd-main-snap", "ddMainSnap"],
    ["dd-main-car-caption", "ddMainCarCaption"],
    ["dd-main-car-sub", "ddMainCarSub"],
    ["ia-presets-body", "iaPresetsBody"],
    ["ia-preset-desc", "iaPresetDesc"],
    ["ia-snap", "iaSnap"],
    ["ia-car-label", "iaCarLabel"],
    ["dd-mp-conn", "ddMpConn"],
    ["dd-mp-refresh", "ddMpRefresh"],
    ["dd-rooms-body", "ddRoomsBody"],
    ["dd-chat-log", "ddChatLog"],
    ["dd-chat-input", "ddChatInput"],
    ["dd-chat-send", "ddChatSend"],
    ["dd-mp-name", "ddMpName"],
    ["dd-mp-team", "ddMpTeam"],
    ["dd-mp-game-info", "ddMpGameInfo"],
    ["dd-mp-pw-wrap", "ddMpPwWrap"],
    ["dd-mp-join-pw", "ddMpJoinPw"],
    ["dd-mp-err", "ddMpErr"],
    ["dd-mp-arena", "ddMpArena"],
    ["dd-mp-mode", "ddMpMode"],
    ["dd-mp-roster", "ddMpRoster"],
    ["dd-mp-ai-controls", "ddMpAiControls"],
    ["dd-mp-ai-bots", "ddMpAiBots"],
    ["dd-mp-ai-diff", "ddMpAiDiff"],
    ["dd-host-ai-bots", "ddHostAiBots"],
    ["dd-host-ai-diff", "ddHostAiDiff"],
    ["dd-mp-ready", "ddMpReady"],
    ["dd-mp-launch", "ddMpLaunch"],
    ["dd-mp-leave", "ddMpLeave"],
    ["dd-mp-join-go", "ddMpJoinGo"],
    ["host-name", "hostName"],
    ["host-desc", "hostDesc"],
    ["host-password", "hostPassword"],
    ["host-callsign", "hostCallsign"],
    ["host-max-players", "hostMaxPlayers"],
    ["host-time-limit", "hostTimeLimit"],
    ["host-condition-limit", "hostConditionLimit"],
    ["host-potato-timer", "hostPotatoTimer"],
    ["host-max-value", "hostMaxValue"],
    ["host-max-weight", "hostMaxWeight"],
    ["host-auto-respawn", "hostAutoRespawn"],
    ["host-no-weapons", "hostNoWeapons"],
    ["host-no-armor", "hostNoArmor"],
    ["host-no-shields", "hostNoShields"],
    ["host-no-slug", "hostNoSlug"],
    ["host-no-flame-mortar", "hostNoFlameMortar"],
    ["host-no-lasers", "hostNoLasers"],
    ["host-no-bumpers", "hostNoBumpers"],
    ["host-no-missiles", "hostNoMissiles"],
    ["host-no-droppers", "hostNoDroppers"],
    ["host-no-specials", "hostNoSpecials"],
    ["host-err", "hostErr"],
    ["host-launch-btn", "hostLaunchBtn"],
    ["dd-garage-count", "ddGarageCount"],
    ["dd-match-result", "ddMatchResult"],
    ["dd-result-meta", "ddResultMeta"],
    ["dd-result-winner", "ddResultWinner"],
    ["dd-result-teams", "ddResultTeams"],
    ["dd-result-head", "ddResultHead"],
    ["dd-result-body", "ddResultBody"],
    ["dd-result-status", "ddResultStatus"],
    ["dd-result-chat-wrap", "ddResultChatWrap"],
    ["dd-result-chat-log", "ddResultChatLog"],
    ["dd-result-chat-form", "ddResultChatForm"],
    ["dd-result-chat-input", "ddResultChatInput"],
    ["dd-result-close", "ddResultClose"],
    ["dd-result-lobby", "ddResultLobby"],
    ["dd-result-rematch", "ddResultRematch"],
    ["boot", "boot"],
    ["boot-title", "bootTitle"],
    ["boot-message", "bootMessage"],
    ["i82-loading-screen", "loadScreen"],
    ["i82-load-logo-1", "loadLogo1"],
    ["i82-load-logo-2", "loadLogo2"],
    ["i82-load-bar-fill", "loadBarFill"],
    ["i82-load-label", "loadLabel"],
    ["boot-pick", "bootPick"],
    ["boot-retry", "bootRetry"],
    ["fatal", "fatal"],
    ["drop-veil", "dropVeil"],
    ["ingame-chat-lines", "ingameChatLines"],
    ["ingame-chat-bar", "ingameChatBar"],
    ["ingame-chat-prompt", "ingameChatPrompt"],
    ["ingame-chat-input", "ingameChatInput"],
  ]) {
    dom[key] = document.getElementById(id);
  }
}

function assetBaseUrl() {
  const explicit = new URLSearchParams(location.search).get("assets")?.trim();
  return (explicit || location.origin).replace(/\/+$/, "");
}

function currentArenaId() {
  const params = new URLSearchParams(location.search);
  const level = (params.get("level") || params.get("arena") || "").toLowerCase();
  return level.replace(/\.msa$/, "") || "m10";
}

function supportsFolderPicker() {
  return typeof window.showDirectoryPicker === "function";
}

async function fetchJson(url) {
  try {
    const res = await fetch(url, { cache: "no-store", signal: AbortSignal.timeout(5000) });
    return res.ok ? await res.json() : null;
  } catch {
    return null;
  }
}

function element(tag, text) {
  const node = document.createElement(tag);
  node.textContent = text;
  return node;
}

function setRetailLoadScreen(visible, pct = 0, label = "") {
  if (!dom.loadScreen) return;
  if (!visible) {
    dom.loadScreen.hidden = true;
    return;
  }
  if (shell.hosted || shell.local) {
    if (dom.loadLogo1) {
      const u1 = uiAssetUrl("logload1.bmp");
      if (dom.loadLogo1.dataset.boundUrl !== u1) {
        dom.loadLogo1.src = u1;
        dom.loadLogo1.dataset.boundUrl = u1;
      }
    }
    if (dom.loadLogo2) {
      const u2 = uiAssetUrl("logload2.bmp");
      if (dom.loadLogo2.dataset.boundUrl !== u2) {
        dom.loadLogo2.src = u2;
        dom.loadLogo2.dataset.boundUrl = u2;
      }
    }
    if (dom.loadBarFill) {
      const uBar = uiAssetUrl("redbar.tga");
      if (dom.loadBarFill.dataset.boundUrl !== uBar) {
        dom.loadBarFill.style.backgroundImage = `url("${uBar}")`;
        dom.loadBarFill.dataset.boundUrl = uBar;
      }
    }
  }
  if (dom.loadBarFill) {
    const clamped = Math.max(4, Math.min(100, Math.round(pct)));
    dom.loadBarFill.style.width = `${clamped}%`;
  }
  if (dom.loadLabel && label) dom.loadLabel.textContent = label;
  dom.loadScreen.hidden = false;
}

function showBoot(title, ...parts) {
  setRetailLoadScreen(false);
  dom.bootTitle.textContent = title;
  dom.bootMessage.replaceChildren(
    ...parts.map((part) => (typeof part === "string" ? part : element("code", part.code))),
  );
  dom.boot.hidden = false;
}

function showFatal(message, err, hint) {
  setRetailLoadScreen(false);
  dom.fatal.replaceChildren(
    element("h2", "Fatal error"),
    element("p", message),
    element("pre", err?.message || String(err)),
    ...(hint ? [element("p", hint)] : []),
  );
  dom.fatal.hidden = false;
}

function renderAssetSource() {
  if (shell.local) {
    dom.assetSource.dataset.state = "local";
    dom.assetSource.textContent = `local: ${shell.local.name} (${shell.local.index.size} assets)`;
    dom.assetSource.title = `Assets are read from the local folder "${shell.local.name}"`;
    return;
  }
  const base = assetBaseUrl();
  dom.assetSource.dataset.state = shell.hosted ? "hosted" : "offline";
  dom.assetSource.textContent = `${shell.hosted ? "hosted" : "offline"}: ${base}`;
  dom.assetSource.title = shell.hosted
    ? `Assets are streamed from ${base}`
    : `No i82-server answered at ${base}`;
}

async function loadArenas() {
  const listed = shell.local ? shell.local.arenas : await fetchJson(`${assetBaseUrl()}/api/arenas`);
  shell.arenas = listed?.length
    ? listed
    : SHIPPED_ARENAS.map((id) => ({ id, file: `${id}.msa`, description: "", is_custom: false }));
  shell.arenas.sort(byArena);
  renderArenaSelect();
}

function renderArenaSelect(activeId = "") {
  const isRaceCourse = (id) => id === "a01" || id === "a02";
  const buildOpts = (preferRace = false) => {
    const list = [...shell.arenas];
    if (preferRace) {
      list.sort((a, b) => Number(isRaceCourse(b.id)) - Number(isRaceCourse(a.id)));
    }
    return list.map((arena) => {
      const raceTag = isRaceCourse(arena.id) ? " [Race Course]" : "";
      const customTag = arena.is_custom ? " [custom]" : "";
      const label = `${arena.id}${arena.description ? ` - ${arena.description}` : ""}${raceTag}${customTag}`;
      return new Option(label, arena.id);
    });
  };
  const pairs = [
    [dom.arenaSelect, dom.modeSelect?.value === "race", true],
    [dom.ddQuickArena, dom.ddQuickMode?.value === "race", false],
    [dom.ddMpArena, dom.ddMpMode?.value === "race", false],
  ];
  const curId = (activeId || currentArenaId() || "").toLowerCase();
  for (const [sel, preferRace, followActive] of pairs) {
    if (!sel) continue;
    const prev = followActive ? curId || sel.value : sel.value || curId;
    sel.replaceChildren(...buildOpts(preferRace));
    sel.value = prev;
    if (!sel.value) sel.value = sel.options[0]?.value ?? "";
  }
  syncTopBarMissionControls(curId);
}

function syncTopBarMissionControls(arenaId = "") {
  const id = (arenaId || currentArenaId() || "").toLowerCase();
  const inMp = shell.mpWs?.readyState === WebSocket.OPEN;
  const mode = dom.modeSelect?.value || "ctt";
  const isTrip = !inMp && /^t\d/i.test(id);
  const isScriptedMission = !inMp && /^[ta]\d/i.test(id) && mode !== "race";
  const isFfaMode =
    (inMp && shell.mpTeam === 0) ||
    (!inMp && !isScriptedMission && mode !== "ctt" && !(mode === "killfest" && shell.mpTeamCount >= 2));
  if (dom.modeSelect) {
    dom.modeSelect.disabled = isTrip;
    dom.modeSelect.title = isTrip
      ? "Scripted Trip mission — switch to an m01-m15 arena (or a01/a02 for Race) to change mode"
      : "Game Mode";
  }
  if (dom.teamSelect) {
    dom.teamSelect.disabled = isScriptedMission || isFfaMode;
    if (isFfaMode) {
      dom.teamSelect.value = "0";
    } else if (dom.teamSelect.value === "0") {
      dom.teamSelect.value = String(Math.max(1, Math.min(4, shell.mpTeam || 1)));
    }
    dom.teamSelect.title = isScriptedMission
      ? "Teams are controlled by the scripted Trip/Training mission"
      : isFfaMode
        ? "Free-For-All mode (no teams)"
        : "Team";
  }
  if (dom.ddMpTeam) {
    dom.ddMpTeam.disabled = inMp && shell.mpTeam === 0;
    if (inMp && shell.mpTeam === 0) {
      dom.ddMpTeam.value = "0";
    } else if (!inMp && dom.ddMpTeam.value === "0") {
      dom.ddMpTeam.value = String(Math.max(1, Math.min(4, shell.mpTeam || 1)));
    }
  }
}

function uiAssetUrl(name) {
  const key = String(name || "").trim().toLowerCase();
  if (shell.local && shell.localUiUrls?.has(key)) {
    return shell.localUiUrls.get(key);
  }
  return `${assetBaseUrl()}/assets/ui/${encodeURIComponent(name)}`;
}

// W2: Decode retail RIMF (.rim) and uncompressed 24/32-bit TGA (.tga) to RGBA ImageData for local-folder UI mode
function decodeLocalRimOrTgaToCanvas(bytes, name, opaque = false) {
  if (!bytes || bytes.length < 16) return null;
  const low = String(name || "").toLowerCase();
  if (low.endsWith(".rim") && bytes[0] === 0x52 && bytes[1] === 0x49 && bytes[2] === 0x4d && bytes[3] === 0x46) {
    const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    const ver = dv.getUint32(4, true);
    if (ver !== 1) return null;
    const w = dv.getUint16(8, true);
    const h = dv.getUint16(10, true);
    const pitch = dv.getUint16(12, true);
    const flags = dv.getUint16(14, true);
    if (!w || !h || w > 1024 || h > 1024) return null;
    const rowBytes = Math.max(pitch, w * 2);
    if (16 + rowBytes * h > bytes.length) return null;
    const is565 = flags === 1;
    const c = document.createElement("canvas");
    c.width = w;
    c.height = h;
    const ctx = c.getContext("2d");
    const img = ctx.createImageData(w, h);
    for (let y = 0; y < h; y += 1) {
      const rowOff = 16 + y * rowBytes;
      for (let x = 0; x < w; x += 1) {
        const px = dv.getUint16(rowOff + x * 2, true);
        let r;
        let g;
        let b;
        if (is565) {
          r = ((px >> 11) & 0x1f);
          g = ((px >> 5) & 0x3f);
          b = px & 0x1f;
          r = (r << 3) | (r >> 2);
          g = (g << 2) | (g >> 4);
          b = (b << 3) | (b >> 2);
        } else {
          r = ((px >> 10) & 0x1f);
          g = ((px >> 5) & 0x1f);
          b = px & 0x1f;
          r = (r << 3) | (r >> 2);
          g = (g << 3) | (g >> 2);
          b = (b << 3) | (b >> 2);
        }
        const di = (y * w + x) * 4;
        const isMagentaKey = !opaque && r >= 248 && g <= 8 && b >= 248;
        img.data[di] = r;
        img.data[di + 1] = g;
        img.data[di + 2] = b;
        img.data[di + 3] = isMagentaKey ? 0 : 255;
      }
    }
    ctx.putImageData(img, 0, 0);
    return c;
  }
  if (low.endsWith(".tga") && bytes.length >= 18) {
    const idLen = bytes[0];
    const imgType = bytes[2];
    const w = bytes[12] | (bytes[13] << 8);
    const h = bytes[14] | (bytes[15] << 8);
    const bpp = bytes[16];
    const desc = bytes[17];
    if (imgType !== 2 || (bpp !== 24 && bpp !== 32) || !w || !h || w > 1024 || h > 1024) return null;
    const bytesPerPx = bpp >> 3;
    const off = 18 + idLen;
    if (off + w * h * bytesPerPx > bytes.length) return null;
    const c = document.createElement("canvas");
    c.width = w;
    c.height = h;
    const ctx = c.getContext("2d");
    const img = ctx.createImageData(w, h);
    const topOrigin = (desc & 0x20) !== 0;
    for (let y = 0; y < h; y += 1) {
      const sy = topOrigin ? y : h - 1 - y;
      for (let x = 0; x < w; x += 1) {
        const si = off + (sy * w + x) * bytesPerPx;
        const di = (y * w + x) * 4;
        img.data[di] = bytes[si + 2];
        img.data[di + 1] = bytes[si + 1];
        img.data[di + 2] = bytes[si];
        img.data[di + 3] = opaque || bytesPerPx < 4 ? 255 : bytes[si + 3];
      }
    }
    ctx.putImageData(img, 0, 0);
    return c;
  }
  return null;
}

async function serveLocalUiAsset(name, opaque = false) {
  if (!shell.local) return new Response(null, { status: 404 });
  const key = String(name || "").trim().toLowerCase();
  const found = localRead(shell.local.index, key);
  if (!found) return new Response(`ui asset not found locally: ${name}\n`, { status: 404 });
  const bytes = await readEntry(found.entry);
  if (key.endsWith(".bmp")) {
    const blob = new Blob([bytes], { type: "image/bmp" });
    if (!opaque) {
      shell.localUiUrls = shell.localUiUrls || new Map();
      if (!shell.localUiUrls.has(key)) {
        shell.localUiUrls.set(key, URL.createObjectURL(blob));
      }
    }
    return new Response(blob, { status: 200, headers: { "content-type": "image/bmp" } });
  }
  const canvas = decodeLocalRimOrTgaToCanvas(bytes, key, opaque);
  if (!canvas) return new Response(bytes, { status: 200 });
  const blob = await new Promise((resolve) => canvas.toBlob(resolve, "image/png"));
  if (!blob) return new Response(null, { status: 500 });
  if (!opaque) {
    shell.localUiUrls = shell.localUiUrls || new Map();
    if (!shell.localUiUrls.has(key)) {
      shell.localUiUrls.set(key, URL.createObjectURL(blob));
    }
  }
  return new Response(blob, { status: 200, headers: { "content-type": "image/png" } });
}

async function prewarmLocalUiAssets() {
  if (!shell.local) return;
  shell.localUiUrls = shell.localUiUrls || new Map();
  const keys = [];
  for (const [k] of shell.local.index) {
    if (
      k.endsWith(".rim") ||
      k === "spointr0.tga" ||
      k === "socredit.tga" ||
      k === "redbar.tga" ||
      k === "logload1.bmp" ||
      k === "logload2.bmp"
    ) {
      keys.push(k);
    }
  }
  for (const k of keys) {
    if (shell.localUiUrls.has(k)) continue;
    try {
      await serveLocalUiAsset(k, false);
    } catch {}
  }
}

function updateVehiclePreviews(car, state) {
  if (!car) return;
  const snapUrl = uiAssetUrl(car.snap_file);
  if (dom.ddMainSnap) dom.ddMainSnap.src = snapUrl;
  if (dom.iaSnap) dom.iaSnap.src = snapUrl;
  const vname = state?.variantName || "Preconfig A";
  if (dom.ddMainCarCaption) dom.ddMainCarCaption.textContent = `${car.name} — ${vname}`;
  if (dom.ddMainCarSub) {
    dom.ddMainCarSub.textContent = `${car.class} · ${Math.round(car.engine_power)} HP · ${state?.placements?.length || 0} mounted parts`;
  }
  if (dom.iaCarLabel) dom.iaCarLabel.textContent = `${car.name} (${vname})`;
}

function escapeHtml(value) {
  return String(value ?? "")
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

const RETAIL_AI_AGGRESSION_LABELS = [
  "1 · Very Easy",
  "2 · Easy",
  "3 · Medium",
  "4 · Hard",
  "5 · Very Hard",
];

const DEFAULT_CUSTOM_AI_NAMES = [
  "Night Writer",
  "Sprocket",
  "Blue Llama",
  "Skeeter",
  "Chopper",
  "Grease Monkey",
  "Road Hog",
];

function initCustomAiRosterUi() {
  const listEl = document.getElementById("ia-ai-roster");
  const addBtn = document.getElementById("ia-ai-add");
  const clearBtn = document.getElementById("ia-ai-clear");
  if (!listEl) return;
  if (!Array.isArray(shell.customAiRoster)) shell.customAiRoster = [];

  const renderRoster = () => {
    listEl.replaceChildren();
    if (!shell.customAiRoster.length) {
      const empty = document.createElement("div");
      empty.style.opacity = "0.78";
      empty.textContent = "Using retail ais*.cfg arena roster (click + Add AI to customize up to 7 opponents).";
      listEl.appendChild(empty);
      return;
    }
    const rides = (shell.garage?.vehicles || []).slice(0, 39);
    shell.customAiRoster.forEach((bot, idx) => {
      const row = document.createElement("div");
      row.style.cssText = "display:grid;grid-template-columns:1.1fr 1.2fr 0.7fr 0.95fr auto;gap:3px;align-items:center;";

      const nameIn = document.createElement("input");
      nameIn.type = "text";
      nameIn.value = bot.name;
      nameIn.maxLength = 20;
      nameIn.style.cssText = "min-width:0;font:10px var(--mono);padding:2px 4px;";
      nameIn.addEventListener("input", () => { bot.name = nameIn.value.trim() || `Bot ${idx + 1}`; });

      const rideSel = document.createElement("select");
      rideSel.style.cssText = "min-width:0;font:10px var(--mono);padding:2px;";
      const rideOpts = rides.length
        ? rides.map((v) => ({ vdf: v.vdf, label: v.name }))
        : [
            { vdf: "litstock.vdf", label: "'69 Dover Lightning" },
            { vdf: "fiasport.vdf", label: "'82 Fiarello 803GHBs" },
            { vdf: "vanstock.vdf", label: "'75 Courser Van" },
            { vdf: "busstock.vdf", label: "'82 Moth Dudehauler" },
          ];
      for (const r of rideOpts) {
        const o = document.createElement("option");
        o.value = r.vdf;
        o.textContent = r.label;
        if (r.vdf.toLowerCase() === String(bot.vdf_file || "").toLowerCase()) o.selected = true;
        rideSel.appendChild(o);
      }
      rideSel.addEventListener("change", () => { bot.vdf_file = rideSel.value; });

      const teamSel = document.createElement("select");
      teamSel.style.cssText = "min-width:0;font:10px var(--mono);padding:2px;";
      for (const [val, lbl] of [[0, "FFA"], [1, "Blue"], [2, "Red"], [3, "Gold"], [4, "Grey"]]) {
        const o = document.createElement("option");
        o.value = String(val);
        o.textContent = lbl;
        if (Number(bot.team) === val) o.selected = true;
        teamSel.appendChild(o);
      }
      teamSel.addEventListener("change", () => { bot.team = Number(teamSel.value) || 0; });

      const aggrSel = document.createElement("select");
      aggrSel.style.cssText = "min-width:0;font:10px var(--mono);padding:2px;";
      RETAIL_AI_AGGRESSION_LABELS.forEach((lbl, lvl) => {
        const o = document.createElement("option");
        o.value = String(lvl);
        o.textContent = lbl;
        if (Number(bot.aggression) === lvl) o.selected = true;
        aggrSel.appendChild(o);
      });
      aggrSel.addEventListener("change", () => { bot.aggression = Math.max(0, Math.min(4, Number(aggrSel.value) || 0)); });

      const delBtn = document.createElement("button");
      delBtn.type = "button";
      delBtn.textContent = "×";
      delBtn.title = "Remove AI driver";
      delBtn.style.cssText = "padding:1px 5px;font:700 11px var(--mono);";
      delBtn.addEventListener("click", () => {
        shell.customAiRoster.splice(idx, 1);
        renderRoster();
      });

      row.append(nameIn, rideSel, teamSel, aggrSel, delBtn);
      listEl.appendChild(row);
    });
  };

  addBtn?.addEventListener("click", () => {
    if (shell.customAiRoster.length >= 7) return;
    const idx = shell.customAiRoster.length;
    const rides = shell.garage?.vehicles || [];
    const pick = rides.length ? rides[idx % rides.length].vdf : "litstock.vdf";
    shell.customAiRoster.push({
      name: DEFAULT_CUSTOM_AI_NAMES[idx % DEFAULT_CUSTOM_AI_NAMES.length],
      vdf_file: pick,
      team: (idx % 2) + 1,
      aggression: 2,
    });
    renderRoster();
  });

  clearBtn?.addEventListener("click", () => {
    shell.customAiRoster = [];
    renderRoster();
  });

  renderRoster();
  bindHostCustomAiRosterUi();
}

function bindHostCustomAiRosterUi() {
  const listEl = document.getElementById("host-ai-roster-list");
  const addBtn = document.getElementById("host-ai-add");
  const clearBtn = document.getElementById("host-ai-clear");
  if (!listEl || listEl.dataset.bound === "1") return;
  listEl.dataset.bound = "1";
  if (!Array.isArray(shell.hostCustomAiRoster)) shell.hostCustomAiRoster = [];

  const renderHostRoster = () => {
    listEl.replaceChildren();
    if (!shell.hostCustomAiRoster.length) {
      const empty = document.createElement("div");
      empty.style.opacity = "0.78";
      empty.textContent = "Using AI Bots count above (click + Add AI for per-bot rides & 5-level aggression).";
      listEl.appendChild(empty);
      return;
    }
    const rides = (shell.garage?.vehicles || []).slice(0, 39);
    shell.hostCustomAiRoster.forEach((bot, idx) => {
      const row = document.createElement("div");
      row.style.cssText = "display:grid;grid-template-columns:1.1fr 1.2fr 0.7fr 0.95fr auto;gap:3px;align-items:center;";

      const nameIn = document.createElement("input");
      nameIn.type = "text";
      nameIn.value = bot.name;
      nameIn.maxLength = 20;
      nameIn.style.cssText = "min-width:0;font:10px var(--mono);padding:2px 4px;";
      nameIn.addEventListener("input", () => { bot.name = nameIn.value.trim() || `Bot ${idx + 1}`; });

      const rideSel = document.createElement("select");
      rideSel.style.cssText = "min-width:0;font:10px var(--mono);padding:2px;";
      const rideOpts = rides.length
        ? rides.map((v) => ({ vdf: v.vdf, label: v.name }))
        : [
            { vdf: "litstock.vdf", label: "'69 Dover Lightning" },
            { vdf: "fiasport.vdf", label: "'82 Fiarello 803GHBs" },
            { vdf: "vanstock.vdf", label: "'75 Courser Van" },
            { vdf: "busstock.vdf", label: "'82 Moth Dudehauler" },
          ];
      for (const r of rideOpts) {
        const o = document.createElement("option");
        o.value = r.vdf;
        o.textContent = r.label;
        if (r.vdf.toLowerCase() === String(bot.vdf_file || "").toLowerCase()) o.selected = true;
        rideSel.appendChild(o);
      }
      rideSel.addEventListener("change", () => { bot.vdf_file = rideSel.value; });

      const teamSel = document.createElement("select");
      teamSel.style.cssText = "min-width:0;font:10px var(--mono);padding:2px;";
      for (const [val, lbl] of [[0, "FFA"], [1, "Blue"], [2, "Red"], [3, "Gold"], [4, "Grey"]]) {
        const o = document.createElement("option");
        o.value = String(val);
        o.textContent = lbl;
        if (Number(bot.team) === val) o.selected = true;
        teamSel.appendChild(o);
      }
      teamSel.addEventListener("change", () => { bot.team = Number(teamSel.value) || 0; });

      const aggrSel = document.createElement("select");
      aggrSel.style.cssText = "min-width:0;font:10px var(--mono);padding:2px;";
      RETAIL_AI_AGGRESSION_LABELS.forEach((lbl, lvl) => {
        const o = document.createElement("option");
        o.value = String(lvl);
        o.textContent = lbl;
        if (Number(bot.aggression) === lvl) o.selected = true;
        aggrSel.appendChild(o);
      });
      aggrSel.addEventListener("change", () => { bot.aggression = Math.max(0, Math.min(4, Number(aggrSel.value) || 0)); });

      const delBtn = document.createElement("button");
      delBtn.type = "button";
      delBtn.textContent = "×";
      delBtn.title = "Remove AI driver";
      delBtn.style.cssText = "padding:1px 5px;font:700 11px var(--mono);";
      delBtn.addEventListener("click", () => {
        shell.hostCustomAiRoster.splice(idx, 1);
        renderHostRoster();
      });

      row.append(nameIn, rideSel, teamSel, aggrSel, delBtn);
      listEl.appendChild(row);
    });
  };

  addBtn?.addEventListener("click", () => {
    if (shell.hostCustomAiRoster.length >= 7) return;
    const idx = shell.hostCustomAiRoster.length;
    const rides = shell.garage?.vehicles || [];
    const pick = rides.length ? rides[idx % rides.length].vdf : "litstock.vdf";
    shell.hostCustomAiRoster.push({
      name: DEFAULT_CUSTOM_AI_NAMES[idx % DEFAULT_CUSTOM_AI_NAMES.length],
      vdf_file: pick,
      team: (idx % 2) + 1,
      aggression: 2,
    });
    renderHostRoster();
  });

  clearBtn?.addEventListener("click", () => {
    shell.hostCustomAiRoster = [];
    renderHostRoster();
  });

  renderHostRoster();
}

function renderInstantActionPresets() {
  if (!dom.iaPresetsBody) return;
  const presets = shell.garage?.instant_presets || [];
  const selectedArena = dom.ddQuickArena?.value || currentArenaId();
  const modeShort = {
    killfest: "Kill Fest",
    ctt: "Trout",
    potato: "Potato",
    scored: "Scored",
    race: "Race",
  };
  dom.iaPresetsBody.replaceChildren(
    ...presets.map((p) => {
      const tr = document.createElement("tr");
      if (p.arena === selectedArena) tr.className = "selected";
      const tdName = document.createElement("td");
      tdName.textContent = p.name || "";
      const tdArena = document.createElement("td");
      tdArena.textContent = p.arena || "";
      const tdMode = document.createElement("td");
      const pMode = p.mode || "killfest";
      const bots = Number.isFinite(Number(p.ai_bots)) ? Number(p.ai_bots) : 3;
      const lim = Number(p.condition_limit) || 0;
      tdMode.textContent = `${modeShort[pMode] || pMode}${lim ? ` (${lim})` : ""} · ${bots} AI`;
      tr.append(tdName, tdArena, tdMode);
      tr.addEventListener("click", () => {
        if (dom.ddQuickArena) dom.ddQuickArena.value = p.arena;
        if (dom.ddQuickMode && p.mode) dom.ddQuickMode.value = p.mode;
        if (dom.ddQuickBots && Number.isFinite(Number(p.ai_bots))) {
          dom.ddQuickBots.value = String(Math.max(0, Math.min(7, Number(p.ai_bots))));
        }
        shell.quickConditionLimit = lim;
        if (dom.iaPresetDesc) dom.iaPresetDesc.textContent = p.description;
        renderInstantActionPresets();
      });
      return tr;
    }),
  );
  const active = presets.find((p) => p.arena === selectedArena) || presets[0];
  if (dom.iaPresetDesc && active) dom.iaPresetDesc.textContent = active.description;
}

async function loadVehiclesCatalog() {
  const g = await fetchJson(`${assetBaseUrl()}/api/garage`);
  const list = g?.vehicles || (await fetchJson(`${assetBaseUrl()}/api/vehicles`));
  if (!list?.length) return;
  shell.garage = g;
  shell.vehicles = list;
  shell.poetryClips = g?.poetry_clips || [];
  if (dom.vehicleSelect) {
    const prev = dom.vehicleSelect.value || "litstock.vdf";
    dom.vehicleSelect.replaceChildren(
      ...list.map((v) => new Option(`${v.name} [${v.class}]`, v.vdf)),
    );
    dom.vehicleSelect.value = prev;
  }
  if (dom.ddGarageCount) dom.ddGarageCount.textContent = `${list.length} MODELS`;

  if (g?.grids) {
    shell.tetris = new TetrisGarage({
      catalog: g,
      uiAssetUrl,
      getCustomPaints: (car) => {
        const out = [...shell.overlay];
        const prefix = String(car?.vdf || "").slice(0, 3).toLowerCase();
        if (prefix.length === 3 && shell.local?.index) {
          for (const key of shell.local.index.keys()) {
            const base = key.split("/").pop() || key;
            if (base.startsWith(prefix) && base.endsWith(".tga")) {
              const mid = base.slice(3, -4);
              if (mid.length > 0 && /^\d+$/.test(mid)) out.push(base);
            }
          }
        }
        return out;
      },
      onNavigate: (scr) => showDynaDyne(scr),
      onStateChange: (car, st) => {
        if (shell.tetris) shell.userPickedGarageVdf = true;
        shell.selectedGarageVdf = car.vdf;
        updateVehiclePreviews(car, st);
      },
      onEquipVdf: async (vdfFile, vdfText, closeAfter) => {
        shell.userPickedGarageVdf = true;
        shell.selectedGarageVdf = vdfFile;
        shell.pendingCustomVdf = vdfText;
        shell.mpUsingCustomVdf = true;
        shell.mpPendingClearCustomVdf = false;
        shell.mpSentVdfHash = "";
        if (dom.vehicleSelect) dom.vehicleSelect.value = vdfFile;
        if (closeAfter && !shell.wasm) {
          const a = dom.ddQuickArena?.value || currentArenaId();
          if (!(await ensureClientStarted({ arena: a }))) return;
          startArenaMusic(currentArenaId());
        } else if (shell.wasm?.apply_custom_vdf) {
          shell.wasm.apply_custom_vdf(vdfText);
        } else {
          shell.wasm?.set_player_vehicle(vdfFile);
        }
        if (closeAfter) hideDynaDyne();
      },
    });
    shell.tetris.wireEvents();
    if (shell.mpRoomRules) {
      shell.tetris.setRoomRules?.(shell.mpRoomRules);
    }
    window.__i82SyncLostRides?.();
  }
  renderInstantActionPresets();
}

function playTaurusPoetry() {
  if (shell.musicMuted || !shell.poetryClips.length) return;
  const pick = shell.poetryClips[Math.floor(Math.random() * shell.poetryClips.length)];
  // Retail master.vol Poetry_Data sequence: Skye Request -> Taurus Poem -> Skye Thanks (or NotNow).
  playPoetrySequence(pick, 0.85);
}

const DYNA_RIM_VARS = [
  ["--dd-key-red-bg", "sgbnrd11.rim"],
  ["--dd-key-red-hover", "sgbnrd12.rim"],
  ["--dd-key-red-active", "sgbnrd13.rim"],
  ["--dd-key-orange-bg", "sgbnor11.rim"],
  ["--dd-key-orange-hover", "sgbnor12.rim"],
  ["--dd-key-orange-active", "sgbnor13.rim"],
  ["--dd-key-blue-bg", "sgbnbl11.rim"],
  ["--dd-key-blue-hover", "sgbnbl12.rim"],
  ["--dd-key-blue-active", "sgbnbl13.rim"],
  ["--dd-key-green-bg", "sgbngr11.rim"],
  ["--dd-key-green-hover", "sgbngr12.rim"],
  ["--dd-key-green-active", "sgbngr13.rim"],
  ["--dd-keys-tray-bg", "sgbbbbb1.rim"],
  ["--dd-pushbtn-bg", "smannn11.rim"],
  ["--dd-pushbtn-hover", "smannn12.rim"],
  ["--dd-pushbtn-active", "smannn13.rim"],
  ["--dd-tab-bg", "svc_bn11.rim"],
  ["--dd-tab-hover", "svc_bn12.rim"],
  ["--dd-tab-active", "svc_bn13.rim"],
  ["--dd-smallbtn-bg", "ssbnm11.rim"],
  ["--dd-smallbtn-hover", "ssbnm12.rim"],
  ["--dd-smallbtn-active", "ssbnm13.rim"],
  ["--dd-widebtn-bg", "ssbtl11.rim"],
  ["--dd-widebtn-hover", "ssbtl12.rim"],
  ["--dd-widebtn-active", "ssbtl13.rim"],
  ["--dd-keyslot-bg", "sokeys01.rim"],
  ["--dd-keyslot-focus", "sokeys02.rim"],
  ["--dd-check-unchecked-bg", "sscheku1.rim"],
  ["--dd-check-unchecked-hover", "sscheku2.rim"],
  ["--dd-check-unchecked-active", "sscheku3.rim"],
  ["--dd-check-checked-bg", "sschekc1.rim"],
  ["--dd-check-checked-hover", "sschekc2.rim"],
  ["--dd-check-checked-active", "sschekc3.rim"],
  ["--dd-mp-info-bg", "smplbyin.rim"],
  ["--dd-mp-chat-bg", "smplnyct.rim"],
  ["--dd-mp-chat-input-bg", "smplbyic.rim"],
  ["--dd-mp-roster-bg", "smpjnply.rim"],
  ["--dd-mp-games-bg", "smplbygm.rim"],
  ["--dd-mp-launched-icon", "launched.rim"],
  ["--dd-mp-locked-icon", "locked.rim"],
  ["--dd-mp-open-icon", "open.rim"],
];

function updateMpScreenBg() {
  if ((!shell.hosted && !shell.local) || !dom.ddScreenMp) return;
  const connected = shell.mpWs?.readyState === WebSocket.OPEN;
  let bg = "smplbybg.rim";
  let aiBg = "smphnaip.rim";
  if (connected) {
    const isHost = shell.mpPeerId != null && shell.mpPeerId === shell.mpHostPeerId;
    bg = isHost ? "smphngbg.rim" : "smpjngbg.rim";
    aiBg = isHost ? "smphnaip.rim" : "smpjnaip.rim";
  }
  dom.ddScreenMp.style.backgroundImage = `url("${uiAssetUrl(bg)}")`;
  const aiControls = document.getElementById("dd-mp-ai-controls");
  if (aiControls) {
    aiControls.style.backgroundImage = `linear-gradient(rgba(6,11,17,0.68), rgba(6,11,17,0.78)), url("${uiAssetUrl(aiBg)}")`;
    aiControls.style.backgroundSize = "100% 100%";
  }
}

function applyDynaDyneSkins() {
  if (!shell.hosted && !shell.local) return;
  const cursorCss = `url("${uiAssetUrl("spointr0.tga")}") 0 0, auto`;
  const rootStyle = document.documentElement.style;
  rootStyle.setProperty("--dd-cursor", cursorCss);
  rootStyle.setProperty("--dd-result-bg", `url("${uiAssetUrl("smpgrsbg.rim")}")`);
  for (const [varName, rimFile] of DYNA_RIM_VARS) {
    rootStyle.setProperty(varName, `url("${uiAssetUrl(rimFile)}")`);
  }
  for (const el of [document.getElementById("dd-shell"), dom.ddOverlay, dom.ddConsole, dom.ddMatchResult]) {
    if (el) el.style.cursor = cursorCss;
  }
  dom.ddConsole.style.backgroundImage = `url("${uiAssetUrl("smannbg.rim")}")`;
  dom.ddScreenMain.style.backgroundImage = `url("${uiAssetUrl("smannbg.rim")}")`;
  if (dom.ddSplashBay) dom.ddSplashBay.style.backgroundImage = `url("${uiAssetUrl("smannwn.rim")}")`;
  if (dom.ddHeroArt) dom.ddHeroArt.style.backgroundImage = `url("${uiAssetUrl("smanstu2.rim")}")`;
  if (dom.ddScreenInstant) {
    dom.ddScreenInstant.style.backgroundImage = `url("${uiAssetUrl("siawbg01.rim")}")`;
    const iaPresetsBay = document.getElementById("ia-presets-bay");
    if (iaPresetsBay) {
      iaPresetsBay.style.backgroundImage = `linear-gradient(rgba(6,11,17,0.74), rgba(6,11,17,0.84)), url("${uiAssetUrl("sialbbg1.rim")}")`;
      iaPresetsBay.style.backgroundSize = "100% 100%";
    }
    const iaSetupBay = document.getElementById("ia-setup-bay");
    if (iaSetupBay) {
      iaSetupBay.style.backgroundImage = `linear-gradient(rgba(6,11,17,0.74), rgba(6,11,17,0.84)), url("${uiAssetUrl("siawbggs.rim")}")`;
      iaSetupBay.style.backgroundSize = "100% 100%";
    }
  }
  updateMpScreenBg();
  if (dom.ddScreenHost) dom.ddScreenHost.style.backgroundImage = `url("${uiAssetUrl("smpgscbg.rim")}")`;
  for (const aiListId of ["ia-ai-roster-list", "host-ai-roster-list"]) {
    const el = document.getElementById(aiListId);
    if (el) {
      el.style.backgroundImage = `linear-gradient(rgba(6,11,17,0.78), rgba(6,11,17,0.88)), url("${uiAssetUrl("siaaibg2.rim")}")`;
      el.style.backgroundSize = "100% 100%";
    }
  }
  dom.ddScreenGarage.style.backgroundImage = `url("${uiAssetUrl("svcwbg01.rim")}")`;
  const tgInfoBox = document.getElementById("tg-info-box");
  if (tgInfoBox) {
    tgInfoBox.style.backgroundImage = `linear-gradient(rgba(6,11,17,0.72), rgba(6,11,17,0.82)), url("${uiAssetUrl("svcwbg02.rim")}")`;
    tgInfoBox.style.backgroundSize = "100% 100%";
  }
  const tgCostBay = document.getElementById("tg-cost-bay");
  if (tgCostBay) {
    tgCostBay.style.backgroundImage = `linear-gradient(rgba(6,11,17,0.74), rgba(6,11,17,0.84)), url("${uiAssetUrl("svcwbg03.rim")}")`;
    tgCostBay.style.backgroundSize = "100% 100%";
  }
  if (dom.ddScreenChassis) {
    dom.ddScreenChassis.style.backgroundImage = `url("${uiAssetUrl("smpchssbg.rim")}")`;
    const pcVarBay = document.getElementById("pc-variant-bay");
    if (pcVarBay) {
      pcVarBay.style.backgroundImage = `linear-gradient(rgba(6,11,17,0.74), rgba(6,11,17,0.84)), url("${uiAssetUrl("smselpbg.rim")}")`;
      pcVarBay.style.backgroundSize = "100% 100%";
    }
  }
  const mpNameField = document.getElementById("dd-mp-name");
  if (mpNameField) {
    mpNameField.style.backgroundImage = `linear-gradient(rgba(5,10,16,0.72), rgba(5,10,16,0.82)), url("${uiAssetUrl("smplstnm.rim")}")`;
    mpNameField.style.backgroundSize = "100% 100%";
  }
  if (dom.ddScreenRepaint) dom.ddScreenRepaint.style.backgroundImage = `url("${uiAssetUrl("sgvcrp01.rim")}")`;
  if (dom.ddScreenLost) {
    dom.ddScreenLost.style.backgroundImage = `url("${uiAssetUrl("smplbybg.rim")}")`;
    const b1 = document.getElementById("lost-bike-art-1");
    const b2 = document.getElementById("lost-bike-art-2");
    if (b1) {
      const u1 = uiAssetUrl("cftbik01.rim");
      if (b1.dataset.boundUrl !== u1) {
        b1.src = u1;
        b1.dataset.boundUrl = u1;
      }
    }
    if (b2) {
      const u2 = uiAssetUrl("cftbik02.rim");
      if (b2.dataset.boundUrl !== u2) {
        b2.src = u2;
        b2.dataset.boundUrl = u2;
      }
    }
    populateLostVaultInspector();
  }
  if (dom.ddScreenTrip) {
    dom.ddScreenTrip.style.backgroundImage = `linear-gradient(rgba(6,11,17,0.74), rgba(6,11,17,0.82)), url("${uiAssetUrl("sls2bx11.rim")}")`;
    const chaptersBay = document.getElementById("trip-chapters-bay");
    if (chaptersBay) {
      chaptersBay.style.backgroundImage = `linear-gradient(rgba(6,11,17,0.74), rgba(6,11,17,0.84)), url("${uiAssetUrl("sls2lbbg.rim")}")`;
      chaptersBay.style.backgroundSize = "100% 100%";
    }
    const savesList = document.getElementById("trip-saves-list");
    if (savesList) {
      savesList.style.backgroundImage = `linear-gradient(rgba(6,11,17,0.76), rgba(6,11,17,0.84)), url("${uiAssetUrl("sls1lbbg.rim")}")`;
      savesList.style.backgroundSize = "100% 100%";
    }
  }
  if (dom.ddScreenTraining) {
    dom.ddScreenTraining.style.backgroundImage = `linear-gradient(rgba(6,11,17,0.68), rgba(6,11,17,0.78)), url("${uiAssetUrl("stropbg1.rim")}")`;
  }
  if (dom.ddScreenOptions) {
    dom.ddScreenOptions.style.backgroundImage = `url("${uiAssetUrl("sopwnbg1.rim")}")`;
    const kbBay = document.getElementById("opt-kb-bay");
    if (kbBay) {
      kbBay.style.backgroundImage = `linear-gradient(rgba(6,11,17,0.72), rgba(6,11,17,0.82)), url("${uiAssetUrl("sokeysbg.rim")}")`;
      kbBay.style.backgroundSize = "100% 100%";
    }
  }
  const resConsole = dom.ddMatchResult?.querySelector(".dd-result-console");
  if (resConsole) {
    resConsole.style.backgroundImage = `linear-gradient(rgba(8,10,14,0.58), rgba(8,10,14,0.68)), url("${uiAssetUrl("smpstsbg.rim")}")`;
    resConsole.style.backgroundSize = "100% 100%";
  }
  const resStandings = dom.ddMatchResult?.querySelector(".dd-result-standings");
  if (resStandings) {
    resStandings.style.backgroundImage = `linear-gradient(rgba(5,10,16,0.72), rgba(5,10,16,0.82)), url("${uiAssetUrl("smpgrpls.rim")}")`;
    resStandings.style.backgroundSize = "100% 100%";
  }
  const resChat = document.getElementById("dd-result-chat-wrap");
  if (resChat) {
    resChat.style.backgroundImage = `linear-gradient(rgba(5,10,16,0.76), rgba(5,10,16,0.84)), url("${uiAssetUrl("smplbych.rim")}")`;
    resChat.style.backgroundSize = "100% 100%";
  }
}

function syncMenuActiveGameState() {
  const active = Boolean(shell.wasm);
  const retBtn = document.getElementById("dd-btn-return-arena");
  if (retBtn) {
    retBtn.hidden = false;
    retBtn.innerHTML = active
      ? 'Return To Arena <small>ESC</small>'
      : 'Exit / Drive <small>ESC</small>';
  }
  const driveBtn = document.getElementById("dd-btn-drive-now");
  if (driveBtn) driveBtn.textContent = active ? "Drive Now [ESC]" : "Quick Drive";
  if (dom.ddMainStatus) {
    dom.ddMainStatus.textContent = active
      ? "ARENA READY — PRESS ESC OR DRIVE NOW"
      : "MAIN MENU — SELECT A GAME MODE TO LAUNCH";
  }
  document.querySelectorAll('#dd-screen-options [data-dd-action="resume"], #dd-screen-credits [data-dd-action="resume"]').forEach((btn) => {
    btn.hidden = !active;
  });
}

function showDynaDyne(screenName) {
  if (!dom.ddOverlay) return;
  applyDynaDyneSkins();
  syncMenuActiveGameState();
  dom.ddOverlay.hidden = false;
  document.body.classList.remove("in-game");
  const screens = {
    main: dom.ddScreenMain,
    instant: dom.ddScreenInstant,
    mp: dom.ddScreenMp,
    host: dom.ddScreenHost,
    garage: dom.ddScreenGarage,
    chassis: dom.ddScreenChassis,
    repaint: dom.ddScreenRepaint,
    lost: dom.ddScreenLost,
    trip: dom.ddScreenTrip,
    training: dom.ddScreenTraining,
    options: dom.ddScreenOptions,
    credits: dom.ddScreenCredits,
  };
  for (const [key, el] of Object.entries(screens)) {
    if (el) el.hidden = key !== screenName;
  }
  if (screenName !== "credits") stopCreditsScreen();
  if (dom.ddQuickMode && dom.modeSelect) dom.ddQuickMode.value = dom.modeSelect.value;
  if (dom.ddMpMode && dom.modeSelect) dom.ddMpMode.value = dom.modeSelect.value;
  if (screenName === "mp") refreshLobbyRooms();
  if (screenName === "host") {
    if (dom.hostCallsign && !dom.hostCallsign.value) dom.hostCallsign.value = dom.ddMpName?.value || shell.mpName;
    if (dom.hostName && !dom.hostName.value) dom.hostName.value = `${dom.hostCallsign?.value || shell.mpName}'s Game`;
    if (dom.hostErr) dom.hostErr.textContent = "";
  }
  if (screenName === "instant") renderInstantActionPresets();
  if (screenName === "trip") renderTripScreen();
  if (screenName === "training") renderTrainingScreen();
  if (screenName === "options") renderKeyConfigTable();
  if (screenName === "credits") openCreditsScreen();
  if (screenName === "garage") shell.tetris?.renderCustomizer();
  if (screenName === "chassis") shell.tetris?.renderChassisScreen();
  if (screenName === "repaint") shell.tetris?.renderRepaintScreen();
  syncMissionEscMenuBar();
  syncTouchControlsVisibility();
}

const creditsState = {
  loaded: false,
  paused: false,
  rafId: 0,
  lastTs: 0,
  scrollY: 0,
  audio: null,
  audioBlobUrl: null,
  resumedArenaMusic: false,
};

function parseRetailCreditHtml(rawText) {
  const lines = String(rawText || "").replace(/\r\n/g, "\n").split("\n");
  const out = [];
  let sizePx = 15;
  let colorCss = "#eef5ff";
  let bold = false;
  for (const rawLine of lines) {
    let line = rawLine;
    if (/<E>/i.test(line)) {
      out.push('<div style="height:22px;margin:10px auto;width:160px;border-bottom:1px solid rgba(255,190,59,0.28);"></div>');
      continue;
    }
    const tagRe = /<(\/?)(t|p|c)(?::([^>]+))?>/gi;
    let m;
    while ((m = tagRe.exec(line)) !== null) {
      const closing = m[1] === "/";
      const kind = m[2].toLowerCase();
      const val = (m[3] || "").trim();
      if (kind === "t") {
        bold = !closing && /bd|bold/i.test(val);
      } else if (kind === "p") {
        const pt = closing ? 14 : Number(val);
        sizePx = Number.isFinite(pt) && pt > 0 ? Math.round(pt * 1.15) : 15;
      } else if (kind === "c") {
        if (closing) {
          colorCss = "#eef5ff";
        } else {
          const rgb = val.split(",").map((n) => Math.max(0, Math.min(255, Number(n.trim()) || 0)));
          if (rgb.length === 3) colorCss = `rgb(${rgb[0]},${rgb[1]},${rgb[2]})`;
        }
      }
    }
    const text = line.replace(/<[^>]+>/g, "").trim();
    if (!text) {
      out.push('<div style="height:8px;"></div>');
      continue;
    }
    const weight = bold || sizePx >= 20 ? 700 : 500;
    const tracking = sizePx >= 24 ? "0.10em" : sizePx >= 20 ? "0.04em" : "0.02em";
    out.push(
      `<div style="font-size:${sizePx}px;line-height:1.38;font-weight:${weight};letter-spacing:${tracking};color:${colorCss};">${escapeHtml(text)}</div>`,
    );
  }
  return out.join("");
}

function stopCreditsScreen() {
  if (creditsState.rafId) {
    cancelAnimationFrame(creditsState.rafId);
    creditsState.rafId = 0;
  }
  if (creditsState.audio) {
    try {
      creditsState.audio.pause();
      creditsState.audio.currentTime = 0;
    } catch {}
  }
  if (creditsState.resumedArenaMusic && shell.musicAudio && !shell.musicMuted) {
    shell.musicAudio.play().catch(() => {});
  }
  creditsState.resumedArenaMusic = false;
}

async function openCreditsScreen() {
  if (dom.creditsStage) {
    const bgUrl = uiAssetUrl("socredit.rim");
    dom.creditsStage.style.backgroundImage = `url("${bgUrl}")`;
  }
  if (!creditsState.loaded && dom.creditsRoll) {
    try {
      let text = "";
      if (shell.local) {
        const found = localRead(shell.local.index, "credit.txt");
        if (found) {
          text = new TextDecoder("windows-1252").decode(await readEntry(found.entry));
        }
      }
      if (!text) {
        const res = await fetch(`${assetBaseUrl()}/assets/file/credit.txt`);
        if (res.ok) text = await res.text();
      }
      if (text) {
        dom.creditsRoll.innerHTML = parseRetailCreditHtml(text);
        creditsState.loaded = true;
        if (dom.creditsStatus) {
          dom.creditsStatus.textContent = "RETAIL CREDIT.TXT · SOCREDIT.TGA · CREDITS.WAV";
        }
      } else {
        dom.creditsRoll.textContent = "Retail credit.txt not found in loaded game directory.";
      }
    } catch (err) {
      dom.creditsRoll.textContent = `Could not load retail credit.txt (${err?.message || err}).`;
    }
  }
  creditsState.paused = false;
  creditsState.scrollY = 0;
  if (dom.creditsScroll) dom.creditsScroll.scrollTop = 0;
  if (dom.creditsToggle) dom.creditsToggle.textContent = "Pause Scroll";

  // i82.ldl creditbox: executesound "credits.wav" (164s) -> engagesound "end.wav" (223s)
  if (shell.musicAudio && !shell.musicAudio.paused) {
    creditsState.resumedArenaMusic = true;
    shell.musicAudio.pause();
  }
  const loadCreditsTrack = async (trackName) => {
    if (!creditsState.audio) creditsState.audio = new Audio();
    creditsState.audio.volume = Math.max(0, Math.min(1, shell.volMusic ?? 0.5));
    if (creditsState.audioBlobUrl) {
      URL.revokeObjectURL(creditsState.audioBlobUrl);
      creditsState.audioBlobUrl = null;
    }
    if (shell.local) {
      const found = localRead(shell.local.index, trackName);
      if (!found) return false;
      const bytes = await readEntry(found.entry);
      creditsState.audioBlobUrl = URL.createObjectURL(new Blob([bytes], { type: "audio/wav" }));
      creditsState.audio.src = creditsState.audioBlobUrl;
      return true;
    }
    if (shell.hosted) {
      creditsState.audio.src = `${assetBaseUrl()}/assets/file/${trackName}`;
      return true;
    }
    return false;
  };
  if (!shell.musicMuted) {
    try {
      const playlist = ["credits.wav", "end.wav"];
      let idx = 0;
      if (!creditsState.audio) creditsState.audio = new Audio();
      creditsState.audio.loop = false;
      creditsState.audio.onended = async () => {
        if (!dom.ddScreenCredits || dom.ddScreenCredits.hidden || dom.ddOverlay?.hidden) return;
        idx = (idx + 1) % playlist.length;
        if (await loadCreditsTrack(playlist[idx])) {
          creditsState.audio.currentTime = 0;
          creditsState.audio.play().catch(() => {});
        }
      };
      if (await loadCreditsTrack(playlist[0])) {
        creditsState.audio.currentTime = 0;
        creditsState.audio.play().catch(() => {});
      }
    } catch {}
  }

  creditsState.lastTs = performance.now();
  const step = (ts) => {
    if (!dom.ddScreenCredits || dom.ddScreenCredits.hidden || dom.ddOverlay?.hidden) {
      creditsState.rafId = 0;
      return;
    }
    const dt = Math.min(0.1, Math.max(0, (ts - creditsState.lastTs) / 1000));
    creditsState.lastTs = ts;
    if (!creditsState.paused && dom.creditsScroll) {
      const maxScroll = Math.max(0, dom.creditsScroll.scrollHeight - dom.creditsScroll.clientHeight);
      if (maxScroll > 0) {
        creditsState.scrollY = dom.creditsScroll.scrollTop + dt * 32;
        if (creditsState.scrollY >= maxScroll) creditsState.scrollY = 0;
        dom.creditsScroll.scrollTop = creditsState.scrollY;
      }
    }
    creditsState.rafId = requestAnimationFrame(step);
  };
  if (creditsState.rafId) cancelAnimationFrame(creditsState.rafId);
  creditsState.rafId = requestAnimationFrame(step);
}

function syncMissionEscMenuBar() {
  const bar = document.getElementById("dd-escmenu-bar");
  const lbl = document.getElementById("dd-escmenu-label");
  if (!bar) return;
  const cur = (currentArenaId() || "").toLowerCase();
  const inMp = shell.mpWs?.readyState === WebSocket.OPEN;
  const activeMission =
    Boolean(shell.wasm) &&
    !inMp &&
    /^[ta]\d/i.test(cur) &&
    dom.modeSelect?.value !== "race";
  bar.hidden = !activeMission;
  if (activeMission && lbl) {
    const ch = TRIP_CHAPTERS.find((c) => c.id === cur);
    const title =
      cur === "a01"
        ? "Training Tape 1 — Driving Basics"
        : cur === "a02"
          ? "Training Tape 2 — Weapons & You"
          : ch
            ? ch.title
            : "Active Mission";
    lbl.textContent = `ESCMENU — ${cur.toUpperCase()}: ${title}`;
  }
}

function restartActiveMission() {
  const cur = (currentArenaId() || "").toLowerCase();
  if (!/^[ta]\d/i.test(cur)) return;
  if (cur === "a01" || cur === "a02") {
    launchTripMission(cur, {
      flow: "training",
      vehicle: cur === "a01" ? "pergen01.vdf" : "a02car.vdf",
    });
    return;
  }
  const ch = TRIP_CHAPTERS.find((c) => c.id === cur);
  launchTripMission(cur, {
    flow: "trip",
    vehicle: ch?.vehicle || "usercar.vdf",
  });
}

function hideDynaDyne() {
  if (!shell.wasm) return;
  stopCreditsScreen();
  if (dom.ddOverlay) dom.ddOverlay.hidden = true;
  document.body.classList.add("in-game");
  if (shell.gfxOptsDirty) shell.pushGfxOpts?.();
  dom.canvas?.focus();
  syncTouchControlsVisibility();
}

function formatRoomRulesLine(room) {
  if (!room) return "";
  const parts = [];
  const maxVal = Number(room.max_value) || 0;
  if (maxVal > 0) parts.push(`Max $${maxVal.toLocaleString()}`);
  const maxWeight = String(room.max_weight_class || "").trim().toLowerCase();
  if (maxWeight && maxWeight !== "any") {
    parts.push(`Max ${maxWeight[0].toUpperCase()}${maxWeight.slice(1)}`);
  }
  const flags = Array.isArray(room.restrict_flags) ? room.restrict_flags : [];
  for (const flag of flags) {
    const clean = String(flag || "").trim().replace(/_/g, " ");
    if (clean) parts.push(clean.replace(/\b\w/g, (c) => c.toUpperCase()));
  }
  if (room.auto_respawn) parts.push("Auto-Respawn");
  return parts.join(" · ");
}

const FIRST_BOT_ID = 1000;
const AI_SKILLS = ["Easy", "Med", "Hard"];

function isMpHost() {
  return shell.mpPeerId != null && shell.mpPeerId === shell.mpHostPeerId;
}

function isRoomBot(id) {
  return id >= FIRST_BOT_ID && id < FIRST_BOT_ID + shell.mpAiBots;
}

function limitBotOptions(select, openSlots) {
  if (!select) return;
  const limit = Math.max(0, Math.min(7, openSlots));
  for (const option of select.options) option.disabled = Number(option.value) > limit;
  if (Number(select.value) > limit) select.value = String(limit);
}

function syncMpAi(msg) {
  if (msg) {
    shell.mpAiBots = Math.max(0, Math.min(7, Number(msg.ai_bots) || 0));
    shell.mpAiDifficulty = Math.max(0, Math.min(2, Number(msg.ai_difficulty ?? 1)));
    if (typeof msg.sync_launch === "boolean") {
      shell.mpSyncLaunch = msg.sync_launch;
    }
    if (Array.isArray(msg.custom_bots)) {
      shell.mpCustomBots = msg.custom_bots;
    }
    for (const id of shell.mpBotNames.keys()) {
      if (!isRoomBot(id)) shell.mpBotNames.delete(id);
    }
  }
  if (dom.ddMpAiBots) dom.ddMpAiBots.value = String(shell.mpAiBots);
  if (dom.ddMpAiDiff) dom.ddMpAiDiff.value = String(shell.mpAiDifficulty);
  shell.wasm?.set_mp_ai_config?.(shell.mpAiBots, shell.mpAiDifficulty, isMpHost());
  if (isMpHost() && Array.isArray(shell.mpCustomBots) && shell.mpCustomBots.length > 0) {
    shell.wasm?.set_custom_ai_roster_json?.(JSON.stringify(shell.mpCustomBots));
  }
}

function sendMpMatch(arena, mode, bots = shell.mpAiBots, difficulty = shell.mpAiDifficulty) {
  if (!isMpHost() || shell.mpWs?.readyState !== WebSocket.OPEN) return;
  shell.mpWs.send(JSON.stringify({
    type: "set_match",
    arena,
    mode,
    ai_bots: bots,
    ai_difficulty: difficulty,
    sync_launch: typeof shell.mpSyncLaunch === "boolean" ? shell.mpSyncLaunch : undefined,
    custom_bots: Array.isArray(shell.mpCustomBots) && shell.mpCustomBots.length ? shell.mpCustomBots : undefined,
  }));
}

function renderSelectedRoomInfo() {
  const r = shell.mpRoomsList.find((x) => x.room === shell.mpSelectedRoomId) || shell.mpRoomsList[0];
  if (!r) {
    if (dom.ddMpGameInfo) dom.ddMpGameInfo.textContent = "Select a game or click Create Game.";
    if (dom.ddMpPwWrap) dom.ddMpPwWrap.hidden = true;
    return;
  }
  shell.mpSelectedRoomId = r.room;
  const rulesText = formatRoomRulesLine(r);
  if (dom.ddMpGameInfo) {
    dom.ddMpGameInfo.innerHTML =
      `<div style="color:var(--amber);font-weight:700;margin-bottom:3px;">${escapeHtml(r.name)}${r.has_password ? " [LOCKED]" : ""}${r.sync_launch ? " [SYNC LAUNCH]" : ""}</div>` +
      `<div>Host: <b>${escapeHtml(r.host)}</b> (${r.persistent ? "Official" : "Player Hosted"})</div>` +
      `<div>Arena: <b>${escapeHtml(r.arena)}</b> &middot; Mode: <b>${escapeHtml(r.mode)}</b> &middot; Slots: <b>${Number(r.players) + Number(r.ai_bots || 0)}/${Number(r.max_players) || 8}</b></div>` +
      (r.ai_bots ? `<span class="dd-ai-badge">${Number(r.ai_bots)} AI · ${AI_SKILLS[r.ai_difficulty] || "Med"}</span>` : "") +
      (rulesText ? `<div style="color:var(--amber);margin-top:3px;">Rules: <b>${escapeHtml(rulesText)}</b></div>` : "") +
      `<div style="color:#95b7cc;margin-top:4px;">${escapeHtml(r.description || "Open multiplayer arena")}</div>`;
  }
  if (dom.ddMpPwWrap) dom.ddMpPwWrap.hidden = !r.has_password;
}

async function refreshLobbyRooms() {
  const rooms = (await fetchJson(`${assetBaseUrl()}/api/rooms`)) || [];
  shell.mpRoomsList = rooms;
  if (!dom.ddRoomsBody) return;
  if (!rooms.length) {
    dom.ddRoomsBody.innerHTML = `<tr><td colspan="5" style="color:#8d94aa;">No active games &mdash; click Create Game!</td></tr>`;
    renderSelectedRoomInfo();
    return;
  }
  if (!rooms.some((r) => r.room === shell.mpSelectedRoomId)) {
    shell.mpSelectedRoomId = rooms[0].room;
  }
  dom.ddRoomsBody.replaceChildren(
    ...rooms.map((r) => {
      const tr = document.createElement("tr");
      if (r.room === shell.mpSelectedRoomId) tr.className = "selected";
      const badge = r.persistent ? "Official" : r.has_password ? "Locked" : "Hosted";
      const typeTd = document.createElement("td");
      if (shell.hosted) {
        const icon = document.createElement("img");
        icon.className = "dd-mp-status-icon";
        icon.src = uiAssetUrl(r.has_password ? "locked.rim" : "open.rim");
        icon.alt = "";
        typeTd.appendChild(icon);
      }
      typeTd.appendChild(document.createTextNode(badge));
      const slots = element("td", `${Number(r.players) + Number(r.ai_bots || 0)}/${r.max_players}`);
      if (r.ai_bots) {
        const ai = element("span", `${r.ai_bots} AI`);
        ai.className = "dd-ai-badge";
        ai.title = `AI skill · ${AI_SKILLS[r.ai_difficulty] || "Med"}`;
        slots.append(" ", ai);
      }
      tr.replaceChildren(
        element("td", r.name),
        element("td", r.arena),
        element("td", r.mode),
        slots,
        typeTd,
      );
      tr.addEventListener("click", () => {
        shell.mpSelectedRoomId = r.room;
        if (dom.ddMpErr) dom.ddMpErr.textContent = "";
        refreshLobbyRooms();
      });
      return tr;
    }),
  );
  renderSelectedRoomInfo();
}

function appendLobbyChat(sender, text) {
  if (dom.ddChatLog) {
    const line = document.createElement("div");
    line.textContent = `[${sender}] ${text}`;
    dom.ddChatLog.appendChild(line);
    dom.ddChatLog.scrollTop = dom.ddChatLog.scrollHeight;
  }
  if (dom.ddResultChatLog) {
    const line = document.createElement("div");
    line.textContent = `[${sender}] ${text}`;
    dom.ddResultChatLog.appendChild(line);
    dom.ddResultChatLog.scrollTop = dom.ddResultChatLog.scrollHeight;
  }
  if (dom.ingameChatLines) {
    const hudLine = document.createElement("div");
    hudLine.className = "ingame-chat-line";
    hudLine.textContent = `[${sender}] ${text}`;
    dom.ingameChatLines.appendChild(hudLine);
    while (dom.ingameChatLines.children.length > 5) {
      dom.ingameChatLines.removeChild(dom.ingameChatLines.firstChild);
    }
    window.setTimeout(() => hudLine.remove(), 11000);
  }
}

const TEAM_INFO = {
  1: { label: "Blue", cls: "team-1" },
  2: { label: "Red", cls: "team-2" },
  3: { label: "Gold", cls: "team-3" },
  4: { label: "Grey", cls: "team-4" },
};

const MODE_LABELS = {
  ctt: "Capture the Trout",
  potato: "Hot Potato",
  killfest: "Kill Fest",
  scored: "Scored",
  race: "Race",
};

function teamMeta(team) {
  return TEAM_INFO[Number(team)] || { label: "FFA", cls: "team-0" };
}

function makeTeamBadge(team) {
  const info = teamMeta(team);
  const badge = document.createElement("span");
  badge.className = `team-badge ${info.cls}`;
  badge.textContent = info.label;
  return badge;
}

function syncTeamSelectors(team) {
  const num = Number(team);
  const clamped = num === 0 ? 0 : Math.max(1, Math.min(4, num || 1));
  shell.mpTeam = clamped;
  const val = String(clamped);
  if (dom.teamSelect && dom.teamSelect.value !== val) dom.teamSelect.value = val;
  if (dom.ddMpTeam && dom.ddMpTeam.value !== val) dom.ddMpTeam.value = val;
  syncTopBarMissionControls();
}

function setLocalTeam(team, notifyServer = true) {
  const clamped = Math.max(1, Math.min(4, Number(team) || 1));
  syncTeamSelectors(clamped);
  shell.wasm?.set_local_team?.(clamped);
  if (notifyServer && shell.mpWs?.readyState === WebSocket.OPEN) {
    shell.mpWs.send(JSON.stringify({ type: "set_team", team: clamped }));
  }
  renderMpRoster();
}

function updateMatchResultControls() {
  if (!dom.ddResultRematch || !dom.ddResultStatus) return;
  const inMp = shell.mpWs?.readyState === WebSocket.OPEN;
  if (dom.ddResultChatWrap) dom.ddResultChatWrap.hidden = !inMp;
  if (inMp) {
    const isHost = shell.mpPeerId != null && shell.mpPeerId === shell.mpHostPeerId;
    dom.ddResultRematch.disabled = !isHost;
    dom.ddResultRematch.textContent = isHost ? "Rematch" : "Host Only";
    dom.ddResultStatus.textContent = isHost
      ? "You are the room host — click Rematch to restart for all players."
      : "Waiting for the room host to start a rematch, or click Change Arena.";
  } else {
    dom.ddResultRematch.disabled = false;
    dom.ddResultRematch.textContent = "Rematch";
    dom.ddResultStatus.textContent = "Click Rematch to reload the arena or Change Arena to pick a new match.";
  }
}

function hideMatchResult() {
  if (dom.ddMatchResult) dom.ddMatchResult.hidden = true;
  syncTouchControlsVisibility();
  shell.matchOverShown = false;
  shell.pendingMatchResult = null;
  shell.matchOverAtMs = 0;
  if (dom.ddResultStatus) dom.ddResultStatus.textContent = "";
}

// Retail DLL 0x100d8768..0x100d9881 waits strictly past a 20.0 s post-match celebration
// window (`match_exit_due`) before transitioning to result.ldl; players may also press
// Enter/Space in-world to jump straight to results.
function handleMatchOverPayload(payload = {}, forceOpen = false) {
  if (!payload || !payload.match_over) return;
  shell.pendingMatchResult = payload;
  if (shell.matchOverShown) return;
  if (forceOpen || payload.match_exit_due === true) {
    showMatchResult(payload);
    return;
  }
  if (payload.match_exit_due === false) {
    return;
  }
  // Remote snapshot without a host exit deadline: apply local 20.0 s retail fallback window.
  const now = performance.now();
  if (!shell.matchOverAtMs) shell.matchOverAtMs = now;
  if (now - shell.matchOverAtMs >= 20000) {
    showMatchResult(payload);
  }
}

function resolveResultDriverName(entry) {
  const vid = entry?.vid ?? entry?.vehicle_id;
  const botTag =
    vid != null && isRoomBot(vid)
      ? ` [BOT·${["E", "M", "H"][shell.mpAiDifficulty] || "M"}]`
      : "";
  if (entry?.name) return `${entry.name}${botTag}`;
  if (entry?.player_name) return `${entry.player_name}${botTag}`;
  if (vid != null) {
    if (vid === shell.mpPeerId || vid === 0) return shell.mpName;
    if (isRoomBot(vid)) return `${shell.mpBotNames.get(vid) || `AI #${vid - FIRST_BOT_ID + 1}`}${botTag}`;
    const peer = shell.mpPeers.get(vid);
    if (peer?.name) return peer.name;
    return `Driver #${vid}`;
  }
  return "Driver";
}

function showMatchResult(payload = {}) {
  if (!dom.ddMatchResult) return;
  const mode = String(payload.mode || dom.modeSelect?.value || "ctt").toLowerCase();
  const arena = String(payload.arena || currentArenaId()).toUpperCase();
  const teamScores = Array.isArray(payload.team_scores) ? payload.team_scores : [0, 0, 0, 0, 0];
  const rawScores = Array.isArray(payload.scores) ? payload.scores : [];
  const hasPackedRaceScore = mode === "race" && rawScores.some((s) => Number(s.score || 0) !== 0);

  const sortedScores = [...rawScores].sort((a, b) => {
    if (mode === "race") {
      if (hasPackedRaceScore) {
        return Number(b.score || 0) - Number(a.score || 0) || (b.laps || 0) - (a.laps || 0);
      }
      return (b.laps || 0) - (a.laps || 0) || (b.next_checkpoint || 0) - (a.next_checkpoint || 0) || (b.score || 0) - (a.score || 0);
    }
    if (mode === "scored") {
      return Math.trunc(Number(b.cash || 0)) - Math.trunc(Number(a.cash || 0)) || (b.score || 0) - (a.score || 0);
    }
    if (mode === "potato") {
      const netA = Number(a.wins || 0) - Number(a.losses || 0);
      const netB = Number(b.wins || 0) - Number(b.losses || 0);
      return netB - netA || (b.wins || 0) - (a.wins || 0) || (b.score || 0) - (a.score || 0);
    }
    return (b.score || 0) - (a.score || 0) || (b.kills || 0) - (a.kills || 0);
  });

  const RETAIL_COND_PLURAL = {
    scored: "Score",
    killfest: "Kills",
    potato: "Points",
    ctt: "Captures",
    race: "Laps",
  };
  if (dom.ddResultMeta) {
    const gname = shell.mpRoomName || arena;
    const condWord = RETAIL_COND_PLURAL[mode] || "Score";
    dom.ddResultMeta.textContent = `${gname}'s Game Results · The condition to win was based on number of ${condWord} (${arena})`;
  }

  let winnerText = "";
  const isTeamMode =
    mode === "ctt" ||
    (mode === "killfest" && (Number(payload.team_count || 0) >= 2 || shell.mpTeamCount >= 2));
  if (payload.winner_name) {
    winnerText = `Winner: ${payload.winner_name}`;
  } else if (Number(payload.winner_team) >= 1 && Number(payload.winner_team) <= 4) {
    winnerText = `Winner: ${teamMeta(payload.winner_team).label} Team`;
  } else if (isTeamMode) {
    const maxTeam = Math.max(2, Math.min(4, Number(payload.team_count || shell.mpTeamCount || 4)));
    let bestScore = -2147483647;
    let bestTeams = [];
    for (let t = 1; t <= maxTeam; t += 1) {
      const sc = Number(teamScores[t] || 0);
      if (sc > bestScore) {
        bestScore = sc;
        bestTeams = [t];
      } else if (sc === bestScore) {
        bestTeams.push(t);
      }
    }
    if (bestScore > 0 && bestTeams.length === 1) {
      winnerText = `Winner: ${teamMeta(bestTeams[0]).label} Team won with ${bestScore}`;
    } else if (bestScore > 0) {
      winnerText = "It's a tie game!!";
    } else {
      winnerText = "There was no winner";
    }
  } else if (sortedScores.length) {
    const metric = (s) =>
      mode === "race"
        ? hasPackedRaceScore
          ? Number(s.score || 0)
          : (s.laps || 0) * 1000 + (s.next_checkpoint || 0)
        : mode === "scored"
          ? Math.trunc(Number(s.cash || 0))
          : mode === "potato"
            ? Number(s.wins || 0) - Number(s.losses || 0)
            : Number(s.score || 0);
    const topVal = metric(sortedScores[0]);
    const secondVal = sortedScores.length > 1 ? metric(sortedScores[1]) : null;
    if (secondVal !== null && topVal === secondVal) {
      winnerText = topVal > 0 || (mode === "race" && hasPackedRaceScore && topVal !== 0)
        ? "It's a tie game!!"
        : "There was no winner";
    } else if (topVal > 0 || (mode === "race" && hasPackedRaceScore && topVal !== 0) || sortedScores.length === 1) {
      winnerText = `Winner: ${resolveResultDriverName(sortedScores[0])}`;
    } else {
      winnerText = "There was no winner";
    }
  }
  if (!winnerText) {
    const cleanBanner = String(payload.banner || "").replace(/^MATCH OVER\s*\|?\s*/i, "").trim();
    winnerText = cleanBanner || "There was no winner";
  }
  if (dom.ddResultWinner) dom.ddResultWinner.textContent = winnerText;

  if (dom.ddResultTeams) {
    const showTeamBar = mode === "ctt" || teamScores.slice(1, 5).some((v) => Number(v) > 0);
    dom.ddResultTeams.hidden = !showTeamBar;
    if (showTeamBar) {
      const activeTeams = [1, 2];
      for (const t of [3, 4]) {
        if (Number(teamScores[t] || 0) > 0 || sortedScores.some((s) => Number(s.team) === t) || shell.mpTeam === t) {
          activeTeams.push(t);
        }
      }
      dom.ddResultTeams.replaceChildren(
        ...activeTeams.map((t) => {
          const chip = document.createElement("div");
          chip.className = "dd-result-team-chip";
          chip.append(makeTeamBadge(t), element("span", String(Number(teamScores[t] || 0))));
          return chip;
        }),
      );
    }
  }

  if (dom.ddResultHead) {
    const headRow = document.createElement("tr");
    const cols =
      mode === "race"
        ? ["#", "Driver", "Make", "Team", "Laps", "CP", "Last Lap"]
        : mode === "scored"
          ? ["#", "Driver", "Make", "Team", "Cash", "K / D"]
          : mode === "potato"
            ? ["#", "Driver", "Make", "Team", "Wins", "Losses", "Carries"]
            : mode === "ctt"
              ? ["#", "Driver", "Make", "Team", "Score", "Cap / Save", "K / D"]
              : ["#", "Driver", "Make", "Team", "Score", "K / D"];
    headRow.replaceChildren(...cols.map((c) => element("th", c)));
    dom.ddResultHead.replaceChildren(headRow);
  }

  if (dom.ddResultBody) {
    if (!sortedScores.length) {
      const tr = document.createElement("tr");
      const td = document.createElement("td");
      td.colSpan = 7;
      td.style.color = "#8d94aa";
      td.textContent = "Final standings unavailable.";
      tr.appendChild(td);
      dom.ddResultBody.replaceChildren(tr);
    } else {
      dom.ddResultBody.replaceChildren(
        ...sortedScores.map((s, idx) => {
          const tr = document.createElement("tr");
          if (idx === 0) tr.className = "selected";
          const teamTd = document.createElement("td");
          teamTd.appendChild(makeTeamBadge(s.team));
          const peerInfo = s.vid === shell.mpPeerId
            ? { vehicle: dom.vehicleSelect?.value || "litstock.vdf" }
            : shell.mpPeers.get(s.vid);
          const makeLabel = s.vehicle_name || peerInfo?.vehicle?.replace(/\.vdf$/i, "") || "--";
          const cells = [
            element("td", String(idx + 1)),
            element("td", resolveResultDriverName(s)),
            element("td", makeLabel),
            teamTd,
          ];
          if (mode === "race") {
            const lapSec = Number(s.last_lap_secs || 0);
            cells.push(
              element("td", String(s.laps || 0)),
              element("td", String(s.next_checkpoint || 0)),
              element("td", lapSec > 0 ? `${lapSec.toFixed(1)}s` : "--"),
            );
          } else if (mode === "scored") {
            const kVal = s.net_kills ?? s.kills ?? 0;
            cells.push(
              element("td", `$${Number(s.cash || 0).toFixed(2)}`),
              element("td", `${kVal} / ${s.deaths || 0}`),
            );
          } else if (mode === "potato") {
            cells.push(
              element("td", String(s.wins || 0)),
              element("td", String(s.losses || 0)),
              element("td", String(s.carries || 0)),
            );
          } else if (mode === "ctt") {
            const kVal = s.net_kills ?? s.kills ?? 0;
            const svVal = s.net_saves ?? s.saves ?? 0;
            cells.push(
              element("td", String(s.score || 0)),
              element("td", `${s.catches || 0} / ${svVal}`),
              element("td", `${kVal} / ${s.deaths || 0}`),
            );
          } else {
            const kVal = s.net_kills ?? s.score ?? s.kills ?? 0;
            cells.push(
              element("td", String(s.score || 0)),
              element("td", `${kVal} / ${s.deaths || 0}`),
            );
          }
          tr.replaceChildren(...cells);
          return tr;
        }),
      );
    }
  }

  updateMatchResultControls();
  dom.ddMatchResult.hidden = false;
  syncTouchControlsVisibility();
  shell.matchOverShown = true;
}

function updateMpStagingControls() {
  const connected = shell.mpWs?.readyState === WebSocket.OPEN;
  const isHost = connected && shell.mpPeerId != null && shell.mpPeerId === shell.mpHostPeerId;
  if (dom.ddMpAiControls) dom.ddMpAiControls.hidden = !isHost;
  if (isHost) limitBotOptions(dom.ddMpAiBots, shell.mpMaxPlayers - shell.mpPeers.size - 1);
  if (dom.ddMpReady) {
    dom.ddMpReady.hidden = !connected;
    dom.ddMpReady.disabled = !connected;
    dom.ddMpReady.classList.toggle("is-ready", shell.mpReady);
    dom.ddMpReady.setAttribute("aria-pressed", String(shell.mpReady));
    dom.ddMpReady.textContent = shell.mpReady ? "Ready [ON]" : "Ready";
  }
  if (dom.ddMpLaunch) {
    dom.ddMpLaunch.hidden = !connected;
    dom.ddMpLaunch.disabled = !isHost;
    dom.ddMpLaunch.textContent = isHost ? "Launch Match" : "Host Launch";
    dom.ddMpLaunch.title = isHost
      ? "Launch match for all players in the room"
      : "Only the room host can launch the match";
  }
  updateMpScreenBg();
}

function renderMpRoster() {
  if (!dom.ddMpRoster) return;
  if (!shell.mpWs || shell.mpWs.readyState !== WebSocket.OPEN) {
    dom.ddMpRoster.textContent = "Not connected";
    if (dom.ddMpConn) dom.ddMpConn.textContent = "OFFLINE";
    updateMpStagingControls();
    return;
  }
  const makeRow = (name, team, vehicle, isSelf, isHost, pingMs = 0, isReady = false, peerId = null) => {
    const row = document.createElement("div");
    row.className = `dd-roster-row${isSelf ? " is-self" : ""}`;
    row.appendChild(makeTeamBadge(team));
    const nameEl = element("span", isSelf ? `${name} (You)` : name);
    nameEl.className = "dd-roster-name";
    row.appendChild(nameEl);
    if (isHost) {
      const hostEl = element("span", "[HOST]");
      hostEl.className = "dd-roster-host";
      row.appendChild(hostEl);
    }
    if (isReady) {
      const readyEl = element("span", "[READY]");
      readyEl.className = "dd-roster-ready";
      row.appendChild(readyEl);
    }
    const vehEl = element("span", vehicle || "litstock.vdf");
    vehEl.className = "dd-roster-veh";
    row.appendChild(vehEl);
    if (pingMs > 0) {
      const pingEl = element("span", `${pingMs}ms`);
      pingEl.className = "dd-roster-ping";
      pingEl.style.fontSize = "10px";
      pingEl.style.marginLeft = "6px";
      pingEl.style.whiteSpace = "nowrap";
      pingEl.style.color = pingMs < 100 ? "#6ce890" : pingMs < 200 ? "var(--amber)" : "#ff6b6b";
      row.appendChild(pingEl);
    }
    // U2: Host Kick Player action
    if (!isSelf && peerId != null && shell.mpPeerId != null && shell.mpPeerId === shell.mpHostPeerId) {
      const kickBtn = element("button", "Kick");
      kickBtn.type = "button";
      kickBtn.style.cssText = "margin-left:6px;padding:1px 6px;font:700 10px var(--mono);background:#7a1818;color:#fff;border:1px solid #d44;cursor:pointer;";
      kickBtn.addEventListener("click", (e) => {
        e.stopPropagation();
        if (shell.mpWs?.readyState === WebSocket.OPEN) {
          shell.mpWs.send(JSON.stringify({ type: "kick_peer", target_peer_id: peerId }));
        }
      });
      row.appendChild(kickBtn);
    }
    return row;
  };
  let readyCount = shell.mpReady ? 1 : 0;
  const rows = [
    makeRow(
      shell.mpName,
      shell.mpTeam,
      dom.vehicleSelect?.value || "litstock.vdf",
      true,
      shell.mpPeerId != null && shell.mpPeerId === shell.mpHostPeerId,
      shell.mpRttMs || 0,
      shell.mpReady,
    ),
  ];
  for (const [peerId, p] of shell.mpPeers) {
    const peerReady = Boolean(p.ready);
    if (peerReady) readyCount += 1;
    rows.push(
      makeRow(
        p.name || `Driver-${peerId}`,
        p.team ?? 2,
        p.vehicle || "litstock.vdf",
        false,
        peerId === shell.mpHostPeerId,
        p.ping_ms || 0,
        peerReady,
        peerId,
      ),
    );
  }
  const humans = rows.length;
  if (shell.mpAiBots) {
    const badge = element("span", `${shell.mpAiBots} AI · ${AI_SKILLS[shell.mpAiDifficulty]}`);
    badge.className = "dd-ai-badge";
    rows.unshift(badge);
  }
  dom.ddMpRoster.replaceChildren(...rows);
  if (dom.ddMpConn) {
    dom.ddMpConn.textContent = `${shell.mpRoomName.toUpperCase()} (${humans + shell.mpAiBots}/${shell.mpMaxPlayers} · ${readyCount}/${humans} READY)`;
  }
  updateMpStagingControls();
}

async function switchArena(id) {
  if (!id) return;
  hideMatchResult();
  missionResultState.locked = false;
  const url = new URL(location.href);
  url.searchParams.delete("arena");
  url.searchParams.set("level", id);
  history.replaceState(null, "", url);
  renderArenaSelect(id);
  if (!shell.wasm) {
    const ok = await ensureClientStarted({ arena: id });
    if (!ok) return;
  } else {
    shell.wasm.switch_arena(id);
  }
  dom.canvas.focus();
  startArenaMusic(id);
  sendMpMatch(id, dom.modeSelect?.value || "ctt");
}

function trackNumberForArena(arenaId) {
  const found = shell.arenas.find((a) => a.id === arenaId);
  const raw = found?.music_track;
  if (Number.isInteger(raw) && raw >= 2 && raw <= 11) return raw;
  // Exact retail m01..m15 & t03..t23 .msa Music_Track values (verified from i82.zfs)
  const fallback = {
    m01: 5, m02: 6, m03: 2, m04: 4, m05: 9, m06: 3, m07: 10, m08: 7,
    m09: 4, m10: 8, m11: 2, m12: 3, m13: 10, m14: 10, m15: 5,
    t03: 4, t04: 6, t05: 3, t06: 9, t07: 7, t08: 2, t09: 5, t11: 6,
    t14: 9, t16: 8, t17: 5, t21: 10, t23: 5,
  };
  return fallback[arenaId] ?? 2;
}

async function startArenaMusicTrack(trackNum) {
  if (!shell.local && !shell.hosted) return;
  const clamped = Math.max(2, Math.min(11, Number(trackNum) || 2));
  const trackFile = `track${String(clamped).padStart(2, "0")}.ogg`;
  if (!shell.musicAudio) {
    shell.musicAudio = new Audio();
    shell.musicAudio.loop = true;
    shell.musicAudio.volume = Math.max(0, Math.min(1, shell.volMusic ?? 0.5));
  }
  shell.musicAudio.muted = shell.musicMuted;
  if (shell.musicTrack !== trackFile || !shell.musicAudio.src) {
    if (shell.musicBlobUrl) {
      URL.revokeObjectURL(shell.musicBlobUrl);
      shell.musicBlobUrl = null;
    }
    if (shell.local) {
      const found = localRead(shell.local.index, trackFile);
      if (found) {
        const bytes = await readEntry(found.entry);
        shell.musicBlobUrl = URL.createObjectURL(new Blob([bytes], { type: "audio/ogg" }));
        shell.musicAudio.src = shell.musicBlobUrl;
        shell.musicTrack = trackFile;
      }
    } else if (shell.hosted) {
      shell.musicAudio.src = `${assetBaseUrl()}/assets/file/${trackFile}`;
      shell.musicTrack = trackFile;
    }
  }
  if (!shell.musicMuted && !shell.missionMusicPaused && shell.musicAudio.src) {
    shell.musicAudio.play().catch(() => {});
  }
  updateMusicButton();
}

async function startArenaMusic(arenaId) {
  return startArenaMusicTrack(trackNumberForArena(arenaId));
}

function syncMissionMusicState(trackNum, paused) {
  const wantPaused = Boolean(paused);
  if (trackNum >= 2 && trackNum <= 11) {
    const desiredFile = `track${String(trackNum).padStart(2, "0")}.ogg`;
    if (shell.musicTrack !== desiredFile && shell.missionMusicTrack !== trackNum) {
      shell.missionMusicTrack = trackNum;
      startArenaMusicTrack(trackNum);
    }
  } else {
    shell.missionMusicTrack = 0;
  }
  if (shell.missionMusicPaused !== wantPaused) {
    shell.missionMusicPaused = wantPaused;
    if (shell.musicAudio) {
      if (wantPaused) {
        shell.musicAudio.pause();
      } else if (!shell.musicMuted && shell.musicAudio.src) {
        shell.musicAudio.play().catch(() => {});
      }
    }
  }
}

function updateMusicButton() {
  if (!dom.musicToggle) return;
  const label = shell.musicTrack ? shell.musicTrack.replace(".ogg", "").toUpperCase() : "OGG";
  dom.musicToggle.textContent = shell.musicMuted ? "Audio: Muted" : `Music: ${label}`;
}

function setMuted(muted) {
  shell.musicMuted = muted;
  if (shell.musicAudio) {
    shell.musicAudio.muted = muted;
    if (!muted && shell.musicAudio.src) shell.musicAudio.play().catch(() => {});
  }
  if (shell.voAudio) {
    shell.voAudio.muted = muted;
    if (muted) shell.voAudio.pause();
  }
  if (shell.poetryAudio) {
    shell.poetryAudio.muted = muted;
    if (muted) shell.poetryAudio.pause();
  }
  if (muted) {
    stopLoopVoice("skid");
    stopLoopVoice("weaponLoop");
    stopLoopVoice("roadNoise");
    stopLoopVoice("ambient");
    stopLoopVoice("sticky");
    stopLoopVoice("siren");
    stopLoopVoice("fireLoop");
    stopLoopVoice("stallLoop");
  }
  if (dom.ddAudioPill) dom.ddAudioPill.textContent = muted ? "MUTED" : "ON";
  shell.wasm?.set_audio_muted(muted);
  updateMusicButton();
}

const LOST_ORPHAN_SBX_MUSEUM = [
  "a_49swl1",
  "a_49tnst",
  "a_bmdno1",
  "a_frzro1",
  "a_mlstrt",
  "a_swsts1",
  "mfcannon",
  "ped_arm1",
  "ref-road",
  "sd16txc00",
];

const LOST_ARSENAL_GALLERY = [
  ["gacthro.rim", "Acid Thrower (3x3)"],
  ["gacthrot.rim", "Turret Acid (4x4)"],
  ["grlirmit.rim", "Turret IR Missile (3x4)"],
  ["grradmit.rim", "Turret Radar Missile (4x4)"],
  ["gbilmin.rim", "Pop-Up Mine (2x3)"],
  ["gdsmoke.rim", "Smoke Sprayer (1x4)"],
  ["gshacid.rim", "Acid Shield (4x1)"],
  ["gspacid1.rim", "Acid-X (2x1)"],
  ["gspcloa1.rim", "Radar-X (2x1)"],
];

const LOST_ORPHAN_VFX_GALLERY = [
  ["pfx_acid.tga", "pfx_acid.tga (Cut Acid)"],
  ["pfx_boil.tga", "pfx_boil.tga (Cut Boil)"],
  ["pfx_dirt.tga", "pfx_dirt.tga (Orphan Dirt)"],
  ["wfx_burn.tga", "wfx_burn.tga (Orphan Scorch)"],
  ["grdfir01.bmp", "GrdFir01..16 (Retail NO2)"],
  ["exitbg.rim", "exitbg.rim (Cut Exit)"],
  ["sgvctibg.rim", "sgvctibg.rim (Cut Banner)"],
  ["logo0.rim", "logo0.rim (Cut Logo)"],
  ["siapcr01.rim", "siapcr01.rim (Cut IA Card)"],
  ["smansm12.rim", "smansm12.rim (Cut Manual)"],
  ["smanstuf.rim", "smanstuf.rim (Cut Manual Art)"],
];

const LOST_UNUSED_WAV_JUKEBOX = [
  ["eufo.wav", "UFO Hum"],
  ["wacidthr.wav", "Acid Thrower"],
  ["wgrdfire.wav", "Ground Fire"],
  ["bchaincl.wav", "Chain Clank"],
  ["bpowline.wav", "Powerline"],
  ["brockamb.wav", "Rock Ambient"],
  ["bwolvesh.wav", "Wolves Howl"],
  ["envdrop1.wav", "Cave Drop"],
  ["balarmsb.wav", "Sub Alarm"],
  ["bbarndes.wav", "Barn Destroy"],
  ["bcrkshut.wav", "Crack/Shut"],
  ["bguardbk.wav", "Guard Break"],
  ["brobsera.wav", "Robot Servo"],
];

const LOST_UNUSED_VO_JUKEBOX = [
  // 4 Cut Epilogue / Extended Cutscene clips
  ["ep006v00.wav", "Epilogue 06 (407 KB)", "ep"],
  ["ep006x01.wav", "Epilogue 06 Alt (102 KB)", "ep"],
  ["ep013x00.wav", "Epilogue 13 (48 KB)", "ep"],
  ["ep014x00.wav", "Epilogue 14 (353 KB)", "ep"],
  // 4 Cut Groove & Skye / Skeeter lines
  ["gngrov04.wav", "Groove Cut #04", "crew"],
  ["gnskyv09.wav", "Skye Cut v09", "crew"],
  ["gnskyv11.wav", "Skye Cut v11", "crew"],
  ["gnskyx24.wav", "Skye Cut x24", "crew"],
  // 12 Cut Taurus quips / poetry takes
  ["gntauv31.wav", "Taurus Cut v31", "taurus"],
  ["gntauv34.wav", "Taurus Cut v34", "taurus"],
  ["gntauv49.wav", "Taurus Cut v49", "taurus"],
  ["gntauv63.wav", "Taurus Cut v63", "taurus"],
  ["gntaux34.wav", "Taurus Alt x34", "taurus"],
  ["gntaux50.wav", "Taurus Alt x50", "taurus"],
  ["gntaux51.wav", "Taurus Alt x51", "taurus"],
  ["gntaux57.wav", "Taurus Alt x57", "taurus"],
  ["gntaux59.wav", "Taurus Alt x59", "taurus"],
  ["gntaux63.wav", "Taurus Alt x63", "taurus"],
  ["gntaux69.wav", "Taurus Alt x69", "taurus"],
  ["gntaux88.wav", "Taurus Alt x88", "taurus"],
  // 53 Cut Story / Mission / Announcer clips
  ["an001x05.wav", "an001x05", "story"],
  ["an004x16.wav", "an004x16", "story"],
  ["an005v06.wav", "an005v06 (170 KB)", "story"],
  ["an005x01.wav", "an005x01", "story"],
  ["an006v11.wav", "an006v11 (96 KB)", "story"],
  ["an006v12.wav", "an006v12", "story"],
  ["an006v22.wav", "an006v22", "story"],
  ["an008x01.wav", "an008x01", "story"],
  ["an008x11.wav", "an008x11", "story"],
  ["an008x20.wav", "an008x20", "story"],
  ["an010v23.wav", "an010v23", "story"],
  ["an012v13.wav", "an012v13", "story"],
  ["an012v15.wav", "an012v15", "story"],
  ["an012x07.wav", "an012x07 (95 KB)", "story"],
  ["an012x13.wav", "an012x13", "story"],
  ["an012x15.wav", "an012x15", "story"],
  ["an014x00.wav", "an014x00 (146 KB)", "story"],
  ["an015v06.wav", "an015v06 (97 KB)", "story"],
  ["an016v10.wav", "an016v10", "story"],
  ["an016x02.wav", "an016x02 (84 KB)", "story"],
  ["an017x01.wav", "an017x01", "story"],
  ["an017x03.wav", "an017x03", "story"],
  ["an017x05.wav", "an017x05 (140 KB)", "story"],
  ["an017x10.wav", "an017x10 (116 KB)", "story"],
  ["an020v03.wav", "an020v03", "story"],
  ["an020v12.wav", "an020v12", "story"],
  ["an020x04.wav", "an020x04", "story"],
  ["an021x00.wav", "an021x00", "story"],
  ["an021x01.wav", "an021x01 (77 KB)", "story"],
  ["an021x04.wav", "an021x04", "story"],
  ["an021x14.wav", "an021x14 (155 KB)", "story"],
  ["an022v12.wav", "an022v12", "story"],
  ["an023x06.wav", "an023x06", "story"],
  ["an023x11.wav", "an023x11", "story"],
  ["an025x06.wav", "an025x06", "story"],
  ["an102x05.wav", "an102x05 (116 KB)", "story"],
  ["an103x02.wav", "an103x02 (92 KB)", "story"],
  ["an103x05.wav", "an103x05", "story"],
  ["an103x10.wav", "an103x10", "story"],
  ["an114v18.wav", "an114v18", "story"],
  ["an114x06.wav", "an114x06", "story"],
  ["an114x13.wav", "an114x13", "story"],
  ["an116x01.wav", "an116x01", "story"],
  ["an116x03.wav", "an116x03", "story"],
  ["an116x06.wav", "an116x06", "story"],
  ["an123v16.WAV", "an123v16", "story"],
  ["an123v17.wav", "an123v17", "story"],
  ["an123v18.wav", "an123v18", "story"],
  ["an123x04.wav", "an123x04", "story"],
  ["an124x04.wav", "an124x04", "story"],
  ["an218v23.wav", "an218v23", "story"],
  ["an218v24.wav", "an218v24", "story"],
  ["an218v25.wav", "an218v25", "story"],
];

const LOST_DLL_CHEATS = [
  ["KISS", "Destroy Current Target (DLL 0x100f4c00)"],
  ["LOVE", "Destroy All Enemies"],
  ["CUDDLE", "Toggle Player Invincibility (God Mode)"],
  ["HUGS", "Toggle Teammate Invincibility"],
  ["CARESS", "Refill All Weapons & Specials"],
  ["IMLAME", "Win Mission Immediately (\"Cheater!\")"],
  ["SYRUP", "Strand / Immobilize Other Vehicles"],
  ["MRFREEZE", "Freeze Other Cars, Bunkers & Peds"],
  ["NUKEME", "Self-Destruct Player Vehicle"],
];

function triggerLostCheatCode(code) {
  const norm = String(code || "").trim().toUpperCase();
  if (!norm) return false;
  const entry = LOST_DLL_CHEATS.find(([c]) => c === norm);
  if (!entry) return false;
  const st = document.getElementById("lost-status");
  if (typeof shell.wasm?.apply_cheat_code === "function") {
    const msg = shell.wasm.apply_cheat_code(norm);
    playWebAudioOneShot("btclick.wav", 0.55);
    if (st) st.textContent = msg || `Cheat ${norm} activated: ${entry[1]}`;
    return true;
  }
  shell.pendingLostCheats = shell.pendingLostCheats || [];
  if (!shell.pendingLostCheats.includes(norm)) shell.pendingLostCheats.push(norm);
  playWebAudioOneShot("btclick.wav", 0.55);
  if (st) {
    st.textContent = `Queued DLL cheat ${norm} (${entry[1]}) — launches with Lost Features!`;
  }
  return true;
}

const LOST_BIKE_VDF_TEXT = [
  "Vehicle_Object",
  "Vehicle_Data {",
  "\tVariant_Name = Cut Bike Prototype",
  "\tCost = 18175.00",
  "\tChassis = cshiva.cdf",
  "\tWeight = 1950",
  "\tTopSpeed = 0",
  "\tZeroToSixty = 0.00",
  "\tTurn = 0",
  "\tLateral = 0.00",
  "\tStop = 0",
  "\tArmor = 6500",
  "\tEngine = 2",
  "\tTransmission = 2",
  "\tSuspension = 0",
  "\tBrakes = 0",
  "\tIndex = 0",
  "\tStock_Index = 0",
  "\tWeapons {",
  "\t\tFront {",
  "\t\t\tName = Light_Machine_Gun",
  "\t\t\tX = 0",
  "\t\t\tY = 0",
  "\t\t}",
  "\t\tBack1 {",
  "\t\t\tName = Rocket_Launcher",
  "\t\t\tX = 0",
  "\t\t\tY = 0",
  "\t\t}",
  "\t}",
  "\tSpecials {",
  "\t\tFront {",
  "\t\t\tName = NO2_Special_1",
  "\t\t\tX = 0",
  "\t\t\tY = 2",
  "\t\t}",
  "\t}",
  "\tShields {",
  "\t}",
  "}",
].join("\r\n");

function populateLostVaultInspector() {
  const cheatEl = document.getElementById("lost-cheat-deck");
  if (cheatEl && !cheatEl.dataset.populated) {
    cheatEl.dataset.populated = "1";
    for (const [code, desc] of LOST_DLL_CHEATS) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "dd-pushbtn";
      btn.style.cssText = "padding:3px 7px;font-size:10px;color:#ffd066;";
      btn.title = `DLL 0x100f4053 Cheat: ${code} — ${desc}`;
      btn.textContent = code;
      btn.addEventListener("click", () => {
        triggerLostCheatCode(code);
      });
      cheatEl.appendChild(btn);
    }
  }
  const arsenalEl = document.getElementById("lost-arsenal-gallery");
  if (arsenalEl && !arsenalEl.dataset.populated) {
    arsenalEl.dataset.populated = "1";
    for (const [fname, label] of LOST_ARSENAL_GALLERY) {
      const card = document.createElement("div");
      card.style.cssText =
        "display:flex;flex-direction:column;align-items:center;gap:2px;background:#08101c;border:1px solid rgba(110,235,160,0.45);border-radius:3px;padding:3px 4px;width:78px;cursor:pointer;";
      card.title = `${label} — click to unlock & customize in Lost Garage`;
      const img = document.createElement("img");
      img.src = uiAssetUrl(fname);
      img.alt = label;
      img.style.cssText = "width:38px;height:38px;object-fit:contain;background:#000;border-radius:2px;";
      const cap = document.createElement("span");
      cap.textContent = label;
      cap.style.cssText = "font:9px/1.15 var(--mono);color:#9ce6b0;text-align:center;";
      card.append(img, cap);
      card.addEventListener("click", () => {
        localStorage.setItem("i82_lost_unlock", "1");
        window.__i82SyncLostRides?.();
        if (shell.tetris) {
          shell.tetris.setLostUnlocked(true);
          shell.tetris.activeTab = fname.startsWith("gsh")
            ? "shields"
            : fname.startsWith("gsp")
              ? "specials"
              : "weapons";
          shell.tetris.renderCustomizer();
        }
        showDynaDyne("garage");
      });
      arsenalEl.appendChild(card);
    }
  }
  const vfxEl = document.getElementById("lost-vfx-gallery");
  if (vfxEl && !vfxEl.dataset.populated) {
    vfxEl.dataset.populated = "1";
    for (const [fname, label] of LOST_ORPHAN_VFX_GALLERY) {
      const card = document.createElement("div");
      card.style.cssText =
        "display:flex;flex-direction:column;align-items:center;gap:2px;background:#08101c;border:1px solid rgba(255,190,59,0.35);border-radius:3px;padding:3px 4px;width:78px;";
      const img = document.createElement("img");
      img.src = uiAssetUrl(fname);
      img.alt = label;
      img.style.cssText = "width:34px;height:34px;object-fit:contain;background:#000;border-radius:2px;";
      const cap = document.createElement("span");
      cap.textContent = label;
      cap.style.cssText = "font:9px/1.15 var(--mono);color:#d7e6f5;text-align:center;";
      card.append(img, cap);
      vfxEl.appendChild(card);
    }
  }
  const jukeEl = document.getElementById("lost-wav-jukebox");
  if (jukeEl && !jukeEl.dataset.populated) {
    jukeEl.dataset.populated = "1";
    for (const [wav, label] of LOST_UNUSED_WAV_JUKEBOX) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "dd-pushbtn";
      btn.style.cssText = "padding:3px 7px;font-size:10px;color:#9ce6b0;";
      btn.title = `Play original ${wav} from wav.zfs`;
      btn.textContent = `▶ ${label}`;
      btn.addEventListener("click", () => {
        playWebAudioOneShot(wav, 0.92);
        const st = document.getElementById("lost-status");
        if (st) st.textContent = `Playing original 1999 disc clip: wav.zfs/${wav}`;
      });
      jukeEl.appendChild(btn);
    }
  }
  const voEl = document.getElementById("lost-vo-jukebox");
  const voCatsEl = document.getElementById("lost-vo-cats");
  const voFilterEl = document.getElementById("lost-vo-filter");
  if (voEl && !voEl.dataset.populated) {
    voEl.dataset.populated = "1";
    let activeCat = "all";
    const cats = [
      ["all", `All (${LOST_UNUSED_VO_JUKEBOX.length})`],
      ["ep", "Epilogue (4)"],
      ["taurus", "Taurus (12)"],
      ["crew", "Skye & Groove (4)"],
      ["story", "Story/Mission (53)"],
    ];
    const renderVoList = () => {
      const q = (voFilterEl?.value || "").trim().toLowerCase();
      voEl.innerHTML = "";
      let shown = 0;
      for (const [wav, label, cat] of LOST_UNUSED_VO_JUKEBOX) {
        if (activeCat !== "all" && cat !== activeCat) continue;
        if (q && !wav.toLowerCase().includes(q) && !label.toLowerCase().includes(q)) continue;
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "dd-pushbtn";
        btn.style.cssText = "padding:3px 7px;font-size:10px;color:#8ad4ff;";
        btn.title = `Play unreferenced original Data/VO/${wav}`;
        btn.textContent = `▶ ${label}`;
        btn.addEventListener("click", () => {
          playVoClip(wav, 0.95);
          const st = document.getElementById("lost-status");
          if (st) st.textContent = `Playing unreferenced 1999 voice clip: Data/VO/${wav}`;
        });
        voEl.appendChild(btn);
        shown++;
      }
      if (shown === 0) {
        const empty = document.createElement("span");
        empty.style.cssText = "font:11px var(--mono);color:#8aa0b8;";
        empty.textContent = "No clips match that filter.";
        voEl.appendChild(empty);
      }
    };
    if (voCatsEl) {
      voCatsEl.innerHTML = "";
      for (const [catId, catLabel] of cats) {
        const cbtn = document.createElement("button");
        cbtn.type = "button";
        cbtn.className = "dd-pushbtn";
        cbtn.dataset.voCat = catId;
        cbtn.style.cssText =
          catId === "all"
            ? "padding:2px 7px;font-size:10px;color:#ffd066;border-color:#ffd066;"
            : "padding:2px 7px;font-size:10px;color:#b8d4ee;";
        cbtn.textContent = catLabel;
        cbtn.addEventListener("click", () => {
          activeCat = catId;
          voCatsEl.querySelectorAll("button").forEach((b) => {
            const on = b.dataset.voCat === activeCat;
            b.style.color = on ? "#ffd066" : "#b8d4ee";
            b.style.borderColor = on ? "#ffd066" : "";
          });
          renderVoList();
        });
        voCatsEl.appendChild(cbtn);
      }
    }
    voFilterEl?.addEventListener("input", renderVoList);
    renderVoList();
  }
}

const LOST_TURRET_MISSILE_WDFS = {
  "grlirmit.wdf": [
    "Weapon_Name Turreted_IR_Missile_Launcher",
    "{",
    "\tMax_Ammo: 10",
    "\tBullet_Velocity: 100",
    "\tMax_Range: 1000",
    "\tFire_Rate: .5",
    "\tDamages: 7500",
    "\tFiring_Sound: wlmgun.wav",
    "\tFire_Deviation: 0.1",
    "\tYaw_Rate: 2.0",
    "\tPitch_Rate: 2.0",
    "\tMission_Available: 1",
    "\tManuf: Lockwell Global",
    "\tName: Turreted AIM-nein IR Missile",
    "\tWeapon_Cockpit_Name: grlirmit",
    "\tWeight: 2600",
    "\tPrice: 4295",
    "\tWidth: 3",
    "\tHeight: 4",
    "\tMask: 1073610752",
    "\tIndex: 9",
    "\tType: 0",
    "\tFileName: grlirmit.bmp",
    "\tImageWidth: 67",
    "\tImageHeight: 89",
    "\tGeometry_File",
    "\t{",
    "\t\tgmaim9.six",
    "\t}",
    "}",
    "",
  ].join("\r\n"),
  "grradmit.wdf": [
    "Weapon_Name Turreted_Radar_Missile_Launcher",
    "{",
    "\tMax_Ammo: 8",
    "\tBullet_Velocity: 100",
    "\tMax_Range: 1200",
    "\tFire_Rate: .5",
    "\tDamages: 10000",
    "\tFiring_Sound: wlmgun.wav",
    "\tFire_Deviation: 0.1",
    "\tYaw_Rate: 2.0",
    "\tPitch_Rate: 2.0",
    "\tMission_Available: 10",
    "\tManuf: 4U Propulsion",
    "\tName: Turreted Dr. Radar Missile",
    "\tWeapon_Cockpit_Name: grradmit",
    "\tWeight: 4800",
    "\tPrice: 8495",
    "\tWidth: 4",
    "\tHeight: 4",
    "\tMask: 536805376",
    "\tIndex: 11",
    "\tType: 0",
    "\tFileName: grradmit.bmp",
    "\tImageWidth: 89",
    "\tImageHeight: 89",
    "\tGeometry_File",
    "\t{",
    "\t\tgmdrrdr.six",
    "\t}",
    "}",
    "",
  ].join("\r\n"),
};

function ensureLostArsenalOverlayWdfs() {
  for (const [fname, txt] of Object.entries(LOST_TURRET_MISSILE_WDFS)) {
    addOverlayFile(fname, new TextEncoder().encode(txt));
  }
}

function ensureLostBikeOverlayVdf() {
  ensureLostArsenalOverlayWdfs();
  addOverlayFile("lostbike.vdf", new TextEncoder().encode(LOST_BIKE_VDF_TEXT));
}

async function launchLostFeaturesMod() {
  const statusEl = document.getElementById("lost-status");
  const vdf = document.getElementById("lost-vehicle")?.value || "ufogen01.vdf";
  let arena = document.getElementById("lost-arena")?.value || "m07a";
  const mode = document.getElementById("lost-mode")?.value || "killfest";
  const bots = Math.max(0, Math.min(7, Number(document.getElementById("lost-bots")?.value ?? 3)));
  const restoreAudio = Boolean(document.getElementById("lost-opt-audio")?.checked ?? true);
  const includeMuseum = Boolean(document.getElementById("lost-opt-museum")?.checked ?? true);
  const profanityVo = Boolean(document.getElementById("lost-opt-profanity")?.checked ?? false);
  const bailOutDive = Boolean(document.getElementById("lost-opt-bailout-dive")?.checked ?? true);

  shell.lostFeaturesActive = true;
  ensureLostArsenalOverlayWdfs();
  shell.profanityVo = profanityVo;
  shell.bailOutDive = bailOutDive;
  try { localStorage.setItem("i82_profanity_vo", profanityVo ? "1" : "0"); } catch {}
  try { localStorage.setItem("i82_bail_out_dive", bailOutDive ? "1" : "0"); } catch {}
  shell.wasm?.set_lost_features_mode?.(restoreAudio);
  shell.wasm?.set_profanity_vo?.(profanityVo);
  shell.wasm?.set_bail_out_dive?.(bailOutDive);
  if (vdf.toLowerCase() === "lostbike.vdf") {
    ensureLostBikeOverlayVdf();
  }
  const unlockToggle = document.getElementById("lost-opt-unlock");
  if (unlockToggle && !unlockToggle.checked) {
    unlockToggle.checked = true;
    localStorage.setItem("i82_lost_unlock", "1");
    window.__i82SyncLostRides?.();
  }

  // If the user selected the orphaned 35th terrain (m07a.mrm), synthesize a tiny overlay m07a.msa
  // from retail m07.msa pointing directly at the original m07a.mrm inside mrm.zfs!
  if (arena === "m07a") {
    try {
      if (statusEl) statusEl.textContent = "Mounting orphaned 35th terrain m07a.mrm overlay...";
      let baseText = "";
      if (shell.local) {
        const found = localRead(shell.local.index, "m07.msa");
        if (found) baseText = new TextDecoder("latin1").decode(await readEntry(found.entry));
      } else if (shell.hosted) {
        const res = await fetch(`${assetBaseUrl()}/assets/file/m07.msa`);
        if (res.ok) baseText = await res.text();
      }
      if (baseText) {
        let patched = baseText
          .replace(/(Terrain_File\s*\{\s*File\s*:\s*)[^\r\n}]+/i, "$1m07a.mrm")
          .replace(/Terrain_File\s*:\s*[^\r\n]+/i, "Terrain_File: m07a.mrm")
          .replace(
            /Mission_Description\s*:\s*[^\r\n]+/i,
            'Mission_Description: "Lost Terrain: Construction Site Alt (m07a.mrm) + Orphan Vault"',
          );
        if (includeMuseum) {
          // Place all 10 unplaced orphan .sbx models in a clean exhibition promenade directly ahead
          // of m07 User_Header (1126.72, 5.27, 959.77) along +Z, with smaller props in front and
          // larger architectural pieces (a_49swl1, a_49tnst, a_bmdno1, ref-road) spaced behind
          // so every model stands clearly visible without clipping into its neighbors.
          const museumLayout = [
            ["mfcannon", -4.0, 14.0, 6.8],
            ["ped_arm1", 4.0, 14.0, 6.8],
            ["sd16txc00", -8.0, 22.0, 5.4],
            ["a_frzro1", 9.0, 30.0, 5.4],
            ["a_bmdno1", -12.0, 44.0, 5.4],
            ["a_swsts1", 12.0, 56.0, 5.4],
            ["a_mlstrt", -14.0, 74.0, 5.4],
            ["a_49tnst", 14.0, 88.0, 5.4],
            ["ref-road", -10.0, 102.0, 5.4],
            ["a_49swl1", 0.0, 120.0, 5.4],
            ["sdcfrb00", -10.0, 142.0, 5.4],
            ["sdcfrr00", 10.0, 142.0, 5.4],
            ["a_strtn1", 0.0, 165.0, 5.4],
            ["a_trlog1", -14.0, 178.0, 5.4],
            ["a_pinet1", -18.0, 160.0, 5.4],
            ["a_pcypt1", 18.0, 160.0, 5.4],
            ["lvasgn05", -12.0, 196.0, 5.4],
            ["a_wsign1", 12.0, 196.0, 5.4],
            ["a_micry1", -8.0, 212.0, 5.4],
            ["aabngsgn", 14.0, 224.0, 5.4],
          ];
          const spawnX = 1126.72;
          const spawnZ = 959.77;
          let museumBlocks = "";
          museumLayout.forEach(([stem, lane, ahead, py], idx) => {
            const stfName = `lost_orph${idx}.stf`;
            const stfText = `Structure_Object\r\nEntity_Data {\r\n\tGeometry_Files {\r\n\t\tMax_Radius = 40.0\r\n\t\t${stem}.six\r\n\t}\r\n\tSurface_Audio_Type\tConcrete\r\n}\r\nStructure_Data {\r\n}\r\n`;
            addOverlayFile(stfName, new TextEncoder().encode(stfText));
            const px = (spawnX + lane).toFixed(4);
            const pz = (spawnZ + ahead).toFixed(4);
            museumBlocks += `\r\nObject_Header {\r\n\tTransform {\r\n\t\t1.000000; 0.000000; 0.000000;\r\n\t\t0.000000; 1.000000; 0.000000;\r\n\t\t0.000000; 0.000000; 1.000000;\r\n\t\t${px}; ${py.toFixed(4)}; ${pz};\r\n\t}\r\n\tFile: ${stfName}\r\n\tDriver: None\r\n\tDriver_ID: None\r\n\tName: LostVault_${stem}\r\n\tTeam: 0\r\n}\r\n`;
          });
          patched += museumBlocks;
        }
        const bytes = new TextEncoder().encode(patched);
        addOverlayFile("m07a.msa", bytes);
        if (!shell.arenas.some((a) => a.id.toLowerCase() === "m07a")) {
          shell.arenas.push({
            id: "m07a",
            description: "Lost Terrain: Construction Site Alt (m07a.mrm)",
            is_custom: true,
            music_track: 10,
          });
          shell.arenas.sort(byArena);
        }
        // Clone retail Construction Site radar map + texture into overlay so m07a gets a real
        // radar map with zero 404s.
        for (const ext of ["map", "tga"]) {
          let raw = null;
          if (shell.local) {
            const found = localRead(shell.local.index, `m07.${ext}`);
            if (found) raw = await readEntry(found.entry);
          } else if (shell.hosted) {
            const res = await fetch(`${assetBaseUrl()}/assets/file/m07.${ext}`);
            if (res.ok) raw = new Uint8Array(await res.arrayBuffer());
          }
          if (raw) addOverlayFile(`m07a.${ext}`, raw);
        }
      } else {
        arena = "m10";
      }
    } catch {
      arena = "m10";
    }
  }

  const wasStarted = Boolean(shell.wasm);
  if (!(await ensureClientStarted({ arena: arena === "m07a" && !wasStarted ? "m07" : arena }))) {
    return;
  }
  if (dom.modeSelect) dom.modeSelect.value = mode;
  shell.wasm?.set_lost_features_mode?.(restoreAudio);
  shell.wasm?.set_bail_out_dive?.(bailOutDive);
  shell.wasm?.set_game_mode?.(mode);
  shell.wasm?.set_team_count?.(0);
  shell.wasm?.set_solo_ai_config?.(bots, shell.difficultyLevel ?? 1);
  if (arena && arena !== currentArenaId()) await switchArena(arena);
  else if (arena) startArenaMusic(arena);
  shell.pendingCustomVdf = null;
  shell.mpUsingCustomVdf = false;
  shell.mpPendingClearCustomVdf = false;
  if (vdf.toLowerCase() === "lostbike.vdf" && shell.wasm?.apply_custom_vdf) {
    shell.wasm.apply_custom_vdf(LOST_BIKE_VDF_TEXT);
  } else {
    shell.wasm?.set_player_vehicle?.(vdf);
  }
  if (Array.isArray(shell.pendingLostCheats) && shell.pendingLostCheats.length && shell.wasm?.apply_cheat_code) {
    for (const code of shell.pendingLostCheats) {
      shell.wasm.apply_cheat_code(code);
    }
    shell.pendingLostCheats = [];
  }
  if (dom.vehicleSelect) {
    const low = String(vdf).toLowerCase();
    if ([...dom.vehicleSelect.options].some((o) => o.value.toLowerCase() === low)) {
      dom.vehicleSelect.value = low;
    }
  }
  if (statusEl) {
    statusEl.textContent = `Lost Features active: ${vdf} on ${arena}.msa (${restoreAudio ? "cut DLL audio + wfx_burn ON" : "strict stock audio"})`;
  }
  hideDynaDyne();
}

async function toggleMultiplayer(opts = null) {
  shell.lostFeaturesActive = false;
  if (shell.mpWs && !opts) {
    leaveMultiplayer();
    return;
  }
  if (shell.mpWs) leaveMultiplayer();
  const mpTargetArena = opts?.arena || currentArenaId();
  if (!(await ensureClientStarted({ arena: mpTargetArena }))) return;
  shell.lostFeaturesActive = false;
  shell.wasm?.set_lost_features_mode?.(false);
  shell.wasm?.set_bail_out_dive?.(false);
  const room = (opts?.room || shell.mpSelectedRoomId || "official-circle-trout").trim();
  const name = (opts?.name || dom.ddMpName?.value || shell.mpName).trim() || shell.mpName;
  const password = opts?.password || "";
  shell.mpRoom = room;
  shell.mpRoomName = opts?.roomName || room;
  shell.mpName = name;
  if (dom.ddMpErr) dom.ddMpErr.textContent = "";
  const base = new URL(assetBaseUrl(), location.href);
  base.protocol = base.protocol === "https:" ? "wss:" : "ws:";
  base.pathname = "/ws";
  base.search = "";
  const ws = new WebSocket(base.href);
  shell.mpWs = ws;
  dom.mpToggle.textContent = "Connecting...";
  shell.wasm?.set_mp_status("MP: CONNECTING");

  ws.addEventListener("open", () => {
    if (shell.mpWs !== ws) return;
    ws.send(
      JSON.stringify({
        type: "join",
        room,
        room_name: opts?.roomName || undefined,
        description: opts?.description || undefined,
        password: password || undefined,
        max_players: opts?.maxPlayers || undefined,
        name,
        arena: opts?.arena || currentArenaId(),
        mode: opts?.mode || dom.modeSelect?.value || "ctt",
        vehicle: dom.vehicleSelect?.value || "litstock.vdf",
        custom_vdf: shell.mpUsingCustomVdf && shell.tetris ? shell.tetris.buildVdfText() : undefined,
        paint: shell.mpUsingCustomVdf ? (shell.tetris?.state?.paint || undefined) : undefined,
        client_version: "open82-0.2.0",
      }),
    );
    dom.mpToggle.textContent = "Leave MP";
    shell.wasm?.set_mp_status(`MP: ${shell.mpRoomName.toUpperCase()}`);
    renderMpRoster();
    refreshLobbyRooms();
    shell.mpSentVdfHash = "";
    shell.mpPendingClearCustomVdf = false;
    shell.mpPingTick = 0;
    shell.mpRttMs = null;
    shell.mpTimer = window.setInterval(() => {
      if (ws.readyState !== WebSocket.OPEN || !shell.wasm) return;
      shell.mpPingTick = (shell.mpPingTick || 0) + 1;
      if (shell.mpPingTick % 40 === 1) {
        ws.send(JSON.stringify({ type: "ping", ts_ms: Date.now() }));
      }
      const raw = shell.wasm.get_player_pose_json();
      if (raw) {
        try {
          const pose = JSON.parse(raw);
          if (isMpHost()) {
            for (const bot of pose.bots || []) {
              if (isRoomBot(bot.peer_id)) shell.mpBotNames.set(bot.peer_id, bot.name);
            }
          } else {
            delete pose.bots;
          }
          let sendVdf;
          let paint;
          if (shell.mpPendingClearCustomVdf) {
            sendVdf = "";
            shell.mpPendingClearCustomVdf = false;
            shell.mpSentVdfHash = "";
            const stockVeh = (dom.vehicleSelect?.value || "litstock.vdf").trim().toLowerCase();
            pose.vehicle = stockVeh;
            paint = "";
          } else if (shell.mpUsingCustomVdf && shell.tetris) {
            const vdfTxt = shell.tetris.buildVdfText();
            if (vdfTxt && vdfTxt !== shell.mpSentVdfHash) {
              sendVdf = vdfTxt;
              shell.mpSentVdfHash = vdfTxt;
            }
            paint = shell.tetris.state?.paint || pose.paint || "";
          } else {
            const stockVeh = (dom.vehicleSelect?.value || "litstock.vdf").trim().toLowerCase();
            if (String(pose.vehicle || "").toLowerCase().startsWith("custom_")) {
              pose.vehicle = stockVeh;
              paint = "";
            } else {
              paint = pose.paint || "";
            }
          }
          ws.send(JSON.stringify({ type: "state", ...pose, paint, custom_vdf: sendVdf, ping_ms: shell.mpRttMs || 0 }));
        } catch {}
      }
      const evRaw = shell.wasm.drain_mp_events_json?.();
      if (evRaw && evRaw !== "[]") {
        try {
          for (const ev of JSON.parse(evRaw)) {
            if (ev.type === "mode_changed") {
              if (dom.modeSelect) dom.modeSelect.value = ev.mode;
              sendMpMatch(currentArenaId(), ev.mode);
            } else if (ev.type === "arena_error") {
              const msg = `Arena load failed (${ev.level || "custom"}): ${ev.error || "unknown error"}`;
              if (dom.overlayStatus) dom.overlayStatus.textContent = msg;
              appendLobbyChat("System", msg);
            } else if (ev.type === "mode_sync") {
              if (ev.match_over && !shell.matchOverShown) {
                handleMatchOverPayload(ev);
              }
              if (shell.mpPeerId && shell.mpPeerId === shell.mpHostPeerId) {
                ws.send(JSON.stringify(ev));
              }
            } else if (ev.type === "mission_result") {
              handleMissionResult(ev);
            } else if (ev.type === "gamepad_rumble") {
              triggerGamepadRumble(ev.strong, ev.weak, ev.ms);
            } else if (ev.type === "match_over" || ev.type === "match_ended") {
              if (!shell.matchOverShown) handleMatchOverPayload(ev, true);
            } else if (
              ev.type === "fire" ||
              ev.type === "decoy" ||
              ev.type === "drop_hazard" ||
              ev.type === "damage" ||
              ev.type === "killed" ||
              ev.type === "break_prop"
            ) {
              ws.send(JSON.stringify(ev));
            }
          }
        } catch {}
      }
    }, 50);
  });

  ws.addEventListener("message", (event) => {
    if (shell.mpWs !== ws) return;
    let msg;
    try {
      msg = JSON.parse(event.data);
    } catch {
      return;
    }
    const upsert = (peer, bot = false) => {
      if (!peer || peer.peer_id === shell.mpPeerId) return;
      const incomingGen = !bot && Number.isFinite(Number(peer.conn_gen)) ? Number(peer.conn_gen) : 0;
      const knownGen = !bot ? (shell.mpPeerConnGens?.get(peer.peer_id) || 0) : 0;
      if (!bot && incomingGen > 0 && knownGen > 0 && incomingGen < knownGen) {
        return;
      }
      const genAdvanced = !bot && incomingGen > 0 && incomingGen > knownGen;
      if (genAdvanced) {
        if (!shell.mpPeerConnGens) shell.mpPeerConnGens = new Map();
        shell.mpPeerConnGens.set(peer.peer_id, incomingGen);
        shell.mpPeerVdfs?.delete(peer.peer_id);
        shell.wasm?.set_remote_peer_conn_gen?.(peer.peer_id, incomingGen);
      }
      const activeGen = incomingGen || knownGen;
      const prev = genAdvanced ? {} : (shell.mpPeers.get(peer.peer_id) || {});
      const incomingVeh = String(peer.vehicle || "").trim().toLowerCase();
      const prevVeh = String(prev.vehicle || "").trim().toLowerCase();
      const explicitClear = !bot && peer.custom_vdf === "";
      const stockVehicleChanged =
        !bot &&
        !peer.custom_vdf &&
        Boolean(incomingVeh) &&
        Boolean(prevVeh) &&
        incomingVeh !== prevVeh &&
        !incomingVeh.startsWith("remote_") &&
        !incomingVeh.startsWith("custom_");
      const clearedCustom = explicitClear || stockVehicleChanged || (genAdvanced && !peer.custom_vdf);
      const merged = {
        ...prev,
        ...peer,
        peer_id: peer.peer_id,
        conn_gen: activeGen,
        name: peer.name || prev.name || `Driver-${peer.peer_id}`,
        team: typeof peer.team === "number" ? peer.team : (prev.team ?? 2),
        vehicle: peer.vehicle || prev.vehicle || "litstock.vdf",
        paint: clearedCustom
          ? (peer.paint || "")
          : (typeof peer.paint === "string" ? peer.paint : (prev.paint || "")),
        pos: peer.pos || prev.pos || [2048, 10, 2048],
        rot: peer.rot || prev.rot || [0, 0, 0, 1],
        vel: peer.vel || prev.vel || [0, 0, 0],
        ping_ms: typeof peer.ping_ms === "number" ? peer.ping_ms : (prev.ping_ms || 0),
        ready: typeof peer.ready === "boolean" ? peer.ready : Boolean(prev.ready),
      };
      if (clearedCustom) {
        delete merged.custom_vdf;
        shell.mpPeerVdfs?.delete(merged.peer_id);
        if (shell.wasm?.clear_remote_custom_vdf_gen) {
          shell.wasm.clear_remote_custom_vdf_gen(merged.peer_id, activeGen);
        } else {
          shell.wasm?.clear_remote_custom_vdf?.(merged.peer_id);
        }
      }
      if (bot) shell.mpBotNames.set(peer.peer_id, merged.name);
      else shell.mpPeers.set(peer.peer_id, merged);
      const pedPos = merged.ped_pos || merged.pos;
      const pedVel = merged.ped_vel || [0, 0, 0];
      shell.wasm?.upsert_remote_peer(
        merged.peer_id,
        merged.name,
        merged.team,
        merged.vehicle,
        merged.paint,
        merged.pos[0], merged.pos[1], merged.pos[2],
        merged.rot[0], merged.rot[1], merged.rot[2], merged.rot[3],
        merged.vel[0], merged.vel[1], merged.vel[2],
        Boolean(merged.destroyed),
        Boolean(merged.on_foot),
        pedPos[0], pedPos[1], pedPos[2],
        merged.ped_yaw || 0,
        pedVel[0], pedVel[1], pedVel[2],
        merged.ped_grounded !== false,
      );
      shell.wasm?.set_remote_peer_visuals?.(
        merged.peer_id,
        Number(merged.steer) || 0,
        Number(merged.flags) || 0,
        Number(merged.wheel_blown) || 0,
        Number(merged.ped_anim) || 0,
      );
      if (shell.wasm?.set_remote_peer_extended_state) {
        const av = Array.isArray(merged.ang_vel) ? merged.ang_vel : [NaN, NaN, NaN];
        shell.wasm.set_remote_peer_extended_state(
          merged.peer_id,
          typeof merged.health === "number" ? merged.health : -1,
          typeof merged.armor === "number" ? merged.armor : -1,
          typeof merged.max_armor === "number" ? merged.max_armor : -1,
          typeof merged.max_internal === "number" ? merged.max_internal : -1,
          typeof merged.engine_running === "boolean" ? (merged.engine_running ? 1 : 0) : -1,
          typeof merged.turret_yaw === "number" ? merged.turret_yaw : NaN,
          Number(av[0]),
          Number(av[1]),
          Number(av[2]),
          typeof merged.selected_weapon === "number" ? merged.selected_weapon : -1,
        );
      }
      if (bot) return;
      if (merged.custom_vdf && shell.mpPeerVdfs?.get(merged.peer_id) !== merged.custom_vdf) {
        if (!shell.mpPeerVdfs) shell.mpPeerVdfs = new Map();
        shell.mpPeerVdfs.set(merged.peer_id, merged.custom_vdf);
        if (shell.wasm?.apply_remote_custom_vdf_gen) {
          shell.wasm.apply_remote_custom_vdf_gen(merged.peer_id, activeGen, merged.custom_vdf);
        } else {
          shell.wasm?.apply_remote_custom_vdf?.(merged.peer_id, merged.custom_vdf);
        }
      }
      shell.wasm?.set_mp_status(`MP: ${shell.mpPeers.size + 1} PLAYERS`);
      renderMpRoster();
    };
    const replayPeerCustomVdfs = () => {
      if (!shell.mpPeerVdfs) return;
      for (const [pid, vdfText] of shell.mpPeerVdfs.entries()) {
        const gen = shell.mpPeerConnGens?.get(pid) || 0;
        if (shell.wasm?.apply_remote_custom_vdf_gen) {
          shell.wasm.apply_remote_custom_vdf_gen(pid, gen, vdfText);
        } else {
          shell.wasm?.apply_remote_custom_vdf?.(pid, vdfText);
        }
      }
    };
    const syncMatch = (arena, mode) => {
      if (mode && dom.modeSelect) {
        dom.modeSelect.value = mode;
        if (dom.ddQuickMode) dom.ddQuickMode.value = mode;
        if (dom.ddMpMode) dom.ddMpMode.value = mode;
        shell.wasm?.set_game_mode(mode);
      }
      if (arena && arena !== currentArenaId()) {
        const url = new URL(location.href);
        url.searchParams.set("level", arena);
        history.replaceState(null, "", url);
        renderArenaSelect();
        shell.wasm?.switch_arena(arena);
        replayPeerCustomVdfs();
        startArenaMusic(arena);
      }
    };
    const syncRoomMod = async (modMeta) => {
      if (!modMeta?.name || shell.overlay.has(modMeta.name)) return;
      try {
        const res = await fetch(`${assetBaseUrl()}/api/rooms/${encodeURIComponent(shell.mpRoom)}/mods/${encodeURIComponent(modMeta.name)}`);
        if (!res.ok) return;
        const bytes = new Uint8Array(await res.arrayBuffer());
        addOverlayFile(modMeta.name, bytes);
        if (/\.msa$/i.test(modMeta.name)) {
          const id = modMeta.name.slice(0, -4).toLowerCase();
          if (!shell.arenas.some((a) => a.id === id)) {
            shell.arenas.push({
              id,
              file: modMeta.name,
              description: msaDescription(bytes),
              music_track: msaMusicTrack(bytes),
              is_custom: true,
            });
            shell.arenas.sort(byArena);
            renderArenaSelect();
          }
        }
      } catch {}
    };
    if (msg.type === "error") {
      // R1: non-fatal room errors (e.g. non-host setting change, VDF rule) notify in chat without kicking
      if (msg.fatal) {
        if (dom.ddMpErr) dom.ddMpErr.textContent = msg.message || "Could not join room.";
        if (dom.hostErr) dom.hostErr.textContent = msg.message || "Could not join room.";
        showDynaDyne("mp");
        leaveMultiplayer();
      } else {
        appendLobbyChat("Room Rule", msg.message || "Action rejected by room rules.");
      }
    } else if (msg.type === "welcome") {
      shell.mpPeerId = msg.peer_id;
      shell.mpHostPeerId = msg.host_peer_id ?? msg.peer_id;
      shell.mpModToken = msg.mod_token || "";
      shell.mpMaxPlayers = msg.max_players || 8;
      shell.mpTeamCount = msg.team_count || 0;
      shell.wasm?.set_mp_peer_id?.(msg.peer_id);
      syncMpAi(msg);
      shell.mpReady = false;
      shell.mpRoomName = msg.room_name || msg.room;
      if (typeof msg.team === "number") {
        syncTeamSelectors(msg.team);
        shell.wasm?.set_local_team?.(msg.team);
      }
      if (typeof msg.time_limit_min === "number" || typeof msg.potato_timer_sec === "number") {
        shell.wasm?.set_match_options?.(msg.time_limit_min || 0, msg.potato_timer_sec || 60);
        shell.wasm?.set_condition_limit?.(msg.condition_limit || 0);
      }
      if (typeof msg.team_count === "number") {
        shell.wasm?.set_team_count?.(msg.team_count);
      }
      if (typeof msg.auto_respawn === "boolean") {
        shell.wasm?.set_auto_respawn?.(msg.auto_respawn);
      }
      const rules = {
        max_value: Number(msg.max_value) || 0,
        max_weight_class: String(msg.max_weight_class || ""),
        restrict_flags: Array.isArray(msg.restrict_flags) ? msg.restrict_flags : [],
      };
      shell.mpRoomRules = rules;
      shell.tetris?.setRoomRules?.(rules);
      // R3: download all room mods BEFORE switching to the room's custom arena so .mrm/.stf exist in overlay
      Promise.all((msg.mods || []).map((m) => syncRoomMod(m))).then(() => {
        if (shell.mpWs !== ws) return;
        syncMatch(msg.arena, msg.mode);
        shell.wasm?.set_team_count?.(shell.mpTeamCount);
        for (const peer of msg.peers || []) upsert(peer);
        if (!isMpHost()) {
          for (const bot of msg.bots || []) {
            if (isRoomBot(bot.peer_id)) upsert(bot, true);
          }
        }
        for (const pid of msg.broken_props || []) shell.wasm?.apply_remote_prop_broken(pid, 0, 4, 14);
        // N5: replay live hazards (mines, oil/fire trails) with exact remaining TTL for late joiners
        for (const h of msg.active_hazards || []) {
          if (Array.isArray(h.pos) && h.pos.length === 3) {
            shell.wasm?.apply_remote_hazard_with_ttl?.(
              h.peer_id,
              h.kind || "oil",
              h.pos[0], h.pos[1], h.pos[2],
              h.radius || 1.5,
              h.damage || 2500,
              Number(h.remaining_life_sec) || 0,
            );
          }
        }
        shell.wasm?.set_mp_status(`MP: ${shell.mpRoomName} (${shell.mpPeers.size + 1})`);
        renderMpRoster();
        refreshLobbyRooms();
      });
    } else if (msg.type === "host_changed") {
      shell.mpHostPeerId = msg.host_peer_id;
      syncMpAi();
      if (shell.mpPeerId === shell.mpHostPeerId) {
        // Retail strings.ldl exact host-migration notice
        appendLobbyChat("System", "You have become the host of this game");
      }
      renderMpRoster();
      if (shell.matchOverShown) updateMatchResultControls();
    } else if (msg.type === "peer_joined" || msg.type === "peer_state") {
      const incomingGen = Number.isFinite(Number(msg.peer?.conn_gen)) ? Number(msg.peer.conn_gen) : 0;
      const knownGen = msg.peer ? (shell.mpPeerConnGens?.get(msg.peer.peer_id) || 0) : 0;
      const isStalePacket = incomingGen > 0 && knownGen > 0 && incomingGen < knownGen;
      const isNewPeer =
        msg.type === "peer_joined" &&
        msg.peer &&
        !isStalePacket &&
        msg.peer.peer_id !== shell.mpPeerId &&
        !shell.mpPeers.has(msg.peer.peer_id);
      if (msg.type === "peer_joined" && msg.peer && !isStalePacket && !msg.peer.custom_vdf) {
        shell.mpPeerVdfs?.delete(msg.peer.peer_id);
        if (shell.wasm?.clear_remote_custom_vdf_gen) {
          shell.wasm.clear_remote_custom_vdf_gen(msg.peer.peer_id, incomingGen || knownGen);
        } else {
          shell.wasm?.clear_remote_custom_vdf?.(msg.peer.peer_id);
        }
      }
      upsert(msg.peer);
      if (isNewPeer) {
        appendLobbyChat("System", `${msg.peer.name || `Driver-${msg.peer.peer_id}`} entered the game`);
      }
      // Shadows are never human members, ready voters, kick targets or host candidates.
      if (!isMpHost() && msg.peer?.peer_id === shell.mpHostPeerId) {
        for (const bot of msg.bots || []) {
          if (isRoomBot(bot.peer_id)) upsert(bot, true);
        }
      }
    } else if (msg.type === "peer_fired") {
      if (msg.peer_id !== shell.mpPeerId && !(isMpHost() && isRoomBot(msg.peer_id))) {
        shell.wasm?.apply_remote_fire(
          msg.peer_id,
          msg.origin[0], msg.origin[1], msg.origin[2],
          msg.velocity[0], msg.velocity[1], msg.velocity[2],
          msg.damage, msg.splash, msg.sound || "wlmgun.wav",
          msg.weapon_class || "",
          Number(msg.target_peer_id) || 0,
        );
      }
    } else if (msg.type === "peer_decoy") {
      if (msg.peer_id !== shell.mpPeerId && !(isMpHost() && isRoomBot(msg.peer_id))) {
        shell.wasm?.apply_remote_decoy?.(
          msg.peer_id,
          Boolean(msg.is_flare),
          msg.pos[0], msg.pos[1], msg.pos[2],
          msg.velocity[0], msg.velocity[1], msg.velocity[2],
        );
      }
    } else if (msg.type === "peer_dropped_hazard") {
      if (msg.peer_id !== shell.mpPeerId && !(isMpHost() && isRoomBot(msg.peer_id))) {
        shell.wasm?.apply_remote_hazard?.(
          msg.peer_id,
          msg.kind || "oil",
          msg.pos[0], msg.pos[1], msg.pos[2],
          msg.radius || 3.5, msg.damage || 1800,
        );
      }
    } else if (msg.type === "mode_sync") {
      if (Array.isArray(msg.restrict_flags)) {
        const nextRules = {
          ...(shell.mpRoomRules || { max_value: 0, max_weight_class: "" }),
          restrict_flags: msg.restrict_flags,
        };
        shell.mpRoomRules = nextRules;
        shell.tetris?.setRoomRules?.(nextRules);
      }
      if (msg.from_peer_id !== shell.mpPeerId) {
        if (typeof msg.team_count === "number" && msg.team_count !== shell.mpTeamCount) {
          shell.mpTeamCount = msg.team_count;
          shell.wasm?.set_team_count?.(msg.team_count);
        }
        shell.wasm?.apply_mode_sync_json?.(JSON.stringify(msg));
      }
      if (msg.match_over && !shell.matchOverShown) {
        handleMatchOverPayload(msg);
      }
    } else if (msg.type === "peer_damaged") {
      if (msg.target_peer_id === shell.mpPeerId) {
        shell.wasm?.apply_remote_damage(msg.from_peer_id, msg.amount, msg.weapon_class || "");
      } else if (isMpHost() && isRoomBot(msg.target_peer_id)) {
        shell.wasm?.apply_remote_bot_damage?.(msg.target_peer_id, msg.from_peer_id, msg.amount, msg.weapon_class || "");
      }
    } else if (msg.type === "peer_killed") {
      // N1: dying local player already recorded their own death locally; never double-count on echo
      if (msg.victim_peer_id !== shell.mpPeerId) {
        shell.wasm?.apply_remote_kill?.(msg.victim_peer_id, Number(msg.attacker_peer_id) || 0);
      }
    } else if (msg.type === "prop_broken") {
      if (msg.peer_id !== shell.mpPeerId) {
        const v = msg.velocity || [0, 4, 14];
        shell.wasm?.apply_remote_prop_broken(msg.prop_id, v[0], v[1], v[2]);
      }
    } else if (msg.type === "mod_available") {
      if (Array.isArray(msg.restrict_flags)) {
        const nextRules = {
          ...(shell.mpRoomRules || { max_value: 0, max_weight_class: "" }),
          restrict_flags: msg.restrict_flags,
        };
        shell.mpRoomRules = nextRules;
        shell.tetris?.setRoomRules?.(nextRules);
      }
      syncRoomMod(msg.mod_file);
    } else if (msg.type === "peer_left") {
      const leaving = shell.mpPeers.get(msg.peer_id);
      shell.mpPeers.delete(msg.peer_id);
      shell.mpPeerVdfs?.delete(msg.peer_id);
      shell.wasm?.remove_remote_peer(msg.peer_id);
      shell.wasm?.set_mp_status(`MP: ${shell.mpPeers.size + 1} PLAYERS`);
      if (leaving) {
        // Retail M6 (`simtext.txt` #111)
        appendLobbyChat("System", `${leaving.name || `Driver-${msg.peer_id}`} lost his connection to the host!`);
      }
      renderMpRoster();
    } else if (msg.type === "peer_team_changed") {
      if (msg.peer_id === shell.mpPeerId) {
        syncTeamSelectors(msg.team);
        shell.wasm?.set_local_team?.(msg.team);
        renderMpRoster();
      } else {
        const p = shell.mpPeers.get(msg.peer_id);
        if (p) {
          p.team = msg.team;
          upsert(p);
        }
      }
    } else if (msg.type === "peer_ready_changed") {
      if (msg.peer_id === shell.mpPeerId) {
        shell.mpReady = Boolean(msg.ready);
        renderMpRoster();
      } else {
        const p = shell.mpPeers.get(msg.peer_id);
        if (p) {
          p.ready = Boolean(msg.ready);
          shell.mpPeers.set(msg.peer_id, p);
          renderMpRoster();
        }
      }
    } else if (msg.type === "pong") {
      if (typeof msg.ts_ms === "number") {
        shell.mpRttMs = Math.max(1, Math.round(Date.now() - msg.ts_ms));
        const rttTag = ` | ${shell.mpRttMs}ms`;
        shell.wasm?.set_mp_status(`MP: ${shell.mpRoomName} (${shell.mpPeers.size + 1}${rttTag})`);
        shell.wasm?.set_local_ping_ms?.(shell.mpRttMs);
        renderMpRoster();
      }
    } else if (msg.type === "match_changed") {
      if (Array.isArray(msg.restrict_flags)) {
        const nextRules = {
          ...(shell.mpRoomRules || { max_value: 0, max_weight_class: "" }),
          restrict_flags: msg.restrict_flags,
        };
        shell.mpRoomRules = nextRules;
        shell.tetris?.setRoomRules?.(nextRules);
      }
      // An AI-only edit must not reset the mode's scores or active objectives.
      if (msg.arena !== currentArenaId() || msg.mode !== dom.modeSelect?.value) {
        hideMatchResult();
        syncMatch(msg.arena, msg.mode);
      }
      if (typeof msg.team_count === "number" && msg.team_count !== shell.mpTeamCount) {
        shell.mpTeamCount = msg.team_count;
        shell.wasm?.set_team_count?.(msg.team_count);
      }
      syncMpAi(msg);
      if (shell.mpPeerId != null && shell.mpPeerId !== shell.mpHostPeerId) {
        // Retail strings.ldl exact host-setup change notice
        appendLobbyChat("System", "Attention! Host changed game setup");
      }
      renderMpRoster();
      refreshLobbyRooms();
    } else if (msg.type === "match_restarted") {
      shell.mpReady = false;
      for (const p of shell.mpPeers.values()) p.ready = false;
      hideMatchResult();
      hideDynaDyne();
      const targetMode = msg.mode || dom.modeSelect?.value || "ctt";
      const targetArena = msg.arena || currentArenaId();
      if (targetMode && dom.modeSelect) {
        dom.modeSelect.value = targetMode;
        if (dom.ddQuickMode) dom.ddQuickMode.value = targetMode;
        if (dom.ddMpMode) dom.ddMpMode.value = targetMode;
      }
      shell.wasm?.set_game_mode?.(targetMode);
      if (targetArena) {
        const url = new URL(location.href);
        url.searchParams.set("level", targetArena);
        history.replaceState(null, "", url);
        renderArenaSelect();
        shell.wasm?.switch_arena?.(targetArena);
        syncMpAi();
        replayPeerCustomVdfs();
        startArenaMusic(targetArena);
      }
      renderMpRoster();
      appendLobbyChat("System", "Match restarted — rolling out!");
      dom.canvas?.focus();
    } else if (msg.type === "match_launched") {
      shell.mpReady = false;
      for (const p of shell.mpPeers.values()) p.ready = false;
      hideMatchResult();
      hideDynaDyne();
      const targetMode = msg.mode || dom.modeSelect?.value || "ctt";
      const targetArena = msg.arena || currentArenaId();
      if (targetMode && dom.modeSelect) {
        dom.modeSelect.value = targetMode;
        if (dom.ddQuickMode) dom.ddQuickMode.value = targetMode;
        if (dom.ddMpMode) dom.ddMpMode.value = targetMode;
      }
      shell.wasm?.set_game_mode?.(targetMode);
      if (targetArena) {
        const url = new URL(location.href);
        url.searchParams.set("level", targetArena);
        history.replaceState(null, "", url);
        renderArenaSelect();
        shell.wasm?.switch_arena?.(targetArena);
        syncMpAi();
        replayPeerCustomVdfs();
        startArenaMusic(targetArena);
      }
      renderMpRoster();
      const gname = shell.mpRoomName || targetArena || "Game";
      const launchMsg = shell.mpPeerId != null && shell.mpPeerId === shell.mpHostPeerId
        ? `You have launched the ${gname}`
        : `Host launched ${gname}`;
      appendLobbyChat("System", launchMsg);
      dom.canvas?.focus();
    } else if (msg.type === "kicked") {
      if (msg.peer_id === shell.mpPeerId) {
        const gname = shell.mpRoomName || "Game";
        const reason = msg.reason || `Sorry, host has kicked you out of ${gname}`;
        if (dom.ddMpErr) dom.ddMpErr.textContent = reason;
        appendLobbyChat("System", reason);
        showDynaDyne("mp");
        leaveMultiplayer();
      }
    } else if (msg.type === "chat") {
      if (msg.channel === "whisper") {
        const sender = msg.from || msg.name || "Driver";
        const target = msg.to ? ` -> ${msg.to}` : "";
        appendLobbyChat(`[WHISPER ${sender}${target}]`, msg.text || "");
      } else if (msg.channel === "team") {
        if (msg.team && msg.team === shell.mpTeam) {
          appendLobbyChat(`[TEAM] ${msg.from || msg.name || "Driver"}`, msg.text || "");
        }
      } else {
        appendLobbyChat(msg.from || msg.name || "Driver", msg.text || "");
      }
    }
  });

  const disconnect = () => {
    if (shell.mpWs === ws) {
      const lostMsg = "Your connection to the game was lost!";
      if (dom.ddMpErr) dom.ddMpErr.textContent = lostMsg;
      appendLobbyChat("System", lostMsg);
      leaveMultiplayer();
    }
  };
  ws.addEventListener("close", disconnect);
  ws.addEventListener("error", disconnect);
}

function leaveMultiplayer() {
  if (shell.mpTimer) {
    clearInterval(shell.mpTimer);
    shell.mpTimer = null;
  }
  if (shell.mpWs) {
    try {
      shell.mpWs.close();
    } catch {}
    shell.mpWs = null;
  }
  for (const id of shell.mpPeers.keys()) {
    shell.wasm?.remove_remote_peer(id);
  }
  shell.mpPeers.clear();
  shell.mpPeerVdfs?.clear();
  shell.mpPeerConnGens?.clear();
  shell.mpPendingClearCustomVdf = false;
  shell.mpSentVdfHash = "";
  if (shell.mpPeerId != null) shell.wasm?.set_mp_peer_id?.(0);
  shell.wasm?.set_auto_respawn?.(Boolean(shell.autoRespawn));
  shell.mpBotNames.clear();
  shell.mpAiBots = 0;
  shell.mpAiDifficulty = 1;
  shell.mpMaxPlayers = 8;
  shell.mpTeamCount = 0;
  if (shell.mpTeam === 0) shell.mpTeam = 1;
  shell.mpPeerId = null;
  shell.mpHostPeerId = null;
  shell.mpReady = false;
  shell.mpRoomRules = null;
  shell.tetris?.setRoomRules?.(null);
  if (dom.mpToggle) dom.mpToggle.textContent = "Join MP";
  shell.wasm?.set_mp_status("SOLO + BOTS");
  syncTopBarMissionControls(currentArenaId());
  renderMpRoster();
  if (shell.matchOverShown) updateMatchResultControls();
}

function startSoloEventPoll() {
  if (shell.soloEventTimer) return;
  shell.soloEventTimer = window.setInterval(() => {
    if (!shell.wasm) return;
    if (shell.mpWs && shell.mpWs.readyState === WebSocket.OPEN) return;
    const evRaw = shell.wasm.drain_mp_events_json?.();
    if (evRaw && evRaw !== "[]") {
      try {
        for (const ev of JSON.parse(evRaw)) {
          if (ev.type === "mode_changed" && dom.modeSelect) {
            dom.modeSelect.value = ev.mode;
          } else if (ev.type === "arena_error") {
            const msg = `Arena load failed (${ev.level || "custom"}): ${ev.error || "unknown error"}`;
            if (dom.overlayStatus) dom.overlayStatus.textContent = msg;
            appendLobbyChat("System", msg);
          } else if (ev.type === "mission_result") {
            handleMissionResult(ev);
          } else if (ev.type === "gamepad_rumble") {
            triggerGamepadRumble(ev.strong, ev.weak, ev.ms);
          } else if (ev.type === "mode_sync" && ev.match_over && !shell.matchOverShown) {
            handleMatchOverPayload(ev);
          } else if ((ev.type === "match_over" || ev.type === "match_ended") && !shell.matchOverShown) {
            handleMatchOverPayload(ev, true);
          }
        }
      } catch {}
    }
    if (!shell.matchOverShown && shell.wasm.get_match_result_json) {
      try {
        const resRaw = shell.wasm.get_match_result_json();
        if (resRaw) {
          const parsed = JSON.parse(resRaw);
          if (parsed?.match_over) {
            handleMatchOverPayload(parsed);
          } else if (shell.pendingMatchResult) {
            shell.pendingMatchResult = null;
            shell.matchOverAtMs = 0;
          }
        }
      } catch {}
    }
  }, 250);
}

async function startClient() {
  try {
    // Only expose `shell.wasm` after `mod.default()` finishes instantiating the WASM module,
    // so RAF audio/HUD pollers never invoke wasm-bindgen exports while `wasm` is undefined.
    const mod = await import(new URL("./pkg/i82_client.js", location.href).href);
    await mod.default();
    shell.wasm = mod;
    shell.wasm.set_rear_view_mirror?.(shell.rearViewMirror);
    shell.wasm.set_auto_respawn?.(Boolean(shell.autoRespawn));
    shell.wasm.set_lens_flares?.(shell.lensFlares !== false);
    shell.wasm.set_car_shine?.(shell.carShine !== false);
    shell.wasm.set_water_reflections?.(shell.waterReflections !== false);
    shell.wasm.set_hud_helpers?.(Boolean(shell.hudHelpers));
    shell.wasm.set_profanity_vo?.(Boolean(shell.profanityVo));
    shell.wasm.set_bail_out_dive?.(Boolean(shell.lostFeaturesActive && shell.bailOutDive));
  } catch (err) {
    showFatal(
      "The WebAssembly client did not start.",
      err,
      "Run scripts/build-web.sh to (re)build web/pkg, then reload this page.",
    );
    return false;
  }
  dom.boot.hidden = true;
  dom.fatal.hidden = true;
  if (shell.mpPeerId != null) {
    shell.wasm?.set_mp_peer_id?.(shell.mpPeerId);
    syncMpAi();
  }
  for (const [name, bytes] of shell.queuedOverlay.splice(0)) addOverlayFile(name, bytes);
  const curArena = currentArenaId();
  const isScriptedMission =
    shell.activeFlow === "trip" ||
    shell.activeFlow === "training" ||
    (/^[ta]\d/.test(curArena) && dom.modeSelect?.value !== "race");
  if (dom.modeSelect?.value && !isScriptedMission) {
    shell.wasm?.set_game_mode?.(dom.modeSelect.value);
  }
  if (typeof shell.localTeam === "number") {
    shell.wasm?.set_player_team?.(shell.localTeam);
  }
  if (!isScriptedMission) {
    if (shell.pendingCustomVdf && shell.wasm?.apply_custom_vdf) {
      shell.wasm.apply_custom_vdf(shell.pendingCustomVdf);
    } else if (shell.userPickedGarageVdf && shell.selectedGarageVdf && shell.wasm?.set_player_vehicle) {
      shell.wasm.set_player_vehicle(shell.selectedGarageVdf);
    }
  }
  shell.pushGfxOpts?.();
  pushKeybindingsToWasm();
  shell.wasm?.set_audio_muted?.(shell.musicMuted);
  startSoloEventPoll();
  syncMenuActiveGameState();
  return true;
}

async function ensureClientStarted(opts = {}) {
  if (!shell.hosted && !shell.local) return false;
  if (shell.wasm) return true;
  if (shell.startPromise) return shell.startPromise;
  const targetArena = opts.arena || currentArenaId();
  if (targetArena) {
    const url = new URL(location.href);
    url.searchParams.delete("arena");
    url.searchParams.set("level", targetArena);
    history.replaceState(null, "", url);
    renderArenaSelect(targetArena);
  }
  shell.startPromise = (async () => {
    setRetailLoadScreen(true, 45, "Starting WebAssembly / WebGL2 engine...");
    const ok = await startClient();
    setRetailLoadScreen(true, 100, "Arena Ready");
    setRetailLoadScreen(false);
    return ok;
  })();
  try {
    return await shell.startPromise;
  } finally {
    shell.startPromise = null;
  }
}

function renderOverlayStatus(note = "") {
  const names = [...shell.overlay];
  const count = names.length ? `overlay: ${names.length} file${names.length === 1 ? "" : "s"}` : "";
  dom.overlayStatus.textContent = `${count}${count && note ? " " : ""}${note}`;
  dom.overlayStatus.title = names.join("\n");
}

function addOverlayFile(name, bytes) {
  const key = name.toLowerCase();
  webAudio.missing.delete(key);
  webAudio.buffers.delete(key);
  const data = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  if (key.endsWith(".tga")) {
    if (!shell.overlayTgaBytes) shell.overlayTgaBytes = new Map();
    shell.overlayTgaBytes.set(key, data);
  } else if (key.endsWith(".wav")) {
    // M1: cache custom/mod WAVs so WebAudio plays modded sound effects directly without server 404
    if (!shell.overlayWavBytes) shell.overlayWavBytes = new Map();
    shell.overlayWavBytes.set(key, data);
  }
  if (shell.wasm) shell.wasm.load_overlay_file(key, data);
  else shell.queuedOverlay.push([key, data]);
  shell.overlay.add(key);
  renderOverlayStatus();
  return true;
}

// U3: decode local-folder / dropped uncompressed 24/32-bit TGA paintjobs to a preview data URL
window.__i82LocalTgaPreview = (name) => {
  const key = String(name || "").toLowerCase();
  const data = shell.overlayTgaBytes?.get(key);
  if (!data || data.length < 18) return null;
  const idLen = data[0];
  const imgType = data[2];
  const w = data[12] | (data[13] << 8);
  const h = data[14] | (data[15] << 8);
  const bpp = data[16];
  const desc = data[17];
  if (imgType !== 2 || (bpp !== 24 && bpp !== 32) || !w || !h || w > 1024 || h > 1024) return null;
  const bytesPerPx = bpp >> 3;
  const off = 18 + idLen;
  if (off + w * h * bytesPerPx > data.length) return null;
  const c = document.createElement("canvas");
  c.width = w;
  c.height = h;
  const ctx = c.getContext("2d");
  const img = ctx.createImageData(w, h);
  const topOrigin = (desc & 0x20) !== 0;
  for (let y = 0; y < h; y += 1) {
    const sy = topOrigin ? y : h - 1 - y;
    for (let x = 0; x < w; x += 1) {
      const si = off + (sy * w + x) * bytesPerPx;
      const di = (y * w + x) * 4;
      img.data[di] = data[si + 2];
      img.data[di + 1] = data[si + 1];
      img.data[di + 2] = data[si];
      img.data[di + 3] = 255;
    }
  }
  ctx.putImageData(img, 0, 0);
  return c.toDataURL("image/png");
};

function msaDescription(bytes) {
  const text = new TextDecoder("windows-1252").decode(bytes);
  return /^\s*Mission_Description\s*:\s*"([^"]*)"/im.exec(text)?.[1] ?? "";
}

function msaMusicTrack(bytes) {
  const text = new TextDecoder("windows-1252").decode(bytes);
  const m = /^\s*Music_Track\s*:\s*(\d+)/im.exec(text);
  return m ? Number(m[1]) : 0;
}

export async function readZfsDirectory(file) {
  const header = new DataView(await file.slice(0, 28).arrayBuffer());
  if (ZFS3_MAGIC.some((byte, i) => header.getUint8(i) !== byte)) return [];
  const nameLength = header.getUint32(8, true);
  const entriesPerBlock = header.getUint32(12, true);
  const fileCount = header.getUint32(16, true);
  let next = header.getUint32(24, true);
  const entrySize = nameLength + 20;
  const members = [];
  while (members.length < fileCount && next !== 0) {
    const inBlock = Math.min(fileCount - members.length, entriesPerBlock);
    const block = new DataView(
      await file.slice(next, next + 4 + inBlock * entrySize).arrayBuffer(),
    );
    next = block.getUint32(0, true);
    for (let i = 0; i < inBlock; i += 1) {
      const at = 4 + i * entrySize;
      let end = at;
      while (end < at + nameLength && block.getUint8(end) !== 0) end += 1;
      const name = String.fromCharCode(
        ...new Uint8Array(block.buffer, block.byteOffset + at, end - at),
      );
      members.push({
        name,
        offset: block.getUint32(at + nameLength, true),
        size: block.getUint32(at + nameLength + 8, true),
      });
    }
  }
  return members;
}

export async function indexGameDir(root) {
  const index = new Map();
  const add = (name, priority, entry) => {
    const key = name.toLowerCase();
    if (!index.has(key) || priority >= index.get(key).priority) {
      index.set(key, { priority, ...entry });
    }
  };
  const walk = async (dir, path) => {
    const children = [];
    for await (const child of dir.entries()) children.push(child);
    children.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0));
    for (const [name, handle] of children) {
      const rel = path + name;
      if (handle.kind === "file") {
        if (/\.zfs$/i.test(name)) {
          const archive = await handle.getFile();
          const zfsPriority = /^addon\//i.test(rel) ? PRIORITY.addon : PRIORITY.zfsMember;
          for (const member of await readZfsDirectory(archive)) {
            add(member.name, zfsPriority, { archive, offset: member.offset, size: member.size });
          }
        } else {
          add(name, /^addon\//i.test(rel) ? PRIORITY.addon : PRIORITY.loose, { handle });
        }
      } else if (handle.kind === "directory") {
        await walk(handle, `${rel}/`);
      }
    }
  };
  await walk(root, "");
  return { name: root.name, index };
}

export function localRead(index, name) {
  const base = name.trim().toLowerCase().split(/[\\/]/).pop();
  const direct = index.get(base);
  const compressed = /\.mrm$/.test(base) ? index.get(`${base.slice(0, -4)}.mr~`) : undefined;
  if (compressed && (!direct || compressed.priority > direct.priority)) {
    return { compressed: `${base.slice(0, -4)}.mr~`, entry: compressed };
  }
  return direct ? { entry: direct } : null;
}

export async function readEntry(entry) {
  const file = entry.archive ?? (await entry.handle.getFile());
  const blob = entry.archive ? file.slice(entry.offset, entry.offset + entry.size) : file;
  return new Uint8Array(await blob.arrayBuffer());
}

function parseLocalIgamesCfg(bytes) {
  if (!bytes || bytes.length < 96) return [];
  const dec = new TextDecoder("latin1");
  const cstr = (slice) => {
    const z = slice.indexOf(0);
    return dec.decode(z >= 0 ? slice.subarray(0, z) : slice).trim();
  };
  const modeMap = ["scored", "killfest", "potato", "ctt", "race"];
  const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const out = [];
  let off = 0;
  while (off + 96 <= bytes.length && bytes[off] === 0x5f) {
    const userLen = bytes[off + 95];
    const recEnd = off + 96 + userLen;
    if (recEnd > bytes.length) break;
    const hdrMax = bytes[off + 17];
    const name = cstr(bytes.subarray(off + 23, off + 95));
    const user = bytes.subarray(off + 96, recEnd);
    const descNul = user.indexOf(0);
    if (descNul < 0 || user.length - (descNul + 1) < 52) break;
    const description = dec.decode(user.subarray(0, descNul)).trim();
    const tailOff = off + 96 + descNul + 1;
    const mode = modeMap[bytes[tailOff]] || "killfest";
    const maxPlayers = Math.max(2, Math.min(8, Math.max(dv.getUint32(tailOff + 5, true), hdrMax)));
    const conditionLimit = dv.getUint32(tailOff + 9, true);
    const timeLimitMin = dv.getUint32(tailOff + 13, true);
    const arena = cstr(bytes.subarray(tailOff + 47, recEnd)).toLowerCase().replace(/\.msa$/i, "");
    if (name && arena) {
      const idx = out.length;
      out.push({
        name,
        description,
        arena,
        mode,
        max_players: maxPlayers,
        ai_bots: Math.max(0, maxPlayers - 1),
        condition_limit: conditionLimit,
        time_limit_min: timeLimitMin,
        ais_file: `ais${String(idx).padStart(2, "0")}.cfg`,
      });
    }
    off = recEnd;
  }
  return out;
}

async function pickLocalFolder() {
  let root;
  try {
    root = await window.showDirectoryPicker({ id: "i82-game-dir", mode: "read" });
  } catch (err) {
    if (err?.name === "AbortError") return;
    showFatal("The local folder could not be opened.", err);
    return;
  }
  const source = await indexGameDir(root);
  const arenas = [];
  for (const [key, entry] of source.index) {
    if (/\.msa$/.test(key)) {
      const msaBytes = await readEntry(entry);
      arenas.push({
        id: key.slice(0, -4),
        file: key,
        description: msaDescription(msaBytes),
        music_track: msaMusicTrack(msaBytes),
        is_custom: entry.priority === PRIORITY.addon,
      });
    }
  }
  if (!arenas.length) {
    showBoot(
      "No arenas in that folder",
      `"${source.name}" holds no .msa arena files. Pick the extracted Interstate '82 folder, the one containing i82.zfs or m01.msa.`,
    );
    return;
  }
  shell.local = { ...source, arenas };
  const igFound = localRead(shell.local.index, "igames.cfg");
  if (igFound) {
    const localPresets = parseLocalIgamesCfg(await readEntry(igFound.entry));
    if (localPresets.length) {
      shell.garage = shell.garage || {};
      shell.garage.instant_presets = localPresets;
      renderInstantActionPresets();
    }
  }
  const subFound = localRead(shell.local.index, "subtitle.txt");
  if (subFound) {
    const subBytes = await readEntry(subFound.entry);
    loadSubtitleText(new TextDecoder("latin1").decode(subBytes));
  }
  await prewarmLocalUiAssets();
  applyDynaDyneSkins();
  renderAssetSource();
  await loadArenas();
  await loadVehiclesCatalog().catch(() => {});
  if (shell.wasm) await switchArena(currentArenaId());
  else showDynaDyne("main");
}

async function serveLocal(name) {
  const found = localRead(shell.local.index, name);
  if (!found) {
    return new Response(`not found in the local folder: ${name}\n`, { status: 404 });
  }
  const bytes = await readEntry(found.entry);
  if (!found.compressed) return new Response(bytes, { status: 200 });
  // A compressed .mr~ terrain goes into the overlay under its own name so the client's
  // LZB decoder runs; the 404 keeps the client from storing it under the .mrm name.
  shell.wasm.load_overlay_file(found.compressed, bytes);
  return new Response(null, { status: 404 });
}

function installFetchBridge() {
  // The wasm client resolves every asset with GET <base>/assets/file/<name> and the shell
  // loads UI sprites via /assets/ui/<name>. With a local folder picked, serve both locally.
  const fetchNative = window.fetch.bind(window);
  window.fetch = (input, init) => {
    const parsed = new URL(input instanceof Request ? input.url : input, location.href);
    const path = parsed.pathname;
    if (shell.local) {
      const fileMatch = ASSET_FILE_ROUTE.exec(path);
      if (fileMatch) return serveLocal(decodeURIComponent(fileMatch[1]));
      const uiMatch = ASSET_UI_ROUTE.exec(path);
      if (uiMatch) {
        return serveLocalUiAsset(
          decodeURIComponent(uiMatch[1]),
          parsed.searchParams.get("opaque") === "true",
        );
      }
    }
    return fetchNative(input, init);
  };
}

async function readDataTransfer(dataTransfer) {
  const collectEntryFiles = async (entry, path = "", out = []) => {
    if (entry.isFile) {
      const file = await new Promise((done, fail) => entry.file(done, fail));
      out.push({ path: `${path}${entry.name}`, file });
    } else if (entry.isDirectory) {
      const reader = entry.createReader();
      for (;;) {
        const batch = await new Promise((done, fail) => reader.readEntries(done, fail));
        if (!batch.length) break;
        for (const child of batch) {
          await collectEntryFiles(child, `${path}${entry.name}/`, out);
        }
      }
    }
    return out;
  };
  const dropped = [];
  for (const item of dataTransfer.items) {
    const entry = item.webkitGetAsEntry?.();
    if (entry) {
      const files = await collectEntryFiles(entry);
      dropped.push(...files);
    } else if (item.kind === "file") {
      const file = item.getAsFile();
      if (file) dropped.push({ path: file.name, file });
    }
  }
  return dropped;
}

async function overlayDropped(dataTransfer) {
  const dropped = await readDataTransfer(dataTransfer);
  if (!dropped.length) return;
  const fromAddon = ({ path }) => /(^|\/)addon\//i.test(path);
  dropped.sort((a, b) => Number(fromAddon(a)) - Number(fromAddon(b)) || a.path.localeCompare(b.path));
  let arena = null;
  let skipped = 0;
  const modUploads = [];
  for (const { file } of dropped) {
    const name = file.name.toLowerCase();
    if (/\.zfs$/.test(name)) {
      skipped += 1;
      continue;
    }
    const bytes = new Uint8Array(await file.arrayBuffer());
    addOverlayFile(name, bytes);
    if (name === "subtitle.txt") {
      const count = loadSubtitleText(new TextDecoder("latin1").decode(bytes));
      renderOverlayStatus(`(loaded ${count} VO subtitles from subtitle.txt)`);
    }
    if (shell.mpWs?.readyState === WebSocket.OPEN && shell.hosted) {
      const headers = shell.mpModToken ? { "X-I82-Mod-Token": shell.mpModToken } : {};
      modUploads.push(
        fetch(`${assetBaseUrl()}/api/rooms/${encodeURIComponent(shell.mpRoom)}/mods/${encodeURIComponent(name)}`, {
          method: "POST",
          headers,
          body: bytes,
        })
          .then(async (res) => {
            if (!res.ok) {
              const reason = (await res.text().catch(() => "")) || `HTTP ${res.status}`;
              return `${name}: ${reason.trim()}`;
            }
            return null;
          })
          .catch((err) => `${name}: ${err?.message || "network error"}`),
      );
    }
    if (!arena && /\.msa$/.test(name)) {
      arena = { id: name.slice(0, -4), description: msaDescription(bytes), music_track: msaMusicTrack(bytes) };
    }
  }
  if (modUploads.length) {
    const uploadErrs = (await Promise.all(modUploads)).filter(Boolean);
    if (uploadErrs.length) {
      const msg = `Mod upload rejected (${uploadErrs.slice(0, 3).join("; ")})`;
      appendLobbyChat("System", msg);
      renderOverlayStatus(`(${msg})`);
    }
  }
  if (arena) {
    if (!shell.arenas.some((existing) => existing.id === arena.id)) {
      shell.arenas.push({
        id: arena.id,
        file: `${arena.id}.msa`,
        description: arena.description,
        music_track: arena.music_track,
        is_custom: true,
      });
      shell.arenas.sort(byArena);
    }
    switchArena(arena.id);
  }
  if (skipped) {
    renderOverlayStatus(
      `(${skipped} .zfs archive${skipped === 1 ? "" : "s"} skipped: archives cannot be overlaid)`,
    );
  }
}

const DD_AUDIO_SELECTOR =
  "button, .dd-btn, .dd-pushbtn, .dd-key, .dd-item, .dd-car-item, .tg-part-row, .tg-part-item, .tg-tab-btn, .dd-room-row, .dd-table tbody tr, .dd-check-pill";
const DD_HOVER_THROTTLE_MS = 70;

function wireDynaDyneAudio() {
  const roots = new Set(
    [document.getElementById("dd-shell") || dom.ddOverlay || dom.ddConsole, dom.ddMatchResult].filter(Boolean),
  );
  let lastHoverAt = 0;

  for (const root of roots) {
    root.addEventListener(
      "pointerenter",
      (event) => {
        if (shell.musicMuted || !(event.target instanceof Element)) return;
        if (!event.target.matches(DD_AUDIO_SELECTOR) || event.target.matches(":disabled")) return;
        const now = performance.now();
        if (now - lastHoverAt < DD_HOVER_THROTTLE_MS) return;
        lastHoverAt = now;
        playWebAudioOneShot("btover.wav", 0.35);
      },
      true,
    );

    root.addEventListener("click", (event) => {
      if (shell.musicMuted || !(event.target instanceof Element)) return;
      const target = event.target.closest(DD_AUDIO_SELECTOR);
      if (!target || target.matches(":disabled")) return;
      ensureAudioCtx();
      playWebAudioOneShot("btclick.wav", 0.48);
    });
  }
}

const GAMEPAD_DEADZONE = 0.12;
const GAMEPAD_TRIGGER_DEADZONE = 0.05;
const gamepadState = {
  rafId: null,
  activeSent: false,
  prevSpecial: false,
  prevCycleWeapon: false,
};

function findConnectedGamepad() {
  if (typeof navigator === "undefined" || typeof navigator.getGamepads !== "function") return null;
  const pads = navigator.getGamepads();
  if (!pads) return null;
  for (const gp of pads) {
    if (gp && gp.connected) return gp;
  }
  return null;
}

function readTriggerValue(btn) {
  if (!btn) return 0;
  const val = typeof btn.value === "number" ? btn.value : btn.pressed ? 1 : 0;
  return val > GAMEPAD_TRIGGER_DEADZONE ? Math.min(1, val) : 0;
}

let lastGamepadRumbleMs = 0;

function triggerGamepadRumble(strong, weak, durationMs) {
  if (shell.gamepadRumble === false) return;
  const now = performance.now();
  if (now - lastGamepadRumbleMs < 85) return;
  const gp = findConnectedGamepad();
  const actuator = gp?.vibrationActuator;
  if (!actuator || typeof actuator.playEffect !== "function") return;
  lastGamepadRumbleMs = now;
  const s = Math.max(0, Math.min(1, Number(strong) || 0));
  const w = Math.max(0, Math.min(1, Number(weak) || 0));
  const ms = Math.max(30, Math.min(500, Math.round(Number(durationMs) || 80)));
  try {
    actuator.playEffect("dual-rumble", {
      startDelay: 0,
      duration: ms,
      weakMagnitude: w,
      strongMagnitude: s,
    }).catch?.(() => {});
  } catch {}
}

function clearGamepadInput() {
  if (gamepadState.activeSent) {
    shell.wasm?.set_gamepad_input?.(0, 0, 0, false, false, false, false);
    gamepadState.activeSent = false;
  }
  gamepadState.prevSpecial = false;
  gamepadState.prevCycleWeapon = false;
}

function triggerGamepadWeaponCycle() {
  if (typeof shell.wasm?.cycle_weapon === "function") {
    shell.wasm.cycle_weapon();
    return;
  }
  const target = dom.canvas || window;
  target.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab", code: "Tab", bubbles: true }));
  target.dispatchEvent(new KeyboardEvent("keyup", { key: "Tab", code: "Tab", bubbles: true }));
}

function pollGamepadFrame() {
  const gp = findConnectedGamepad();
  if (!gp) {
    gamepadState.rafId = null;
    clearGamepadInput();
    return;
  }
  gamepadState.rafId = requestAnimationFrame(pollGamepadFrame);

  const menuOpen =
    (dom.ddOverlay && !dom.ddOverlay.hidden) ||
    (dom.ddMatchResult && !dom.ddMatchResult.hidden) ||
    (dom.ingameChatBar && !dom.ingameChatBar.hidden);
  if (menuOpen || !shell.wasm) {
    clearGamepadInput();
    return;
  }

  const rawSteer = gp.axes?.[0] ?? 0;
  const absSteer = Math.abs(rawSteer);
  const steer =
    absSteer < GAMEPAD_DEADZONE
      ? 0
      : Math.sign(rawSteer) * Math.min(1, (absSteer - GAMEPAD_DEADZONE) / (1 - GAMEPAD_DEADZONE));

  const throttle = readTriggerValue(gp.buttons?.[7]);
  const brake = readTriggerValue(gp.buttons?.[6]);
  const handbrake = Boolean(gp.buttons?.[0]?.pressed);
  const fire = Boolean(gp.buttons?.[5]?.pressed || gp.buttons?.[2]?.pressed);
  const specialDown = Boolean(gp.buttons?.[4]?.pressed);
  const useSpecial = specialDown && !gamepadState.prevSpecial;
  gamepadState.prevSpecial = specialDown;

  const cycleDown = Boolean(gp.buttons?.[3]?.pressed);
  if (cycleDown && !gamepadState.prevCycleWeapon) {
    triggerGamepadWeaponCycle();
  }
  gamepadState.prevCycleWeapon = cycleDown;

  const anyActive = throttle > 0 || brake > 0 || steer !== 0 || handbrake || fire || useSpecial;
  const keepAnalog = !isTouchInputActive();
  if (anyActive || keepAnalog || gamepadState.activeSent) {
    shell.wasm.set_gamepad_input?.(throttle, brake, steer, handbrake, fire, useSpecial, keepAnalog);
    gamepadState.activeSent = anyActive || keepAnalog;
  }
}

// Wave 44B: Ergonomic Multi-Touch Mobile & Tablet Controls
const touchState = {
  mode: "auto",
  steer: 0,
  steerPointerId: null,
  steerAnchorX: null,
  holds: {
    throttle: new Set(),
    brake: new Set(),
    handbrake: new Set(),
    fire: new Set(),
    special: new Set(),
  },
  specialPulse: false,
  activeSent: false,
};

function isCoarseTouchDevice() {
  if (typeof window === "undefined") return false;
  return (
    window.matchMedia?.("(pointer: coarse)")?.matches ||
    (navigator.maxTouchPoints || 0) > 0
  );
}

function isTouchInputActive() {
  return (
    touchState.steer !== 0 ||
    touchState.holds.throttle.size > 0 ||
    touchState.holds.brake.size > 0 ||
    touchState.holds.handbrake.size > 0 ||
    touchState.holds.fire.size > 0 ||
    touchState.holds.special.size > 0
  );
}

function flushTouchInput(specialEdge = false) {
  if (!shell.wasm) return;
  const throttle = touchState.holds.throttle.size > 0 ? 1.0 : 0.0;
  const brake = touchState.holds.brake.size > 0 ? 1.0 : 0.0;
  const steer = touchState.steer;
  const handbrake = touchState.holds.handbrake.size > 0;
  const fire = touchState.holds.fire.size > 0;
  const useSpecial = specialEdge || touchState.specialPulse;
  touchState.specialPulse = false;
  const analogSteer = touchState.steerPointerId !== null || Math.abs(steer) > 0.01;
  const anyActive = throttle > 0 || brake > 0 || analogSteer || handbrake || fire || useSpecial;
  if (anyActive || touchState.activeSent) {
    shell.wasm.set_gamepad_input?.(throttle, brake, steer, handbrake, fire, useSpecial, analogSteer);
    touchState.activeSent = anyActive;
  }
}

function resetTouchControls() {
  touchState.steer = 0;
  touchState.steerPointerId = null;
  touchState.steerAnchorX = null;
  for (const set of Object.values(touchState.holds)) set.clear();
  touchState.specialPulse = false;
  const pad = document.getElementById("tc-steer-pad");
  const thumb = document.getElementById("tc-steer-thumb");
  const fill = document.getElementById("tc-steer-fill");
  if (pad) {
    pad.classList.remove("tc-active");
    delete pad.dataset.dir;
    pad.setAttribute("aria-valuenow", "0");
  }
  if (thumb) thumb.style.transform = "translateX(0px)";
  if (fill) {
    fill.style.width = "0px";
    fill.style.left = "50%";
  }
  document.querySelectorAll("#touch-controls .tc-pressed").forEach((el) => el.classList.remove("tc-pressed"));
  flushTouchInput(false);
}

function syncTouchControlsVisibility() {
  const root = document.getElementById("touch-controls");
  if (!root) return;
  const wantTouch =
    touchState.mode === "on" || (touchState.mode === "auto" && isCoarseTouchDevice());
  const overlayOpen =
    (dom.ddOverlay && !dom.ddOverlay.hidden) ||
    (dom.ddMatchResult && !dom.ddMatchResult.hidden) ||
    (dom.ingameChatBar && !dom.ingameChatBar.hidden);
  const show = wantTouch && !overlayOpen;
  root.hidden = !show;
  document.body.classList.toggle("touch-hud-active", show);
  if (!show) resetTouchControls();
}

function wireTouchControls() {
  const saved = localStorage.getItem("i82_touchMode");
  touchState.mode = saved === "on" || saved === "off" || saved === "auto" ? saved : "auto";
  const optSel = document.getElementById("opt-touch-mode");
  if (optSel) {
    optSel.value = touchState.mode;
    optSel.addEventListener("change", () => {
      touchState.mode = optSel.value;
      localStorage.setItem("i82_touchMode", touchState.mode);
      syncTouchControlsVisibility();
    });
  }

  // Tactile relative analog thumb-slider: touchdown anchors smooth center so steering never jerks
  const pad = document.getElementById("tc-steer-pad");
  const thumb = document.getElementById("tc-steer-thumb");
  const fill = document.getElementById("tc-steer-fill");
  const renderSteerVisual = (val, maxTravel) => {
    const px = val * maxTravel;
    if (thumb) thumb.style.transform = `translateX(${px.toFixed(1)}px)`;
    if (fill) {
      const w = Math.abs(px);
      fill.style.width = `${w.toFixed(1)}px`;
      fill.style.left = px >= 0 ? "50%" : `calc(50% - ${w.toFixed(1)}px)`;
    }
  };
  const updateSteerFromClientX = (clientX) => {
    if (!pad) return;
    const rect = pad.getBoundingClientRect();
    const half = Math.max(1, rect.width * 0.5);
    const maxTravel = Math.max(24, half - 34);
    const anchor = touchState.steerAnchorX ?? (rect.left + half);
    const dx = clientX - anchor;
    // Responsive ~62px thumb throw to full lock with gentle deadzone & smooth progressive curve
    const throwPx = Math.min(maxTravel, 64);
    const raw = Math.max(-1, Math.min(1, dx / throwPx));
    const dead = Math.abs(raw) < 0.05 ? 0 : (Math.sign(raw) * ((Math.abs(raw) - 0.05) / 0.95));
    // Blend linear + mild quadratic so small thumb slides give fine highway control while full slide turns sharply
    const curved = Math.sign(dead) * (0.55 * Math.abs(dead) + 0.45 * dead * dead);
    touchState.steer = curved;
    pad.classList.add("tc-active");
    if (curved < -0.05) pad.dataset.dir = "left";
    else if (curved > 0.05) pad.dataset.dir = "right";
    else delete pad.dataset.dir;
    pad.setAttribute("aria-valuenow", curved.toFixed(2));
    renderSteerVisual(dead, maxTravel);
    flushTouchInput(false);
  };
  if (pad) {
    pad.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      e.stopPropagation();
      touchState.steerPointerId = e.pointerId;
      // Anchor at thumb landing point (clamped near center if touching extreme outer corners)
      const rect = pad.getBoundingClientRect();
      const center = rect.left + rect.width * 0.5;
      const maxAnchorOffset = rect.width * 0.22;
      touchState.steerAnchorX = Math.max(center - maxAnchorOffset, Math.min(center + maxAnchorOffset, e.clientX));
      pad.setPointerCapture?.(e.pointerId);
      updateSteerFromClientX(e.clientX);
    });
    pad.addEventListener("pointermove", (e) => {
      if (e.pointerId !== touchState.steerPointerId) return;
      e.preventDefault();
      updateSteerFromClientX(e.clientX);
    });
    const releaseSteer = (e) => {
      if (e.pointerId !== touchState.steerPointerId) return;
      touchState.steerPointerId = null;
      touchState.steerAnchorX = null;
      touchState.steer = 0;
      pad.classList.remove("tc-active");
      delete pad.dataset.dir;
      pad.setAttribute("aria-valuenow", "0");
      renderSteerVisual(0, 1);
      flushTouchInput(false);
    };
    pad.addEventListener("pointerup", releaseSteer);
    pad.addEventListener("pointercancel", releaseSteer);
    pad.addEventListener("lostpointercapture", releaseSteer);
  }

  // Multi-touch hold buttons (Gas, Brake/Rev, Drift/Sprint, Fire, Special)
  document.querySelectorAll("[data-tc-hold]").forEach((btn) => {
    const key = btn.dataset.tcHold;
    const set = touchState.holds[key];
    if (!set) return;
    btn.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      e.stopPropagation();
      btn.setPointerCapture?.(e.pointerId);
      const wasEmpty = set.size === 0;
      set.add(e.pointerId);
      btn.classList.add("tc-pressed");
      flushTouchInput(key === "special" && wasEmpty);
    });
    const release = (e) => {
      if (!set.has(e.pointerId)) return;
      set.delete(e.pointerId);
      if (set.size === 0) btn.classList.remove("tc-pressed");
      flushTouchInput(false);
    };
    btn.addEventListener("pointerup", release);
    btn.addEventListener("pointercancel", release);
    btn.addEventListener("lostpointercapture", release);
  });

  // One-shot action buttons (Cam, Target, Car/Foot, Lights, Map, Scores, Respawn, Wpn, Spc, Horn, Menu)
  document.querySelectorAll("[data-tc-action]").forEach((btn) => {
    const action = btn.dataset.tcAction;
    btn.addEventListener("pointerdown", (e) => {
      e.preventDefault();
      e.stopPropagation();
      btn.classList.add("tc-pressed");
      window.setTimeout(() => btn.classList.remove("tc-pressed"), 120);
      if (action === "open_menu") {
        showDynaDyne("main");
      } else if (action === "toggle_mirror") {
        const next = !shell.rearViewMirror;
        shell.rearViewMirror = next;
        try { localStorage.setItem("i82_rear_view_mirror_v2", next ? "1" : "0"); } catch {}
        const chk = document.getElementById("opt-rear-view-mirror");
        if (chk) chk.checked = next;
        shell.wasm?.set_rear_view_mirror?.(next);
      } else if (action) {
        shell.wasm?.trigger_action?.(action);
      }
    });
  });

  // Clear stuck touches if tab loses focus or device rotates
  window.addEventListener("blur", resetTouchControls);
  window.addEventListener("orientationchange", () => {
    resetTouchControls();
    window.setTimeout(syncTouchControlsVisibility, 120);
  });
  window.matchMedia?.("(pointer: coarse)")?.addEventListener?.("change", syncTouchControlsVisibility);
  syncTouchControlsVisibility();
}

function startGamepadPoller() {
  if (gamepadState.rafId !== null) return;
  if (!findConnectedGamepad()) return;
  gamepadState.rafId = requestAnimationFrame(pollGamepadFrame);
}

function wireGamepadPoller() {
  window.addEventListener("gamepadconnected", () => startGamepadPoller());
  window.addEventListener("gamepaddisconnected", () => {
    if (!findConnectedGamepad()) {
      if (gamepadState.rafId !== null) {
        cancelAnimationFrame(gamepadState.rafId);
        gamepadState.rafId = null;
      }
      clearGamepadInput();
    }
  });
  startGamepadPoller();
}

function wireUi() {
  wireDynaDyneAudio();
  wireGamepadPoller();
  wireTouchControls();
  dom.barToggle.addEventListener("click", () => {
    const collapsed = document.body.classList.toggle("bar-collapsed");
    dom.barToggle.setAttribute("aria-expanded", String(!collapsed));
  });
  dom.legendToggle.addEventListener("click", () => {
    dom.legend.hidden = !dom.legend.hidden;
    dom.legendToggle.setAttribute("aria-expanded", String(!dom.legend.hidden));
  });
  dom.arenaSelect.addEventListener("change", () => {
    const id = dom.arenaSelect.value;
    if (!shell.wasm && dom.ddOverlay && !dom.ddOverlay.hidden) {
      renderArenaSelect(id);
      if (dom.ddQuickArena) dom.ddQuickArena.value = id;
      return;
    }
    switchArena(id);
  });
  dom.modeSelect.addEventListener("change", () => {
    const mode = dom.modeSelect.value;
    shell.wasm?.set_game_mode(mode);
    syncTopBarMissionControls(currentArenaId());
    dom.canvas.focus();
    sendMpMatch(currentArenaId(), mode);
  });
  dom.menuToggle.addEventListener("click", () => {
    if (dom.ddOverlay.hidden) {
      showDynaDyne(shell.activeFlow === "training" ? "training" : shell.activeFlow === "trip" ? "trip" : "main");
    } else {
      hideDynaDyne();
    }
  });
  if (dom.ddMpName) dom.ddMpName.value = shell.mpName;
  dom.creditsToggle?.addEventListener("click", () => {
    creditsState.paused = !creditsState.paused;
    if (dom.creditsToggle) {
      dom.creditsToggle.textContent = creditsState.paused ? "Resume Scroll" : "Pause Scroll";
    }
  });
  dom.creditsTop?.addEventListener("click", () => {
    creditsState.scrollY = 0;
    if (dom.creditsScroll) dom.creditsScroll.scrollTop = 0;
  });
  // Retail i82.ldl importpaintjobwindow: direct .TGA file picker inside Repaint Shop
  const rpImportBtn = document.getElementById("rp-key-import");
  const rpImportInput = document.getElementById("rp-import-tga");
  rpImportBtn?.addEventListener("click", () => rpImportInput?.click());
  rpImportInput?.addEventListener("change", async () => {
    const file = rpImportInput.files?.[0];
    rpImportInput.value = "";
    if (!file || !/\.tga$/i.test(file.name)) return;
    const key = file.name.toLowerCase();
    const bytes = new Uint8Array(await file.arrayBuffer());
    addOverlayFile(key, bytes);
    if (shell.mpWs?.readyState === WebSocket.OPEN && shell.hosted) {
      const headers = shell.mpModToken ? { "X-I82-Mod-Token": shell.mpModToken } : {};
      fetch(`${assetBaseUrl()}/api/rooms/${encodeURIComponent(shell.mpRoom)}/mods/${encodeURIComponent(key)}`, {
        method: "POST",
        headers,
        body: bytes,
      }).catch(() => {});
    }
    if (shell.tetris) {
      shell.tetris.state.paint = key;
      shell.tetris.renderRepaintScreen();
      shell.tetris.renderCashBox();
      const car = shell.tetris.currentVehicle?.();
      if (car) shell.tetris.onStateChange?.(car, shell.tetris.state);
    }
  });

  document.querySelectorAll("[data-dd-nav]").forEach((btn) => {
    btn.addEventListener("click", () => showDynaDyne(btn.dataset.ddNav));
  });
  document.querySelectorAll("[data-dd-action]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const act = btn.dataset.ddAction;
      if (act === "resume") {
        if (!shell.wasm) {
          const a = dom.arenaSelect?.value || dom.ddQuickArena?.value || currentArenaId();
          if (!(await ensureClientStarted({ arena: a }))) return;
          if (shell.tetris && shell.wasm?.apply_custom_vdf) {
            shell.mpUsingCustomVdf = true;
            shell.mpPendingClearCustomVdf = false;
            shell.wasm.apply_custom_vdf(shell.tetris.buildVdfText());
          }
          startArenaMusic(currentArenaId());
        }
        hideDynaDyne();
      } else if (act === "toggle-audio") setMuted(!shell.musicMuted);
      else if (act === "play-poetry") playTaurusPoetry();
      else if (act === "pick-folder") pickLocalFolder();
      else if (act === "launch-lost") {
        await launchLostFeaturesMod();
      } else if (act === "open-lost-bike-garage") {
        localStorage.setItem("i82_lost_unlock", "1");
        window.__i82SyncLostRides?.();
        ensureLostBikeOverlayVdf();
        if (shell.tetris) {
          shell.tetris.setLostUnlocked(true);
          shell.tetris.loadVehicle("lostbike.vdf", "Cut Bike Prototype");
        }
        showDynaDyne("garage");
      } else if (act === "launch-quick") {
        shell.activeFlow = null;
        shell.lostFeaturesActive = false;
        const a = dom.ddQuickArena?.value || currentArenaId();
        const rawMode = dom.ddQuickMode?.value;
        const m = rawMode === "team_killfest" ? "killfest" : rawMode;
        const teamCount = rawMode === "team_killfest" ? 2 : 0;
        const bots = Math.max(0, Math.min(7, Number(dom.ddQuickBots?.value ?? 3)));
        const skill = Math.max(0, Math.min(2, Number(dom.ddQuickSkill?.value ?? 1)));
        const wasStarted = Boolean(shell.wasm);
        if (!(await ensureClientStarted({ arena: a }))) return;
        shell.lostFeaturesActive = false;
        shell.wasm?.set_lost_features_mode?.(false);
        shell.wasm?.set_bail_out_dive?.(false);
        if (m && dom.modeSelect) {
          dom.modeSelect.value = m;
          shell.wasm?.set_game_mode(m);
        }
        shell.wasm?.set_team_count?.(teamCount);
        shell.wasm?.set_condition_limit?.(Number(shell.quickConditionLimit) || 0);
        if (Array.isArray(shell.customAiRoster) && shell.customAiRoster.length > 0 && shell.wasm?.set_custom_ai_roster_json) {
          shell.wasm.set_custom_ai_roster_json(JSON.stringify(shell.customAiRoster));
        } else {
          shell.wasm?.set_solo_ai_config?.(bots, skill);
        }
        if (wasStarted && a && a !== currentArenaId()) await switchArena(a);
        else startArenaMusic(a || currentArenaId());
        syncTopBarMissionControls(a || currentArenaId());
        if (shell.tetris && shell.wasm?.apply_custom_vdf) {
          shell.mpUsingCustomVdf = true;
          shell.mpPendingClearCustomVdf = false;
          shell.wasm.apply_custom_vdf(shell.tetris.buildVdfText());
        }
        hideDynaDyne();
      }
    });
  });
  dom.ddQuickArena?.addEventListener("change", () => {
    shell.quickConditionLimit = 0;
    renderInstantActionPresets();
  });
  dom.ddQuickMode?.addEventListener("change", () => {
    shell.quickConditionLimit = 0;
    renderInstantActionPresets();
  });
  initCustomAiRosterUi();
  initTripAndTrainingHandlers();
  dom.ddMpRefresh?.addEventListener("click", refreshLobbyRooms);
  const updateHostSlots = () => limitBotOptions(dom.ddHostAiBots, Number(dom.hostMaxPlayers?.value || 8) - 1);
  dom.hostMaxPlayers?.addEventListener("change", updateHostSlots);
  updateHostSlots();
  const editRoomBots = () => {
    sendMpMatch(currentArenaId(), dom.modeSelect.value, Number(dom.ddMpAiBots.value), Number(dom.ddMpAiDiff.value));
  };
  dom.ddMpAiBots?.addEventListener("change", editRoomBots);
  dom.ddMpAiDiff?.addEventListener("change", editRoomBots);
  dom.ddMpReady?.addEventListener("click", () => {
    if (shell.mpWs?.readyState !== WebSocket.OPEN) return;
    shell.mpReady = !shell.mpReady;
    shell.mpWs.send(JSON.stringify({ type: "set_ready", ready: shell.mpReady }));
    renderMpRoster();
  });
  dom.ddMpLaunch?.addEventListener("click", () => {
    if (shell.mpWs?.readyState !== WebSocket.OPEN) return;
    if (shell.mpPeerId == null || shell.mpPeerId !== shell.mpHostPeerId) {
      if (dom.ddMpErr) dom.ddMpErr.textContent = "Only the room host can launch the match.";
      return;
    }
    if (dom.ddMpErr) dom.ddMpErr.textContent = "";
    shell.mpWs.send(JSON.stringify({ type: "launch_match" }));
  });
  dom.ddMpLeave?.addEventListener("click", () => {
    leaveMultiplayer();
    refreshLobbyRooms();
  });
  dom.ddMpJoinGo?.addEventListener("click", async () => {
    const selected = shell.mpRoomsList.find((r) => r.room === shell.mpSelectedRoomId) || shell.mpRoomsList[0];
    if (!selected) {
      if (dom.ddMpErr) dom.ddMpErr.textContent = "Pick a game or click Create Game.";
      return;
    }
    if (dom.ddMpJoinGo.disabled) return;
    dom.ddMpJoinGo.disabled = true;
    try {
      await toggleMultiplayer({
        room: selected.room,
        roomName: selected.name,
        arena: selected.arena,
        mode: selected.mode,
        password: dom.ddMpJoinPw?.value || "",
        name: dom.ddMpName?.value || shell.mpName,
      });
      if (shell.tetris && shell.wasm?.apply_custom_vdf) {
        shell.mpUsingCustomVdf = true;
        shell.mpPendingClearCustomVdf = false;
        shell.wasm.apply_custom_vdf(shell.tetris.buildVdfText());
      }
      if (shell.mpWs && shell.wasm) hideDynaDyne();
    } finally {
      dom.ddMpJoinGo.disabled = false;
    }
  });
  dom.hostLaunchBtn?.addEventListener("click", async () => {
    const gname = (dom.hostName?.value || "").trim();
    if (!gname) {
      if (dom.hostErr) dom.hostErr.textContent = "Your game setup has no name. Please give this setup a name.";
      return;
    }
    const callsign = (dom.hostCallsign?.value || dom.ddMpName?.value || shell.mpName).trim() || shell.mpName;
    if (dom.ddMpName) dom.ddMpName.value = callsign;
    const arena = dom.ddMpArena?.value || currentArenaId();
    const rawHostMode = dom.ddMpMode?.value || dom.modeSelect?.value || "ctt";
    const mode = rawHostMode.startsWith("team_killfest_") ? "killfest" : rawHostMode;
    const teamCount = rawHostMode === "team_killfest_4" ? 4 : rawHostMode === "team_killfest_2" ? 2 : 0;
    const password = dom.hostPassword?.value || "";
    const description = (dom.hostDesc?.value || "").trim();
    const rawMaxPlayers = Number(dom.hostMaxPlayers?.value ?? 8);
    if (!Number.isFinite(rawMaxPlayers) || rawMaxPlayers < 2 || rawMaxPlayers > 8) {
      if (dom.hostErr) {
        dom.hostErr.textContent =
          "Your game setup must allow at least 2 players, and no more than 8. Please adjust this setup's maximum players setting.";
      }
      return;
    }
    const maxPlayers = Math.round(rawMaxPlayers);
    const timeLimitMin = Number(dom.hostTimeLimit?.value || 0);
    if (timeLimitMin < 0 || timeLimitMin > 999) {
      if (dom.hostErr) {
        dom.hostErr.textContent =
          "This setup's time limit is not between 1 and 999 minutes. Please adjust the time limit.";
      }
      return;
    }
    const conditionLimit = Math.min(999, Math.max(0, Number(dom.hostConditionLimit?.value || 0)));
    const potatoTimerSec = Number(dom.hostPotatoTimer?.value || 60);
    if (mode === "potato" && (potatoTimerSec < 15 || potatoTimerSec > 300)) {
      if (dom.hostErr) {
        dom.hostErr.textContent =
          "The Hot Potato time limit must be between 15 and 300 seconds. Please adjust the limit.";
      }
      return;
    }
    const maxValue = Number(dom.hostMaxValue?.value || 0);
    if (maxValue > 0 && (maxValue < 4000 || maxValue > 80000)) {
      if (dom.hostErr) {
        dom.hostErr.textContent =
          "This setup's max $ value is not between $4,000 and $80,000. Please adjust the max $ value.";
      }
      return;
    }
    const rawMaxWeight = (dom.hostMaxWeight?.value || "any").trim().toLowerCase();
    const maxWeightClass = rawMaxWeight === "any" ? "" : rawMaxWeight;
    const restrictFlags = [];
    if (dom.hostNoWeapons?.checked) restrictFlags.push("no_weapons");
    if (dom.hostNoSpecials?.checked) restrictFlags.push("no_specials");
    if (dom.hostNoArmor?.checked) restrictFlags.push("no_armor");
    if (dom.hostNoShields?.checked) restrictFlags.push("no_shields");
    if (dom.hostNoSlug?.checked) restrictFlags.push("no_slug");
    if (dom.hostNoFlameMortar?.checked) restrictFlags.push("no_flame_mortar");
    if (dom.hostNoLasers?.checked) restrictFlags.push("no_lasers");
    if (dom.hostNoMissiles?.checked) restrictFlags.push("no_missiles");
    if (dom.hostNoBumpers?.checked) restrictFlags.push("no_bumpers");
    if (dom.hostNoDroppers?.checked) restrictFlags.push("no_droppers");
    if (dom.hostErr) dom.hostErr.textContent = "";

    try {
      const res = await fetch(`${assetBaseUrl()}/api/rooms`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          name: gname,
          description,
          password,
          arena,
          mode,
          max_players: maxPlayers,
          ai_bots: Math.min(maxPlayers - 1, Number(dom.ddHostAiBots?.value || 0)),
          ai_difficulty: Number(dom.ddHostAiDiff?.value ?? 1),
          time_limit_min: timeLimitMin,
          condition_limit: conditionLimit,
          team_count: teamCount,
          potato_timer_sec: potatoTimerSec,
          max_value: maxValue,
          max_weight_class: maxWeightClass,
          restrict_flags: restrictFlags,
          auto_respawn: Boolean(dom.hostAutoRespawn?.checked),
          sync_launch: Boolean(document.getElementById("host-sync-launch")?.checked),
          custom_bots: Array.isArray(shell.hostCustomAiRoster) ? shell.hostCustomAiRoster : [],
          host: callsign,
        }),
      });
      if (!res.ok) {
        if (dom.hostErr) dom.hostErr.textContent = await res.text();
        return;
      }
      const created = await res.json();
      if (shell.mpWs) leaveMultiplayer();
      shell.mpSelectedRoomId = created.room;
      const createdRules = {
        max_value: Number(created.max_value) || 0,
        max_weight_class: String(created.max_weight_class || ""),
        restrict_flags: Array.isArray(created.restrict_flags) ? created.restrict_flags : [],
      };
      shell.mpRoomRules = createdRules;
      shell.tetris?.setRoomRules?.(createdRules);
      if (dom.modeSelect) {
        dom.modeSelect.value = mode;
        shell.wasm?.set_game_mode(mode);
      }
      if (arena !== currentArenaId()) switchArena(arena);
      await toggleMultiplayer({
        room: created.room,
        roomName: created.name,
        description,
        password,
        maxPlayers,
        arena,
        mode,
        name: callsign,
      });
      if (shell.tetris && shell.wasm?.apply_custom_vdf) {
        shell.mpUsingCustomVdf = true;
        shell.mpPendingClearCustomVdf = false;
        shell.wasm.apply_custom_vdf(shell.tetris.buildVdfText());
      }
      if (shell.mpWs && shell.wasm) hideDynaDyne();
    } catch (e) {
      if (dom.hostErr) dom.hostErr.textContent = String(e);
    }
  });
  const buildChatPacket = (raw, forceTeam = false) => {
    const whisperMatch = raw.match(/^\/(?:w|whisper)\s+(\S+)\s+([\s\S]+)$/i);
    if (whisperMatch) {
      return {
        type: "chat",
        channel: "whisper",
        target_name: whisperMatch[1].trim(),
        text: whisperMatch[2].trim(),
      };
    }
    const isTeam = forceTeam || /^\/t\s+/i.test(raw);
    const text = /^\/t\s+/i.test(raw) ? raw.replace(/^\/t\s+/i, "") : raw;
    return { type: "chat", text, channel: isTeam ? "team" : "all" };
  };
  const sendChat = () => {
    const raw = dom.ddChatInput?.value.trim();
    if (!raw) return;
    dom.ddChatInput.value = "";
    if (shell.mpWs?.readyState === WebSocket.OPEN) {
      const pkt = buildChatPacket(raw, false);
      if (pkt.text) shell.mpWs.send(JSON.stringify(pkt));
    } else {
      appendLobbyChat("System", "Connect to a room first to chat.");
    }
  };
  dom.ddChatSend?.addEventListener("click", sendChat);
  dom.ddChatInput?.addEventListener("keydown", (e) => {
    if (e.key === "Enter") sendChat();
  });
  // U1: Wire retail Options SFX / Music / Speech volume sliders + sopled00..10.rim LED bar meters
  const bindVolSlider = (id, lblId, key, defaultPct, onUpdate) => {
    const el = document.getElementById(id);
    const lbl = document.getElementById(lblId);
    const led = document.getElementById(`${id}-led`);
    const rawSaved = localStorage.getItem(`i82_${key}`);
    const saved = rawSaved !== null && rawSaved.trim() !== "" ? Number(rawSaved) : NaN;
    const initPct = Number.isFinite(saved) && saved >= 0 && saved <= 100 ? saved : defaultPct;
    const setLed = (pct) => {
      if (!led) return;
      if (!shell.hosted && !shell.local) {
        led.style.display = "none";
        return;
      }
      led.style.display = "";
      const idx = String(Math.round(pct / 10)).padStart(2, "0");
      led.src = uiAssetUrl(`sopled${idx}.rim`);
    };
    shell[key] = initPct / 100;
    if (el) el.value = String(initPct);
    if (lbl) lbl.textContent = `${initPct}%`;
    setLed(initPct);
    el?.addEventListener("input", () => {
      const pct = Math.max(0, Math.min(100, Number(el.value) || 0));
      shell[key] = pct / 100;
      localStorage.setItem(`i82_${key}`, String(pct));
      if (lbl) lbl.textContent = `${pct}%`;
      setLed(pct);
      onUpdate?.(shell[key]);
    });
  };
  bindVolSlider("opt-vol-sfx", "opt-vol-sfx-lbl", "volSfx", 100);
  bindVolSlider("opt-vol-music", "opt-vol-music-lbl", "volMusic", 50, (v) => {
    const clamped = Math.max(0, Math.min(1, v));
    if (shell.musicAudio) shell.musicAudio.volume = clamped;
    if (creditsState.audio) creditsState.audio.volume = clamped;
  });
  bindVolSlider("opt-vol-vo", "opt-vol-vo-lbl", "volVo", 85, (v) => {
    if (shell.voAudio) shell.voAudio.volume = Math.max(0, Math.min(1, v));
    if (shell.poetryAudio) shell.poetryAudio.volume = Math.max(0, Math.min(1, v));
  });

  const difficultySel = document.getElementById("opt-difficulty");
  const savedDiffRaw = localStorage.getItem("i82_difficulty");
  const savedDiff = savedDiffRaw === null ? 1 : Math.max(0, Math.min(2, Number(savedDiffRaw) || 0));
  shell.difficultyLevel = savedDiff;
  const applyDifficulty = (level) => {
    const clamped = Math.max(0, Math.min(2, Number(level) || 0));
    shell.difficultyLevel = clamped;
    localStorage.setItem("i82_difficulty", String(clamped));
    if (difficultySel && difficultySel.value !== String(clamped)) difficultySel.value = String(clamped);
    if (dom.ddQuickSkill && dom.ddQuickSkill.value !== String(clamped)) dom.ddQuickSkill.value = String(clamped);
    shell.wasm?.set_difficulty_level?.(clamped);
  };
  if (difficultySel) {
    difficultySel.value = String(savedDiff);
    difficultySel.addEventListener("change", () => applyDifficulty(difficultySel.value));
  }
  if (dom.ddQuickSkill) {
    dom.ddQuickSkill.value = String(savedDiff);
    dom.ddQuickSkill.addEventListener("change", () => applyDifficulty(dom.ddQuickSkill.value));
  }

  // Wave 48B / Wave 116B: Optional Enhanced Graphics v4 (Classic 1999 1:1 default vs Enhanced v4)
  // Enhanced v5 layers in the bit order of Rust's RealismOptions. Append only.
  const GFX_V5 = ["pbr", "parallax", "flake", "wet", "haze", "lights", "grade"];
  const gfxV5Flags = (value) => Object.fromEntries(GFX_V5.map((k) => [k, value]));
  const gfxV5Toggles = GFX_V5.map((k) => [document.getElementById(`opt-gfx-${k}`), k]);
  const gfxPreset = document.getElementById("opt-gfx-preset");
  const gfxUpscale = document.getElementById("opt-gfx-upscale");
  const gfxAniso = document.getElementById("opt-gfx-aniso");
  const gfxLighting = document.getElementById("opt-gfx-lighting");
  const gfxRtBake = document.getElementById("opt-gfx-rtbake");
  const gfxSubdiv = document.getElementById("opt-gfx-subdiv");
  const gfxExtFog = document.getElementById("opt-gfx-extfog");
  const particleDetailSel = document.getElementById("opt-particle-detail");
  const readGfxFlag = (k, def) => {
    const v = localStorage.getItem(k);
    return v === null ? def : v === "1";
  };
  const savedParticle = Number(localStorage.getItem("i82_particle_detail"));
  shell.particleDetail = Number.isFinite(savedParticle) && localStorage.getItem("i82_particle_detail") !== null
    ? Math.max(0, Math.min(1, savedParticle))
    : 1.0;
  if (particleDetailSel) {
    particleDetailSel.value = String(shell.particleDetail);
    particleDetailSel.addEventListener("change", () => {
      const val = Math.max(0, Math.min(1, Number(particleDetailSel.value)));
      shell.particleDetail = Number.isFinite(val) ? val : 1.0;
      localStorage.setItem("i82_particle_detail", String(shell.particleDetail));
      shell.wasm?.set_particle_detail?.(shell.particleDetail);
    });
  }
  const mirrorToggle = document.getElementById("opt-rear-view-mirror");
  shell.rearViewMirror = readGfxFlag("i82_rear_view_mirror_v2", false);
  mirrorToggle.checked = shell.rearViewMirror;
  const setRearViewMirror = (enabled) => {
    shell.rearViewMirror = enabled;
    mirrorToggle.checked = enabled;
    localStorage.setItem("i82_rear_view_mirror_v2", enabled ? "1" : "0");
    shell.wasm?.set_rear_view_mirror?.(enabled);
  };
  mirrorToggle.addEventListener("change", () => setRearViewMirror(mirrorToggle.checked));

  const autoRespawnToggle = document.getElementById("opt-auto-respawn");
  shell.autoRespawn = readGfxFlag("i82_auto_respawn", false);
  if (autoRespawnToggle) {
    autoRespawnToggle.checked = shell.autoRespawn;
    autoRespawnToggle.addEventListener("change", () => {
      shell.autoRespawn = autoRespawnToggle.checked;
      localStorage.setItem("i82_auto_respawn", shell.autoRespawn ? "1" : "0");
      shell.wasm?.set_auto_respawn?.(shell.autoRespawn);
    });
  }

  const subToggle = document.getElementById("opt-subtitles");
  shell.subtitlesEnabled = readGfxFlag("i82_subtitles", true);
  if (subToggle) {
    subToggle.checked = shell.subtitlesEnabled;
    subToggle.addEventListener("change", () => {
      shell.subtitlesEnabled = subToggle.checked;
      localStorage.setItem("i82_subtitles", shell.subtitlesEnabled ? "1" : "0");
      if (!shell.subtitlesEnabled) clearVoSubtitle();
    });
  }

  const lensFlareToggle = document.getElementById("opt-lens-flares");
  shell.lensFlares = readGfxFlag("i82_lens_flares", true);
  if (lensFlareToggle) {
    lensFlareToggle.checked = shell.lensFlares;
    lensFlareToggle.addEventListener("change", () => {
      shell.lensFlares = lensFlareToggle.checked;
      localStorage.setItem("i82_lens_flares", shell.lensFlares ? "1" : "0");
      shell.wasm?.set_lens_flares?.(shell.lensFlares);
    });
  }

  const carShineToggle = document.getElementById("opt-car-shine");
  shell.carShine = readGfxFlag("i82_car_shine", true);
  if (carShineToggle) {
    carShineToggle.checked = shell.carShine;
    carShineToggle.addEventListener("change", () => {
      shell.carShine = carShineToggle.checked;
      localStorage.setItem("i82_car_shine", shell.carShine ? "1" : "0");
      shell.wasm?.set_car_shine?.(shell.carShine);
    });
  }

  const waterReflToggle = document.getElementById("opt-water-reflections");
  shell.waterReflections = readGfxFlag("i82_water_reflections", true);
  if (waterReflToggle) {
    waterReflToggle.checked = shell.waterReflections;
    waterReflToggle.addEventListener("change", () => {
      shell.waterReflections = waterReflToggle.checked;
      localStorage.setItem("i82_water_reflections", shell.waterReflections ? "1" : "0");
      shell.wasm?.set_water_reflections?.(shell.waterReflections);
    });
  }

  const hudHelpersToggle = document.getElementById("opt-hud-helpers");
  shell.hudHelpers = readGfxFlag("i82_hud_helpers", false);
  if (hudHelpersToggle) {
    hudHelpersToggle.checked = shell.hudHelpers;
    hudHelpersToggle.addEventListener("change", () => {
      shell.hudHelpers = hudHelpersToggle.checked;
      localStorage.setItem("i82_hud_helpers", shell.hudHelpers ? "1" : "0");
      shell.wasm?.set_hud_helpers?.(shell.hudHelpers);
    });
  }

  const gamepadRumbleToggle = document.getElementById("opt-gamepad-rumble");
  shell.gamepadRumble = readGfxFlag("i82_gamepad_rumble", true);
  if (gamepadRumbleToggle) {
    gamepadRumbleToggle.checked = shell.gamepadRumble;
    gamepadRumbleToggle.addEventListener("change", () => {
      shell.gamepadRumble = gamepadRumbleToggle.checked;
      localStorage.setItem("i82_gamepad_rumble", shell.gamepadRumble ? "1" : "0");
    });
  }

  shell.gfxOpts = {
    upscale: readGfxFlag("i82_gfx_upscale", false),
    aniso: readGfxFlag("i82_gfx_aniso", false),
    lighting: readGfxFlag("i82_gfx_lighting", false),
    rtBake: readGfxFlag("i82_gfx_rtbake", false),
    subdiv: readGfxFlag("i82_gfx_subdiv", false),
    // Retail R7: Classic 1999 (1:1 Default) uses authentic 1999 fog/clip distance (extFog=false).
    extFog: readGfxFlag("i82_gfx_extfog", false),
    ...Object.fromEntries(GFX_V5.map((k) => [k, readGfxFlag(`i82_gfx_${k}`, false)])),
  };
  const syncGfxUiFromState = () => {
    const g = shell.gfxOpts;
    if (gfxUpscale) gfxUpscale.checked = g.upscale;
    if (gfxAniso) gfxAniso.checked = g.aniso;
    if (gfxLighting) gfxLighting.checked = g.lighting;
    if (gfxRtBake) gfxRtBake.checked = g.rtBake;
    if (gfxSubdiv) gfxSubdiv.checked = g.subdiv;
    if (gfxExtFog) gfxExtFog.checked = g.extFog;
    for (const [el, k] of gfxV5Toggles) if (el) el.checked = g[k];
    if (gfxPreset) {
      const v5Count = GFX_V5.filter((k) => g[k]).length;
      const v4All = g.upscale && g.aniso && g.lighting && g.rtBake && g.subdiv && g.extFog;
      if (!g.upscale && !g.aniso && !g.lighting && !g.rtBake && !g.subdiv && !g.extFog && v5Count === 0) {
        gfxPreset.value = "classic";
      } else if (v4All && v5Count === 0) {
        gfxPreset.value = "enhanced";
      } else if (v4All && v5Count === GFX_V5.length) {
        gfxPreset.value = "photoreal";
      } else {
        gfxPreset.value = "custom";
      }
    }
  };
  const saveGfxOpts = () => {
    const g = shell.gfxOpts;
    localStorage.setItem("i82_gfx_upscale", g.upscale ? "1" : "0");
    localStorage.setItem("i82_gfx_aniso", g.aniso ? "1" : "0");
    localStorage.setItem("i82_gfx_lighting", g.lighting ? "1" : "0");
    localStorage.setItem("i82_gfx_rtbake", g.rtBake ? "1" : "0");
    localStorage.setItem("i82_gfx_subdiv", g.subdiv ? "1" : "0");
    localStorage.setItem("i82_gfx_extfog", g.extFog ? "1" : "0");
    for (const k of GFX_V5) localStorage.setItem(`i82_gfx_${k}`, g[k] ? "1" : "0");
    shell.gfxOptsDirty = true;
  };
  const pushGfxOpts = () => {
    saveGfxOpts();
    shell.gfxOptsDirty = false;
    const g = shell.gfxOpts;
    const realism = GFX_V5.reduce((bits, k, i) => bits | (g[k] ? 1 << i : 0), 0);
    shell.wasm?.set_graphics_options?.(g.upscale, g.aniso, g.lighting, g.extFog, g.rtBake, g.subdiv, false, realism);
    shell.wasm?.set_particle_detail?.(shell.particleDetail ?? 1.0);
    shell.wasm?.set_difficulty_level?.(shell.difficultyLevel ?? 1);
    shell.wasm?.set_auto_respawn?.(Boolean(shell.autoRespawn));
  };
  shell.pushGfxOpts = pushGfxOpts;
  syncGfxUiFromState();
  gfxPreset?.addEventListener("change", () => {
    if (gfxPreset.value === "classic") {
      shell.gfxOpts = { upscale: false, aniso: false, lighting: false, rtBake: false, subdiv: false, extFog: false, ...gfxV5Flags(false) };
    } else if (gfxPreset.value === "enhanced" || gfxPreset.value === "photoreal") {
      const v5 = gfxV5Flags(gfxPreset.value === "photoreal");
      shell.gfxOpts = { upscale: true, aniso: true, lighting: true, rtBake: true, subdiv: true, extFog: true, ...v5 };
    }
    syncGfxUiFromState();
    saveGfxOpts();
  });
  for (const [el, field] of [
    [gfxUpscale, "upscale"],
    [gfxAniso, "aniso"],
    [gfxLighting, "lighting"],
    [gfxRtBake, "rtBake"],
    [gfxSubdiv, "subdiv"],
    [gfxExtFog, "extFog"],
    ...gfxV5Toggles,
  ]) {
    el?.addEventListener("change", () => {
      shell.gfxOpts[field] = Boolean(el.checked);
      syncGfxUiFromState();
      saveGfxOpts();
    });
  }

    let ingameChatTeamOnly = false;
  let ingameChatWhisperTarget = null;
  const cycleIngameChatRecipient = () => {
    const peers = Array.from(shell.mpPeers?.values?.() || []).filter((p) => p && p.peer_id !== shell.mpPeerId);
    if (!ingameChatTeamOnly && !ingameChatWhisperTarget) {
      ingameChatTeamOnly = true;
      ingameChatWhisperTarget = null;
    } else if (ingameChatTeamOnly) {
      ingameChatTeamOnly = false;
      ingameChatWhisperTarget = peers.length ? { id: peers[0].peer_id, name: peers[0].name } : null;
    } else {
      const idx = peers.findIndex((p) => p.peer_id === ingameChatWhisperTarget?.id);
      if (idx >= 0 && idx + 1 < peers.length) {
        ingameChatWhisperTarget = { id: peers[idx + 1].peer_id, name: peers[idx + 1].name };
      } else {
        ingameChatWhisperTarget = null;
      }
    }
    syncIngameChatPrompt();
  };
  const syncIngameChatPrompt = () => {
    if (!dom.ingameChatPrompt) return;
    const raw = dom.ingameChatInput?.value || "";
    if (ingameChatWhisperTarget && !/^\/t(\s|$)/i.test(raw)) {
      dom.ingameChatPrompt.textContent = `To:${ingameChatWhisperTarget.name}>`;
    } else if (ingameChatTeamOnly || /^\/t(\s|$)/i.test(raw)) {
      const label = shell.mpTeam >= 1 && shell.mpTeam <= 4 ? `${teamMeta(shell.mpTeam).label} team` : "Team";
      dom.ingameChatPrompt.textContent = `To:${label}>`;
    } else {
      dom.ingameChatPrompt.textContent = "To:All>";
    }
  };
  dom.ingameChatPrompt?.addEventListener("click", () => {
    cycleIngameChatRecipient();
    dom.ingameChatInput?.focus();
  });
  const openIngameChat = (teamOnly = false) => {
    if (!dom.ingameChatBar || !dom.ingameChatInput) return;
    ingameChatTeamOnly = Boolean(teamOnly);
    ingameChatWhisperTarget = null;
    dom.ingameChatBar.hidden = false;
    syncIngameChatPrompt();
    dom.ingameChatInput.focus();
  };
  dom.ingameChatInput?.addEventListener("input", syncIngameChatPrompt);
  dom.ingameChatInput?.addEventListener("keydown", (e) => {
    e.stopPropagation();
    if (e.key === "Tab") {
      e.preventDefault();
      cycleIngameChatRecipient();
      return;
    }
    if (e.key === "Enter") {
      e.preventDefault();
      const raw = dom.ingameChatInput.value.trim();
      const isTeam = ingameChatTeamOnly || /^\/t\s+/i.test(raw);
      const whisperTarget = ingameChatWhisperTarget;
      ingameChatTeamOnly = false;
      ingameChatWhisperTarget = null;
      dom.ingameChatInput.value = "";
      syncIngameChatPrompt();
      if (dom.ingameChatBar) dom.ingameChatBar.hidden = true;
      dom.canvas.focus();
      if (raw) {
        const pkt = whisperTarget && !/^\/(?:w|whisper|t)\s+/i.test(raw)
          ? { type: "chat", text: raw, channel: "whisper", target_peer_id: whisperTarget.id, target_name: whisperTarget.name }
          : buildChatPacket(raw, isTeam);
        if (shell.mpWs?.readyState === WebSocket.OPEN) {
          if (pkt.text) shell.mpWs.send(JSON.stringify(pkt));
        } else {
          appendLobbyChat(shell.mpName, pkt.text || raw);
        }
      }
    } else if (e.key === "Escape") {
      e.preventDefault();
      ingameChatTeamOnly = false;
      ingameChatWhisperTarget = null;
      dom.ingameChatInput.value = "";
      syncIngameChatPrompt();
      if (dom.ingameChatBar) dom.ingameChatBar.hidden = true;
      dom.canvas.focus();
    }
  });
  // Wave 49B + 111A: Optional Lost Features ride unlock in top-bar Ride picker (OFF by default for 1:1 stock mode)
  const LOST_PICKER_RIDES = [
    ["lostbike.vdf", "[LOST] Cut Motorcycle Prototype (cftbik01/02.rim)"],
    ["ufogen01.vdf", "[LOST] UFO (Hover Aircraft + eufo.wav)"],
    ["helgen01.vdf", "[LOST] Attack Helicopter (Hover Aircraft)"],
    ["rbtgen01.vdf", "[LOST] '82rina Giant Boss Robot"],
    ["t07rank.vdf", "[LOST] Rank's Rig ('80 MoleMaster Drill)"],
    ["bnkgen01.vdf", "[LOST] Area 49 Armored Turret Bunker"],
    ["t24bnkr.vdf", "[LOST] Police Armored Turret Bunker"],
    ["valon998.vdf", "[LOST] Family Tank (valon998.vdf)"],
    ["val_x999.vdf", "[LOST] Oiler (val_x999.vdf)"],
    ["valle999.vdf", "[LOST] US Army (valle999.vdf)"],
    ["t12jumper.vdf", "[LOST] Cavera Jumper (t12jumper.vdf)"],
    ["t24wagon.vdf", "[LOST] 'spaz4' Armored Wagon (t24wagon.vdf)"],
    ["t01custom.vdf", "[LOST] Opening Mission Custom (t01custom.vdf)"],
    ["t01palamino.vdf", "[LOST] Opening Mission Palamino (t01palamino.vdf)"],
    ["t01royal.vdf", "[LOST] Opening Mission Royal (t01royal.vdf)"],
    ["t05dead1.vdf", "[LOST] Mall Mission Car #1 (t05dead1.vdf)"],
    ["t05dead2.vdf", "[LOST] Mall Mission Car #2 (t05dead2.vdf)"],
    ["16groov2.vdf", "[LOST] Groove's Custom (Campaign)"],
    ["creep1.vdf", "[LOST] Creeper (Campaign Boss)"],
    ["egg1.vdf", "[LOST] Easter Egg #1 (Structo + HMG)"],
    ["egg2.vdf", "[LOST] Easter Egg #2 'spaz1'"],
    ["egg3.vdf", "[LOST] Easter Egg #3 (Cutters + Flame)"],
    ["egg4.vdf", "[LOST] Easter Egg #4 (Dual Rocket Manta)"],
    ["egg5.vdf", "[LOST] Easter Egg #5 (HaVIK Coupe)"],
  ];
  function syncLostRidesInPicker() {
    const sel = dom.vehicleSelect;
    if (!sel) return;
    const prev = sel.value;
    sel.querySelectorAll('optgroup[data-lost-group="1"]').forEach((g) => g.remove());
    const enabled = localStorage.getItem("i82_lost_unlock") === "1";
    const chk = document.getElementById("lost-opt-unlock");
    if (chk) chk.checked = enabled;
    if (enabled) {
      const grp = document.createElement("optgroup");
      grp.label = "Lost Features Mod (1999 Disc Vault)";
      grp.dataset.lostGroup = "1";
      for (const [val, label] of LOST_PICKER_RIDES) {
        const opt = document.createElement("option");
        opt.value = val;
        opt.textContent = label;
        grp.appendChild(opt);
      }
      sel.appendChild(grp);
    }
    if (prev && [...sel.options].some((o) => o.value === prev)) sel.value = prev;
    shell.tetris?.setLostUnlocked?.(enabled);
    if (enabled) ensureLostArsenalOverlayWdfs();
  }
  window.__i82SyncLostRides = syncLostRidesInPicker;
  document.getElementById("lost-opt-unlock")?.addEventListener("change", (e) => {
    localStorage.setItem("i82_lost_unlock", e.target.checked ? "1" : "0");
    syncLostRidesInPicker();
  });
  syncLostRidesInPicker();

  const profanityChk = document.getElementById("lost-opt-profanity");
  shell.profanityVo = localStorage.getItem("i82_profanity_vo") === "1";
  if (profanityChk) {
    profanityChk.checked = shell.profanityVo;
    profanityChk.addEventListener("change", () => {
      shell.profanityVo = profanityChk.checked;
      try { localStorage.setItem("i82_profanity_vo", shell.profanityVo ? "1" : "0"); } catch {}
      shell.wasm?.set_profanity_vo?.(shell.profanityVo);
    });
  }

  const bailOutChk = document.getElementById("lost-opt-bailout-dive");
  shell.bailOutDive = readGfxFlag("i82_bail_out_dive", true);
  if (bailOutChk) {
    bailOutChk.checked = shell.bailOutDive;
    bailOutChk.addEventListener("change", () => {
      shell.bailOutDive = bailOutChk.checked;
      try { localStorage.setItem("i82_bail_out_dive", shell.bailOutDive ? "1" : "0"); } catch {}
      if (shell.lostFeaturesActive) {
        shell.wasm?.set_bail_out_dive?.(shell.bailOutDive);
      }
    });
  }

  dom.vehicleSelect.addEventListener("change", () => {
    if (String(dom.vehicleSelect.value || "").toLowerCase() === "lostbike.vdf") {
      ensureLostBikeOverlayVdf();
    }
    shell.userPickedGarageVdf = true;
    shell.selectedGarageVdf = dom.vehicleSelect.value;
    shell.pendingCustomVdf = null;
    shell.mpUsingCustomVdf = false;
    shell.mpPendingClearCustomVdf = true;
    shell.mpSentVdfHash = "";
    shell.tetris?.loadVehicle(dom.vehicleSelect.value);
    shell.wasm?.set_player_vehicle(dom.vehicleSelect.value);
    dom.canvas.focus();
  });
  dom.teamSelect?.addEventListener("change", () => {
    setLocalTeam(dom.teamSelect.value, true);
    dom.canvas.focus();
  });
  dom.ddMpTeam?.addEventListener("change", () => {
    setLocalTeam(dom.ddMpTeam.value, true);
  });
  dom.ddResultChatForm?.addEventListener("submit", (e) => {
    e.preventDefault();
    const raw = dom.ddResultChatInput?.value?.trim();
    if (!raw) return;
    if (shell.mpWs?.readyState === WebSocket.OPEN) {
      const pkt = buildChatPacket(raw, false);
      if (pkt.text) {
        shell.mpWs.send(JSON.stringify(pkt));
      }
    }
    if (dom.ddResultChatInput) dom.ddResultChatInput.value = "";
  });
  dom.ddResultClose?.addEventListener("click", () => {
    hideMatchResult();
    dom.canvas.focus();
  });
  dom.ddResultLobby?.addEventListener("click", () => {
    hideMatchResult();
    showDynaDyne(shell.mpWs?.readyState === WebSocket.OPEN ? "mp" : "instant");
  });
  dom.ddResultRematch?.addEventListener("click", () => {
    if (shell.mpWs?.readyState === WebSocket.OPEN) {
      if (shell.mpPeerId != null && shell.mpPeerId === shell.mpHostPeerId) {
        shell.mpWs.send(JSON.stringify({ type: "restart_match" }));
        if (dom.ddResultStatus) dom.ddResultStatus.textContent = "Restarting match for all players...";
      } else if (dom.ddResultStatus) {
        dom.ddResultStatus.textContent = "Only the room host can restart the match.";
      }
      return;
    }
    hideMatchResult();
    const arena = currentArenaId();
    const mode = dom.modeSelect?.value || "ctt";
    shell.wasm?.set_game_mode?.(mode);
    shell.wasm?.switch_arena?.(arena);
    startArenaMusic(arena);
    dom.canvas.focus();
  });
  dom.musicToggle.addEventListener("click", () => {
    setMuted(!shell.musicMuted);
    dom.canvas.focus();
  });
  dom.mpToggle.addEventListener("click", () => {
    toggleMultiplayer();
    dom.canvas.focus();
  });
  const unlockAudio = () => {
    const ctx = ensureAudioCtx();
    if (!webAudio.rafId) tickWebAudio();
    if (shell.hosted || shell.local) {
      if (!webAudio.buffers.has("btover.wav")) loadWavBuffer("btover.wav");
      if (!webAudio.buffers.has("btclick.wav")) loadWavBuffer("btclick.wav");
      if (shell.wasm && !shell.musicMuted && (!shell.musicAudio || !shell.musicAudio.src || shell.musicAudio.paused)) {
        startArenaMusic(currentArenaId());
      }
    }
    if (ctx && ctx.state === "suspended") {
      ctx.resume().catch(() => {});
    }
  };
  window.addEventListener("pointerdown", unlockAudio, { passive: true });
  window.addEventListener("click", unlockAudio, { passive: true });
  window.addEventListener("keydown", unlockAudio, { passive: true });
  window.addEventListener("touchend", unlockAudio, { passive: true });
  window.addEventListener("keydown", (event) => {
    if (event.code === "Escape") {
      if (dom.ddMatchResult && !dom.ddMatchResult.hidden) {
        event.preventDefault();
        hideMatchResult();
        dom.canvas.focus();
        return;
      }
      if (dom.ingameChatBar && !dom.ingameChatBar.hidden) {
        dom.ingameChatBar.hidden = true;
        dom.canvas.focus();
        return;
      }
      event.preventDefault();
      if (dom.ddOverlay.hidden) showDynaDyne("main");
      else if (shell.wasm) hideDynaDyne();
      else showDynaDyne("main");
      return;
    }
    if (!dom.ddOverlay.hidden) return;
    if (dom.ddMatchResult && !dom.ddMatchResult.hidden) return;
    if (dom.ingameChatBar && !dom.ingameChatBar.hidden) return;
    // During the retail 20.0 s post-match celebration window, Enter skips straight to result.ldl.
    if (
      event.code === "Enter" &&
      shell.pendingMatchResult &&
      !shell.matchOverShown &&
      document.activeElement === dom.canvas
    ) {
      event.preventDefault();
      showMatchResult(shell.pendingMatchResult);
      return;
    }
    // Retail bindings.def: PgDn = Chat Input ("To:All>"), End = Team Chat Input ("To:<Team> team>");
    // keep Enter as a convenient modern alias for All chat.
    if (
      (event.code === "Enter" || event.code === "PageDown" || event.code === "End") &&
      document.activeElement === dom.canvas &&
      dom.ingameChatBar &&
      dom.ingameChatInput
    ) {
      event.preventDefault();
      openIngameChat(event.code === "End");
      return;
    }
    if (document.activeElement === dom.canvas && (event.code === "Tab" || event.code === "Space" || event.code === "F1" || event.code === "F2")) {
      event.preventDefault();
    }
    if (event.code === "KeyN" && document.activeElement === dom.canvas &&
        !event.repeat && !event.ctrlKey && !event.metaKey && !event.altKey) {
      setRearViewMirror(!shell.rearViewMirror);
    }
    if (event.code === "KeyU" && document.activeElement === dom.canvas) {
      setMuted(!shell.musicMuted);
    }
  });
  dom.canvas.addEventListener("pointerdown", () => dom.canvas.focus());
  dom.bootRetry.addEventListener("click", boot);
  for (const button of [dom.pickFolder, dom.bootPick]) {
    button.disabled = !supportsFolderPicker();
    button.title = supportsFolderPicker()
      ? "Read game assets from a local Interstate '82 folder"
      : "This browser cannot read local folders (use Chrome or Edge)";
    button.addEventListener("click", pickLocalFolder);
  }
  document.addEventListener("dragenter", (event) => {
    if (!event.dataTransfer?.types.includes("Files")) return;
    event.preventDefault();
    dom.dropVeil.hidden = false;
  });
  document.addEventListener("dragover", (event) => {
    if (event.dataTransfer?.types.includes("Files")) event.preventDefault();
  });
  document.addEventListener("dragleave", (event) => {
    if (event.relatedTarget === null) dom.dropVeil.hidden = true;
  });
  document.addEventListener("drop", (event) => {
    event.preventDefault();
    dom.dropVeil.hidden = true;
    overlayDropped(event.dataTransfer).catch((err) =>
      showFatal("The dropped files could not be read.", err),
    );
  });
}

async function boot() {
  dom.boot.hidden = true;
  dom.assetSource.dataset.state = "checking";
  dom.assetSource.textContent = "checking...";
  dom.assetSource.title = "";
  shell.hosted = (await fetchJson(`${assetBaseUrl()}/health`))?.assets_hosted === true;
  renderAssetSource();
  await loadArenas();
  if (dom.modeSelect) {
    const urlMode = new URLSearchParams(location.search).get("mode")?.trim().toLowerCase();
    const initArena = currentArenaId();
    if (urlMode && [...dom.modeSelect.options].some((o) => o.value === urlMode)) {
      dom.modeSelect.value = urlMode;
    } else if (/^[ta]\d/i.test(initArena)) {
      dom.modeSelect.value = "killfest";
    }
    syncTopBarMissionControls(initArena);
  }
  const initParams = new URLSearchParams(location.search);
  const hasExplicitLaunch = Boolean(initParams.get("arena") || initParams.get("level"));
  if (shell.hosted) {
    setRetailLoadScreen(true, 30, "Loading DynaDyne 8200 & retail catalog...");
    applyDynaDyneSkins();
    showDynaDyne("main");
    await loadVehiclesCatalog().catch(() => {});
    setRetailLoadScreen(false);
  }
  if (shell.hosted || shell.local) {
    if (hasExplicitLaunch) {
      await ensureClientStarted({ arena: currentArenaId() });
    } else {
      syncMenuActiveGameState();
    }
    return;
  }
  const picker = supportsFolderPicker();
  dom.bootPick.hidden = !picker;
  showBoot(
    "No hosted game assets",
    { code: assetBaseUrl() },
    " is not an i82-server hosting assets. Start one with ",
    { code: "i82-server --game-dir <dir>" },
    " and retry, add ",
    { code: "?assets=<url>" },
    " to this page's address, or pick your local Interstate '82 folder.",
    picker ? "" : " This browser cannot read local folders (use Chrome or Edge).",
  );
}

const KEYBINDINGS_STORAGE_KEY = "i82_keybindings_v1";
const DEFAULT_KEYBINDINGS = {
  accelerate: "KeyW",
  brake: "KeyS",
  steer_left: "KeyA",
  steer_right: "KeyD",
  handbrake: "ShiftLeft",
  exit_enter: "KeyX",
  ped_roll_left: "Numpad7",
  ped_roll_right: "Numpad9",
  start_engine: "KeyI",
  headlights: "KeyL",
  horn: "KeyH",
  map: "KeyM",
  escape_menu: "Escape",
  poetry: "KeyP",
  fire: "Space",
  cycle_weapon: "Tab",
  group_weapons: "KeyG",
  hardpoint_1: "Digit1",
  hardpoint_2: "Digit2",
  hardpoint_3: "Digit3",
  hardpoint_4: "Digit4",
  hardpoint_5: "Digit5",
  hardpoint_6: "Digit6",
  use_special: "KeyE",
  cycle_special: "KeyQ",
  special_1: "Digit7",
  special_2: "Digit8",
  special_3: "Digit9",
  special_4: "Digit0",
  special_5: "Minus",
  target_enemy: "KeyT",
  target_friendly: "KeyY",
  view_interior: "F1",
  view_chase: "F2",
  view_target: "F3",
  view_cinematic: "F4",
  look_left: "BracketLeft",
  look_right: "BracketRight",
  look_back: "KeyV",
  show_scores: "Delete",
  team_chat: "End",
  chat_input: "PageDown",
  handgun: "KeyK",
  respawn: "KeyR",
  mute_audio: "KeyU",
};
// Exact retail 1999 i82.zfs/bindings.def keyboard defaults — all 42 retail actions (U3 + U5).
const RETAIL_1999_KEYBINDINGS = {
  accelerate: "Numpad8",
  brake: "Numpad2",
  steer_left: "Numpad4",
  steer_right: "Numpad6",
  handbrake: "KeyZ",
  exit_enter: "KeyX",
  ped_roll_left: "Numpad7",
  ped_roll_right: "Numpad9",
  start_engine: "KeyS",
  headlights: "KeyL",
  horn: "KeyH",
  map: "KeyM",
  escape_menu: "Escape",
  poetry: "KeyP",
  fire: "Space",
  cycle_weapon: "Enter",
  group_weapons: "KeyG",
  hardpoint_1: "Digit1",
  hardpoint_2: "Digit2",
  hardpoint_3: "Digit3",
  hardpoint_4: "Digit4",
  hardpoint_5: "Digit5",
  hardpoint_6: "Digit6",
  use_special: "AltRight",
  cycle_special: "ShiftRight",
  special_1: "Digit7",
  special_2: "Digit8",
  special_3: "Digit9",
  special_4: "Digit0",
  special_5: "Minus",
  target_enemy: "KeyE",
  target_friendly: "KeyF",
  view_interior: "F1",
  view_chase: "F2",
  view_target: "F3",
  view_cinematic: "F4",
  look_left: "ArrowLeft",
  look_right: "ArrowRight",
  look_back: "ArrowDown",
  show_scores: "Delete",
  team_chat: "End",
  chat_input: "PageDown",
  handgun: "KeyK",
  respawn: "KeyR",
  mute_audio: "KeyU",
};
const KEYBINDING_LABELS = [
  ["accelerate", "Accelerate"],
  ["brake", "Brake"],
  ["steer_left", "Steer Left"],
  ["steer_right", "Steer Right"],
  ["handbrake", "E Brake"],
  ["exit_enter", "Enter/Exit Vehicle"],
  ["ped_roll_left", "Ped Roll Left"],
  ["ped_roll_right", "Ped Roll Right"],
  ["start_engine", "Start Engine"],
  ["headlights", "Headlights On/Off"],
  ["horn", "Horn"],
  ["map", "Show Map"],
  ["escape_menu", "Escape Menu"],
  ["poetry", "Poetry"],
  ["fire", "Weapon Fire"],
  ["cycle_weapon", "Weapon Cycle"],
  ["group_weapons", "Weapon Link"],
  ["hardpoint_1", "Hardpoint 1 Fire"],
  ["hardpoint_2", "Hardpoint 2 Fire"],
  ["hardpoint_3", "Hardpoint 3 Fire"],
  ["hardpoint_4", "Hardpoint 4 Fire"],
  ["hardpoint_5", "Hardpoint 5 Fire"],
  ["hardpoint_6", "Hardpoint 6 Fire"],
  ["use_special", "Special Use"],
  ["cycle_special", "Special Cycle"],
  ["special_1", "Special 1"],
  ["special_2", "Special 2"],
  ["special_3", "Special 3"],
  ["special_4", "Special 4"],
  ["special_5", "Special 5"],
  ["target_enemy", "Enemy Target"],
  ["target_friendly", "Friendly Target"],
  ["view_interior", "Interior View"],
  ["view_chase", "Chase View"],
  ["view_target", "Target View"],
  ["view_cinematic", "Cinematic View"],
  ["look_left", "Look Left"],
  ["look_right", "Look Right"],
  ["look_back", "Look Back"],
  ["show_scores", "Show Scores"],
  ["team_chat", "Team Chat Input"],
  ["chat_input", "Chat Input"],
  ["handgun", "In-Car .45"],
  ["respawn", "Respawn"],
  ["mute_audio", "Mute Audio"],
];

function loadKeybindings() {
  try {
    const raw = localStorage.getItem(KEYBINDINGS_STORAGE_KEY);
    return { ...DEFAULT_KEYBINDINGS, ...(raw ? JSON.parse(raw) : {}) };
  } catch {
    return { ...DEFAULT_KEYBINDINGS };
  }
}

function pushKeybindingsToWasm() {
  const kb = loadKeybindings();
  shell.wasm?.set_keybindings_json?.(JSON.stringify(kb));
}

function formatKeyCodeLabel(code) {
  return String(code || "")
    .replace(/^Key/, "")
    .replace(/^Arrow/, "Arrow ")
    .replace(/^Numpad/, "Num ")
    .replace("ShiftLeft", "L-Shift")
    .replace("ShiftRight", "R-Shift")
    .replace("ControlLeft", "L-Ctrl")
    .replace("ControlRight", "R-Ctrl")
    .replace("AltLeft", "L-Alt")
    .replace("AltRight", "R-Alt")
    .replace("BracketLeft", "[")
    .replace("BracketRight", "]");
}

function renderKeyConfigTable() {
  const host = document.getElementById("opt-kb-list");
  if (!host) return;
  const kb = loadKeybindings();
  host.innerHTML = "";
  for (const [id, label] of KEYBINDING_LABELS) {
    const row = document.createElement("button");
    row.type = "button";
    const active = shell.rebindingKey === id;
    row.className = active ? "dd-kb-row is-active" : "dd-kb-row";
    row.innerHTML = `<span>${escapeHtml(label)}</span><b class="dd-kb-keycap">${active ? "PRESS KEY..." : escapeHtml(formatKeyCodeLabel(kb[id]))}</b>`;
    row.addEventListener("click", () => {
      shell.rebindingKey = id;
      const st = document.getElementById("opt-kb-status");
      if (st) st.textContent = `Press any key for "${label}" (Esc cancels)...`;
      renderKeyConfigTable();
    });
    host.appendChild(row);
  }
}

function saveAutoTripCheckpoint(arenaId, vehicleVdf) {
  const saves = loadTripSaves();
  const entry = {
    name: "Auto Save",
    arena: arenaId,
    vehicle: vehicleVdf || "litstock.vdf",
    customVdf: shell.pendingCustomVdf || "",
    savedAt: Date.now(),
  };
  const existingIdx = saves.findIndex((s) => String(s.name || "").toLowerCase() === "auto save");
  if (existingIdx >= 0) saves[existingIdx] = entry;
  else saves.unshift(entry);
  persistTripSaves(saves);
}

const missionResultState = {
  arena: "t01",
  isTraining: false,
  nextArena: null,
  nextVehicle: "litstock.vdf",
  locked: false,
};

function hideMissionResultModal() {
  missionResultState.locked = false;
  const modal = document.getElementById("dd-mission-result");
  if (modal) modal.hidden = true;
}

function handleMissionResult(ev) {
  if (missionResultState.locked) return;
  missionResultState.locked = true;
  const cur = currentArenaId();
  const isTraining = shell.activeFlow === "training" || cur === "a01" || cur === "a02";
  const statusEl = document.getElementById(isTraining ? "training-status" : "trip-status");
  const modal = document.getElementById("dd-mission-result");
  const card = document.getElementById("dd-mission-card");
  const titleEl = document.getElementById("dd-mission-title");
  const checkEl = document.getElementById("dd-mission-check");
  const bodyEl = document.getElementById("dd-mission-body");
  const menuBtn = document.getElementById("dd-mission-menu");
  const retryBtn = document.getElementById("dd-mission-retry");
  const nextBtn = document.getElementById("dd-mission-next");

  missionResultState.arena = cur;
  missionResultState.isTraining = isTraining;
  missionResultState.nextArena = null;
  missionResultState.nextVehicle = "litstock.vdf";

  if (card) {
    card.style.backgroundImage = `url("${assetBaseUrl()}/assets/ui/sms2bx11.tga")`;
  }

  if (ev.succeeded) {
    let summary = "";
    if (isTraining) {
      if (cur === "a01") {
        missionResultState.nextArena = "a02";
        missionResultState.nextVehicle = "a02car.vdf";
        summary = "TAPE 1 COMPLETE! Ready for Tape 2: Instruments, Weapons, and You (A02).";
      } else {
        summary = `TRAINING ${cur.toUpperCase()} COMPLETE! You are ready for the Trip campaign.`;
      }
      if (statusEl) statusEl.textContent = summary;
    } else {
      markTripChapterCompleted(cur);
      const idx = TRIP_CHAPTERS.findIndex((c) => c.id === cur);
      const nextCh = idx >= 0 && idx + 1 < TRIP_CHAPTERS.length ? TRIP_CHAPTERS[idx + 1] : null;
      if (nextCh) {
        shell.selectedTripChapter = nextCh.id;
        missionResultState.nextArena = nextCh.id;
        missionResultState.nextVehicle = nextCh.vehicle || "litstock.vdf";
        saveAutoTripCheckpoint(nextCh.id, nextCh.vehicle || "litstock.vdf");
        summary = `Completed ${cur.toUpperCase()}! Next chapter: ${nextCh.id.toUpperCase()} — ${nextCh.title}.`;
      } else {
        saveAutoTripCheckpoint(cur, dom.vehicleSelect?.value || "litstock.vdf");
        summary = `Trip Campaign complete (${cur.toUpperCase()})!`;
      }
      if (statusEl) statusEl.textContent = summary;
    }
    showDynaDyne(isTraining ? "training" : "trip");
    if (modal) {
      if (titleEl) {
        titleEl.textContent = "Mission Successful!";
        titleEl.style.color = "#7be89a";
      }
      if (checkEl) {
        checkEl.textContent = isTraining ? "Training Complete" : "Checkpoint Saved";
        checkEl.hidden = false;
      }
      if (bodyEl) bodyEl.textContent = summary;
      if (menuBtn) menuBtn.textContent = isTraining ? "Training Menu" : "Trip Menu";
      if (retryBtn) retryBtn.textContent = "Replay Mission";
      if (nextBtn) {
        nextBtn.hidden = !missionResultState.nextArena;
        nextBtn.textContent = isTraining ? "Start Tape 2" : "Continue Trip";
      }
      modal.hidden = false;
    }
  } else {
    const quip = ev.quip
      ? `Mission Failed — ${ev.quip}`
      : `Mission Failed (${cur.toUpperCase()}) — retry.`;
    if (statusEl) statusEl.textContent = quip;
    showDynaDyne(isTraining ? "training" : "trip");
    if (modal) {
      if (titleEl) {
        titleEl.textContent = "Mission Failed!";
        titleEl.style.color = "#ff7676";
      }
      if (checkEl) checkEl.hidden = true;
      if (bodyEl) bodyEl.textContent = ev.quip || `Mission ${cur.toUpperCase()} failed. Restart to try again.`;
      if (menuBtn) menuBtn.textContent = isTraining ? "Training Menu" : "Trip Menu";
      if (retryBtn) retryBtn.textContent = "Retry Mission";
      if (nextBtn) nextBtn.hidden = true;
      modal.hidden = false;
    }
  }
}

const TRIP_SAVES_STORAGE_KEY = "i82_trip_saves_v1";
const TRIP_CHAPTERS = [
  { id: "t01", title: "Zircon Lounge", objective: "Find the Zircon Lounge. It's marked with a (1)", vehicle: "usercar.vdf" },
  { id: "t03", title: "The Search for Groove", objective: "Find Groove's trailer. (1) on the map (hit 'M')", vehicle: "litstock.vdf" },
  { id: "t04", title: "Inbound Creepers", objective: "Protect Skye. She's at (1)", vehicle: "litstock.vdf" },
  { id: "t05", title: "Shopping Spree", objective: "Find a way into the mall.", vehicle: "litstock.vdf" },
  { id: "t06", title: "Ambush!", objective: "Destroy the van to create a diversion.", vehicle: "litstock.vdf" },
  { id: "t07", title: "Rank's Pit", objective: "Find Rank Dick somewhere down in the mines.", vehicle: "litstock.vdf" },
  { id: "t08", title: "Boogie, Baby!", objective: "Escape the mines before they blow!", vehicle: "litstock.vdf" },
  { id: "t09", title: "Stop the Flow", objective: "Destroy the Bridge at (1) so the main force can advance.", vehicle: "litstock.vdf" },
  { id: "t11", title: "Catch a Creeper by the Toe", objective: "Fight off the attacking Creepers.", vehicle: "litstock.vdf" },
  { id: "t12", title: "Fuzzy Bear", objective: "Meet Skye at the rendezvous (1).", vehicle: "litstock.vdf" },
  { id: "t14", title: "Trench Run", objective: "Destroy the tower, which controls the base defenses.", vehicle: "litstock.vdf" },
  { id: "t16", title: "Area 49", objective: "Search the hangars for the SSS car.", vehicle: "litstock.vdf" },
  { id: "t17", title: "Area 49 : Kill Solarzano", objective: "Kill her. Kill Solarzano real good.", vehicle: "litstock.vdf" },
  { id: "t21", title: "Brimstone", objective: "Get to the Highway 15 on-ramp (1).", vehicle: "litstock.vdf" },
  { id: "t23", title: "Septic Journey", objective: "Find your way into the sewers.", vehicle: "litstock.vdf" },
  { id: "t24", title: "SSS Duck Party", objective: "Find the Emergency Room at the hospital (1).", vehicle: "litstock.vdf" },
  { id: "t25", title: "Shoot dat Robot", objective: "Destroy that giant robot.", vehicle: "litstock.vdf" },
];

function loadTripSaves() {
  try {
    const raw = localStorage.getItem(TRIP_SAVES_STORAGE_KEY);
    const parsed = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed.slice(0, 6) : [];
  } catch {
    return [];
  }
}

function persistTripSaves(saves) {
  try {
    localStorage.setItem(TRIP_SAVES_STORAGE_KEY, JSON.stringify(saves.slice(0, 6)));
  } catch {}
}

async function launchTripMission(arenaId, opts = {}) {
  missionResultState.locked = false;
  shell.activeFlow = opts.flow || "trip";
  shell.lostFeaturesActive = false;
  const wasStarted = Boolean(shell.wasm);
  if (!(await ensureClientStarted({ arena: arenaId || currentArenaId() }))) return;
  shell.wasm?.set_lost_features_mode?.(false);
  shell.wasm?.set_bail_out_dive?.(false);
  const wasNonKillfest = dom.modeSelect && dom.modeSelect.value !== "killfest";
  if (dom.modeSelect) dom.modeSelect.value = "killfest";
  if (wasNonKillfest) shell.wasm?.set_game_mode?.("killfest");
  shell.wasm?.set_team_count?.(0);
  if (opts.customVdf && shell.wasm?.apply_custom_vdf) {
    shell.pendingCustomVdf = opts.customVdf;
    shell.mpUsingCustomVdf = true;
    shell.mpPendingClearCustomVdf = false;
    shell.wasm.apply_custom_vdf(opts.customVdf);
  } else if (opts.vehicle && shell.wasm?.set_player_vehicle) {
    shell.pendingCustomVdf = null;
    shell.mpUsingCustomVdf = false;
    shell.mpPendingClearCustomVdf = false;
    shell.wasm.set_player_vehicle(opts.vehicle);
    if (dom.vehicleSelect) {
      const low = String(opts.vehicle).toLowerCase();
      const alias =
        low === "usercar.vdf"
          ? "fiastock.vdf"
          : low === "a02car.vdf"
            ? "litstock.vdf"
            : low === "pergen01.vdf"
              ? "perstock.vdf"
              : low;
      if ([...dom.vehicleSelect.options].some((o) => o.value.toLowerCase() === alias)) {
        dom.vehicleSelect.value = alias;
      }
    }
  }
  if (opts.paint && shell.tetris?.state) {
    shell.tetris.state.paint = opts.paint;
  }
  if (wasStarted && arenaId) await switchArena(arenaId);
  else if (arenaId) startArenaMusic(arenaId);
  hideDynaDyne();
}

const TRIP_COMPLETED_KEY = "i82_trip_completed_v1";
function loadCompletedTripChapters() {
  try {
    const raw = JSON.parse(localStorage.getItem(TRIP_COMPLETED_KEY) || "[]");
    return new Set(Array.isArray(raw) ? raw.map((s) => String(s).toLowerCase()) : []);
  } catch {
    return new Set();
  }
}
function markTripChapterCompleted(id) {
  const key = String(id || "").toLowerCase();
  if (!key) return;
  const set = loadCompletedTripChapters();
  set.add(key);
  try {
    localStorage.setItem(TRIP_COMPLETED_KEY, JSON.stringify([...set]));
  } catch {}
}

function renderTripScreen() {
  const tbody = document.getElementById("trip-chapters-body");
  const desc = document.getElementById("trip-chapter-desc");
  const listEl = document.getElementById("trip-saves-list");
  if (!shell.selectedTripChapter) shell.selectedTripChapter = TRIP_CHAPTERS[0].id;
  const completed = loadCompletedTripChapters();
  const hasUiAssets = Boolean(shell.hosted || shell.local);
  if (tbody) {
    tbody.innerHTML = "";
    for (const ch of TRIP_CHAPTERS) {
      const tr = document.createElement("tr");
      if (ch.id === shell.selectedTripChapter) tr.classList.add("selected");
      const done = completed.has(ch.id.toLowerCase());
      const chkHtml = hasUiAssets
        ? `<img src="${uiAssetUrl(done ? "chckm_on.tga" : "chckmoff.tga")}" alt="${done ? "Done" : "Open"}" style="width:13px;height:13px;vertical-align:-2px;margin-right:5px;">`
        : "";
      tr.innerHTML = `<td style="white-space:nowrap;">${chkHtml}${ch.id.toUpperCase()}</td><td>${escapeHtml(ch.title)}</td><td>${escapeHtml(ch.objective)}</td>`;
      tr.addEventListener("click", () => {
        shell.selectedTripChapter = ch.id;
        renderTripScreen();
      });
      tbody.appendChild(tr);
    }
  }
  const activeCh = TRIP_CHAPTERS.find((c) => c.id === shell.selectedTripChapter) || TRIP_CHAPTERS[0];
  if (desc) {
    desc.textContent = `${activeCh.id.toUpperCase()} — ${activeCh.title}: ${activeCh.objective}`;
  }
  const saves = loadTripSaves();
  if (shell.selectedTripSaveIdx == null || shell.selectedTripSaveIdx >= saves.length) {
    shell.selectedTripSaveIdx = saves.length > 0 ? 0 : -1;
  }
  if (listEl) {
    listEl.innerHTML = "";
    if (!saves.length) {
      const empty = document.createElement("div");
      empty.style.cssText = "font:11px var(--mono);color:#7fa3be;padding:6px;";
      empty.textContent = "No saved trips yet. Enter a name above and click Save Current Trip.";
      listEl.appendChild(empty);
    } else {
      saves.forEach((sv, idx) => {
        const row = document.createElement("button");
        row.type = "button";
        row.className = "dd-pushbtn" + (idx === shell.selectedTripSaveIdx ? " active" : "");
        row.style.cssText = "padding:6px 8px;text-align:left;font-size:11px;";
        const dtStr = sv.savedAt ? new Date(sv.savedAt).toLocaleString() : "";
        row.innerHTML = `${escapeHtml(sv.name || `Slot ${idx + 1}`)} <small>${escapeHtml((sv.arena || "t01").toUpperCase())} &middot; ${escapeHtml(sv.vehicle || "litstock.vdf")} &middot; ${escapeHtml(dtStr)}</small>`;
        row.addEventListener("click", () => {
          shell.selectedTripSaveIdx = idx;
          const nameIn = document.getElementById("trip-save-name");
          if (nameIn) nameIn.value = sv.name || "";
          renderTripScreen();
        });
        listEl.appendChild(row);
      });
    }
  }
}

function renderTrainingScreen() {
  if (!shell.selectedTrainingTape) shell.selectedTrainingTape = "a01";
  const b1 = document.getElementById("training-tape1-btn");
  const b2 = document.getElementById("training-tape2-btn");
  const st = document.getElementById("training-status");
  if (b1) b1.classList.toggle("active", shell.selectedTrainingTape === "a01");
  if (b2) b2.classList.toggle("active", shell.selectedTrainingTape === "a02");
  if (st) {
    st.textContent = shell.activeFlow === "training"
      ? `IN TRAINING (${currentArenaId().toUpperCase()}) — SELECT TAPE OR ESC TO RESUME`
      : `READY: ${shell.selectedTrainingTape === "a01" ? "TAPE 1 — DRIVING BASICS (A01)" : "TAPE 2 — INSTRUMENTS, WEAPONS, AND YOU (A02)"}`;
  }
}

function initTripAndTrainingHandlers() {
  document.getElementById("dd-mission-menu")?.addEventListener("click", () => {
    hideMissionResultModal();
    showDynaDyne(missionResultState.isTraining ? "training" : "trip");
  });
  document.getElementById("dd-mission-retry")?.addEventListener("click", () => {
    hideMissionResultModal();
    restartActiveMission();
  });
  document.getElementById("dd-mission-next")?.addEventListener("click", () => {
    hideMissionResultModal();
    if (!missionResultState.nextArena) return;
    launchTripMission(missionResultState.nextArena, {
      flow: missionResultState.isTraining ? "training" : "trip",
      vehicle: missionResultState.nextVehicle,
    });
  });
  document.getElementById("trip-btn-new")?.addEventListener("click", () => {
    shell.selectedTripChapter = "t01";
    launchTripMission("t01", { flow: "trip", vehicle: "usercar.vdf" });
  });
  document.getElementById("trip-btn-launch")?.addEventListener("click", () => {
    const ch = TRIP_CHAPTERS.find((c) => c.id === shell.selectedTripChapter) || TRIP_CHAPTERS[0];
    const customVdf = ch.id === "t01" ? "" : shell.pendingCustomVdf || "";
    launchTripMission(ch.id, { flow: "trip", vehicle: ch.vehicle, customVdf });
  });
  document.getElementById("trip-btn-save")?.addEventListener("click", () => {
    const nameIn = document.getElementById("trip-save-name");
    const status = document.getElementById("trip-status");
    const arena = currentArenaId() || shell.selectedTripChapter || "t01";
    const slotName = (nameIn?.value || "").trim() || `${arena.toUpperCase()} Save`;
    const saves = loadTripSaves();
    const entry = {
      name: slotName,
      arena,
      vehicle: dom.vehicleSelect?.value || "litstock.vdf",
      paint: shell.tetris?.state?.paint || "",
      customVdf: shell.tetris?.buildVdfText?.() || "",
      savedAt: Date.now(),
    };
    const existingIdx = saves.findIndex((s) => s.name.toLowerCase() === slotName.toLowerCase());
    if (existingIdx >= 0) {
      saves[existingIdx] = entry;
      shell.selectedTripSaveIdx = existingIdx;
    } else {
      saves.unshift(entry);
      shell.selectedTripSaveIdx = 0;
    }
    persistTripSaves(saves);
    if (status) status.textContent = `Saved "${slotName}" (${arena.toUpperCase()}) to Trip Slots.`;
    renderTripScreen();
  });
  document.getElementById("trip-btn-load")?.addEventListener("click", () => {
    const saves = loadTripSaves();
    const sv = saves[shell.selectedTripSaveIdx];
    const status = document.getElementById("trip-status");
    if (!sv) {
      if (status) status.textContent = "Select a saved Trip slot to load.";
      return;
    }
    shell.selectedTripChapter = sv.arena || "t01";
    launchTripMission(sv.arena || "t01", {
      flow: "trip",
      vehicle: sv.vehicle,
      paint: sv.paint,
      customVdf: sv.customVdf,
    });
  });
  document.getElementById("trip-btn-delete")?.addEventListener("click", () => {
    const saves = loadTripSaves();
    if (shell.selectedTripSaveIdx >= 0 && shell.selectedTripSaveIdx < saves.length) {
      const removed = saves.splice(shell.selectedTripSaveIdx, 1)[0];
      persistTripSaves(saves);
      shell.selectedTripSaveIdx = saves.length > 0 ? 0 : -1;
      const status = document.getElementById("trip-status");
      if (status) status.textContent = `Deleted save "${removed?.name || ""}".`;
      renderTripScreen();
    }
  });
  document.getElementById("training-tape1-btn")?.addEventListener("click", () => {
    shell.selectedTrainingTape = "a01";
    renderTrainingScreen();
  });
  document.getElementById("training-tape2-btn")?.addEventListener("click", () => {
    shell.selectedTrainingTape = "a02";
    renderTrainingScreen();
  });
  document.getElementById("dd-esc-return")?.addEventListener("click", () => hideDynaDyne());
  document.getElementById("dd-esc-restart")?.addEventListener("click", () => restartActiveMission());
  document.getElementById("dd-esc-options")?.addEventListener("click", () => showDynaDyne("options"));
  document.getElementById("dd-esc-exit")?.addEventListener("click", () => {
    if (shell.activeFlow === "trip" || shell.activeFlow === "training") {
      shell.wasm?.end_mission_incomplete?.();
    }
    shell.activeFlow = null;
    showDynaDyne("main");
  });
  document.getElementById("training-launch-btn")?.addEventListener("click", () => {
    const tape = shell.selectedTrainingTape === "a02" ? "a02" : "a01";
    launchTripMission(tape, {
      flow: "training",
      vehicle: tape === "a02" ? "a02car.vdf" : "pergen01.vdf",
    });
  });
  document.getElementById("opt-kb-reset-wasd")?.addEventListener("click", () => {
    try {
      localStorage.removeItem(KEYBINDINGS_STORAGE_KEY);
    } catch {}
    shell.rebindingKey = null;
    pushKeybindingsToWasm();
    const st = document.getElementById("opt-kb-status");
    if (st) st.textContent = "Restored Modern WASD keybindings.";
    renderKeyConfigTable();
  });
  document.getElementById("opt-kb-reset")?.addEventListener("click", () => {
    try {
      localStorage.setItem(KEYBINDINGS_STORAGE_KEY, JSON.stringify(RETAIL_1999_KEYBINDINGS));
    } catch {}
    shell.rebindingKey = null;
    pushKeybindingsToWasm();
    const st = document.getElementById("opt-kb-status");
    if (st) st.textContent = "Loaded exact 1999 retail bindings.def (Numpad 8/2/4/6, Z E-Brake, Enter Cycle, E Target).";
    renderKeyConfigTable();
  });
  window.addEventListener("keydown", (e) => {
    if (!shell.rebindingKey) return;
    e.preventDefault();
    e.stopPropagation();
    const target = shell.rebindingKey;
    shell.rebindingKey = null;
    const st = document.getElementById("opt-kb-status");
    if (e.code === "Escape") {
      if (st) st.textContent = "Rebind cancelled.";
      renderKeyConfigTable();
      return;
    }
    const kb = loadKeybindings();
    kb[target] = e.code;
    try {
      localStorage.setItem(KEYBINDINGS_STORAGE_KEY, JSON.stringify(kb));
    } catch {}
    pushKeybindingsToWasm();
    if (st) st.textContent = `Bound "${target}" to ${formatKeyCodeLabel(e.code)}.`;
    renderKeyConfigTable();
  }, true);
  // Wave 113A: Live keyboard detector for the 9 classic DLL cheat codes (0x100f4053),
  // strictly gated behind Lost Features mode so normal play remains 1:1 retail.
  let lostCheatBuf = "";
  window.addEventListener("keydown", (e) => {
    if (!shell.lostFeaturesActive || shell.rebindingKey) return;
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const tag = (e.target?.tagName || "").toUpperCase();
    if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
    if (dom.ddOverlay && !dom.ddOverlay.hidden) return;
    if (e.key && e.key.length === 1 && /^[a-zA-Z]$/.test(e.key)) {
      lostCheatBuf = (lostCheatBuf + e.key.toUpperCase()).slice(-12);
      for (const [code] of LOST_DLL_CHEATS) {
        if (lostCheatBuf.endsWith(code)) {
          lostCheatBuf = "";
          triggerLostCheatCode(code);
          break;
        }
      }
    }
  });
}

if (typeof document !== "undefined") {
  // Page-side handle on the wasm client's overlay: `add(name, bytes)` inserts a file by
  // its base name and returns true, `files()` lists the overlayed names.
  window.__i82Overlay = {
    add: addOverlayFile,
    files: () => [...shell.overlay],
  };
  cacheDom();
  wireUi();
  installFetchBridge();
  boot().catch((err) => showFatal("The page failed to start.", err));
}
