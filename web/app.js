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
  mpTimer: null,
  soloEventTimer: null,
  matchOverShown: false,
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
        const buf = await ctx.decodeAudioData(ab.slice(0));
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

async function playVoClip(clipName, vol = 0.78) {
  if (shell.musicMuted) return;
  const clean = String(clipName || "").trim();
  if (!clean) return;
  if (!shell.voAudio) {
    shell.voAudio = new Audio();
  }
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
    const bytes = await readEntry(found.entry);
    shell.voBlobUrl = URL.createObjectURL(new Blob([bytes], { type: "audio/wav" }));
    shell.voAudio.src = shell.voBlobUrl;
  } else if (shell.hosted) {
    shell.voAudio.src = `${assetBaseUrl()}/assets/vo/${encodeURIComponent(clean)}`;
  } else {
    return;
  }
  shell.voAudio.play().catch(() => {});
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

      const desiredSkid = (st.skidWav || "tconskid.wav").toLowerCase();
      syncLoopVoice("skid", desiredSkid, muted ? 0 : st.skidVol, 1.0);
      syncLoopVoice("roadNoise", st.roadWav || "", muted ? 0 : (st.roadVol || 0), st.roadPitch || 1.0);
      syncLoopVoice("ambient", st.ambientWav || "", muted ? 0 : (st.ambientVol || 0), 1.0);
      syncLoopVoice("siren", st.sirenWav || "", muted ? 0 : (st.sirenVol || 0), 1.0);
      syncLoopVoice("fireLoop", st.fireLoopWav || "", muted ? 0 : (st.fireLoopVol || 0), 1.0);
      syncLoopVoice("stallLoop", st.stallLoopWav || "", muted ? 0 : (st.stallLoopVol || 0), 1.0);
      syncLoopVoice("weaponLoop", muted ? "" : st.weaponLoopWav, muted ? 0 : 0.42, 1.0);
    } catch {}
  }
  const evRaw = shell.wasm.drain_audio_events_json?.();
  if (evRaw && evRaw !== "[]") {
    try {
      for (const ev of JSON.parse(evRaw)) {
        if (ev.vo) {
          playVoClip(ev.vo, ev.vol ?? 0.78);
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
    ["dd-screen-options", "ddScreenOptions"],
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
    ["dd-result-close", "ddResultClose"],
    ["dd-result-lobby", "ddResultLobby"],
    ["dd-result-rematch", "ddResultRematch"],
    ["boot", "boot"],
    ["boot-title", "bootTitle"],
    ["boot-message", "bootMessage"],
    ["boot-pick", "bootPick"],
    ["boot-retry", "bootRetry"],
    ["fatal", "fatal"],
    ["drop-veil", "dropVeil"],
    ["ingame-chat-lines", "ingameChatLines"],
    ["ingame-chat-bar", "ingameChatBar"],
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
  const level = new URLSearchParams(location.search).get("level")?.toLowerCase() ?? "";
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

function showBoot(title, ...parts) {
  dom.bootTitle.textContent = title;
  dom.bootMessage.replaceChildren(
    ...parts.map((part) => (typeof part === "string" ? part : element("code", part.code))),
  );
  dom.boot.hidden = false;
}

function showFatal(message, err, hint) {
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

function renderArenaSelect() {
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
    [dom.arenaSelect, dom.modeSelect?.value === "race"],
    [dom.ddQuickArena, dom.ddQuickMode?.value === "race"],
    [dom.ddMpArena, dom.ddMpMode?.value === "race"],
  ];
  for (const [sel, preferRace] of pairs) {
    if (!sel) continue;
    const prev = sel.value || currentArenaId();
    sel.replaceChildren(...buildOpts(preferRace));
    sel.value = prev;
    if (!sel.value) sel.value = sel.options[0]?.value ?? "";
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
    if (k.endsWith(".rim") || k === "spointr0.tga") keys.push(k);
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

function renderInstantActionPresets() {
  if (!dom.iaPresetsBody) return;
  const presets = shell.garage?.instant_presets || [];
  const selectedArena = dom.ddQuickArena?.value || currentArenaId();
  dom.iaPresetsBody.replaceChildren(
    ...presets.map((p) => {
      const tr = document.createElement("tr");
      if (p.arena === selectedArena) tr.className = "selected";
      const tdName = document.createElement("td");
      tdName.textContent = p.name || "";
      const tdArena = document.createElement("td");
      tdArena.textContent = p.arena || "";
      const tdMode = document.createElement("td");
      tdMode.textContent = dom.ddQuickMode?.value || "ctt";
      tr.append(tdName, tdArena, tdMode);
      tr.addEventListener("click", () => {
        if (dom.ddQuickArena) dom.ddQuickArena.value = p.arena;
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
      getCustomPaints: () => [...shell.overlay],
      onNavigate: (scr) => showDynaDyne(scr),
      onStateChange: (car, st) => {
        shell.selectedGarageVdf = car.vdf;
        updateVehiclePreviews(car, st);
      },
      onEquipVdf: (vdfFile, vdfText, closeAfter) => {
        shell.selectedGarageVdf = vdfFile;
        shell.pendingCustomVdf = vdfText;
        if (dom.vehicleSelect) dom.vehicleSelect.value = vdfFile;
        if (shell.wasm?.apply_custom_vdf) {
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
  if (!shell.poetryAudio) {
    shell.poetryAudio = new Audio();
    shell.poetryAudio.volume = 0.85;
  }
  shell.poetryAudio.src = `${assetBaseUrl()}/assets/vo/${encodeURIComponent(pick)}`;
  shell.poetryAudio.play().catch(() => {});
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
  ["--dd-pushbtn-bg", "smannn11.rim"],
  ["--dd-pushbtn-hover", "smannn12.rim"],
  ["--dd-pushbtn-active", "smannn13.rim"],
  ["--dd-tab-bg", "svc_bn11.rim"],
  ["--dd-tab-hover", "svc_bn12.rim"],
  ["--dd-tab-active", "svc_bn13.rim"],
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
  if (!shell.hosted || !dom.ddScreenMp) return;
  const connected = shell.mpWs?.readyState === WebSocket.OPEN;
  let bg = "smplbybg.rim";
  if (connected) {
    const isHost = shell.mpPeerId != null && shell.mpPeerId === shell.mpHostPeerId;
    bg = isHost ? "smphngbg.rim" : "smpjngbg.rim";
  }
  dom.ddScreenMp.style.backgroundImage = `url("${uiAssetUrl(bg)}")`;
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
  if (dom.ddScreenInstant) dom.ddScreenInstant.style.backgroundImage = `url("${uiAssetUrl("siawbg01.rim")}")`;
  updateMpScreenBg();
  if (dom.ddScreenHost) dom.ddScreenHost.style.backgroundImage = `url("${uiAssetUrl("smpgscbg.rim")}")`;
  dom.ddScreenGarage.style.backgroundImage = `url("${uiAssetUrl("svcwbg01.rim")}")`;
  if (dom.ddScreenChassis) dom.ddScreenChassis.style.backgroundImage = `url("${uiAssetUrl("svcwbg01.rim")}")`;
  if (dom.ddScreenRepaint) dom.ddScreenRepaint.style.backgroundImage = `url("${uiAssetUrl("sgvcrp01.rim")}")`;
  if (dom.ddScreenLost) {
    dom.ddScreenLost.style.backgroundImage = `url("${uiAssetUrl("smplbybg.rim")}")`;
    const b1 = document.getElementById("lost-bike-art-1");
    const b2 = document.getElementById("lost-bike-art-2");
    if (b1 && !b1.src) b1.src = uiAssetUrl("cftbik01.rim");
    if (b2 && !b2.src) b2.src = uiAssetUrl("cftbik02.rim");
  }
  if (dom.ddScreenOptions) dom.ddScreenOptions.style.backgroundImage = `url("${uiAssetUrl("sopwnbg1.rim")}")`;
  const resConsole = dom.ddMatchResult?.querySelector(".dd-result-console");
  if (resConsole) {
    resConsole.style.backgroundImage = `linear-gradient(rgba(8,10,14,0.58), rgba(8,10,14,0.68)), url("${uiAssetUrl("smpstsbg.rim")}")`;
    resConsole.style.backgroundSize = "100% 100%";
  }
}

function showDynaDyne(screenName) {
  if (!dom.ddOverlay) return;
  applyDynaDyneSkins();
  dom.ddOverlay.hidden = false;
  const screens = {
    main: dom.ddScreenMain,
    instant: dom.ddScreenInstant,
    mp: dom.ddScreenMp,
    host: dom.ddScreenHost,
    garage: dom.ddScreenGarage,
    chassis: dom.ddScreenChassis,
    repaint: dom.ddScreenRepaint,
    lost: dom.ddScreenLost,
    options: dom.ddScreenOptions,
  };
  for (const [key, el] of Object.entries(screens)) {
    if (el) el.hidden = key !== screenName;
  }
  if (dom.ddQuickMode && dom.modeSelect) dom.ddQuickMode.value = dom.modeSelect.value;
  if (dom.ddMpMode && dom.modeSelect) dom.ddMpMode.value = dom.modeSelect.value;
  if (screenName === "mp") refreshLobbyRooms();
  if (screenName === "host") {
    if (dom.hostCallsign && !dom.hostCallsign.value) dom.hostCallsign.value = dom.ddMpName?.value || shell.mpName;
    if (dom.hostName && !dom.hostName.value) dom.hostName.value = `${dom.hostCallsign?.value || shell.mpName}'s Game`;
    if (dom.hostErr) dom.hostErr.textContent = "";
  }
  if (screenName === "instant") renderInstantActionPresets();
  if (screenName === "garage") shell.tetris?.renderCustomizer();
  if (screenName === "chassis") shell.tetris?.renderChassisScreen();
  if (screenName === "repaint") shell.tetris?.renderRepaintScreen();
  syncTouchControlsVisibility();
}

function hideDynaDyne() {
  if (dom.ddOverlay) dom.ddOverlay.hidden = true;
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
    for (const id of shell.mpBotNames.keys()) {
      if (!isRoomBot(id)) shell.mpBotNames.delete(id);
    }
  }
  if (dom.ddMpAiBots) dom.ddMpAiBots.value = String(shell.mpAiBots);
  if (dom.ddMpAiDiff) dom.ddMpAiDiff.value = String(shell.mpAiDifficulty);
  shell.wasm?.set_mp_ai_config?.(shell.mpAiBots, shell.mpAiDifficulty, isMpHost());
}

function sendMpMatch(arena, mode, bots = shell.mpAiBots, difficulty = shell.mpAiDifficulty) {
  if (!isMpHost() || shell.mpWs?.readyState !== WebSocket.OPEN) return;
  shell.mpWs.send(JSON.stringify({
    type: "set_match", arena, mode, ai_bots: bots, ai_difficulty: difficulty,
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
      `<div style="color:var(--amber);font-weight:700;margin-bottom:3px;">${escapeHtml(r.name)}${r.has_password ? " [LOCKED]" : ""}</div>` +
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
  const clamped = Math.max(1, Math.min(4, Number(team) || 1));
  shell.mpTeam = clamped;
  const val = String(clamped);
  if (dom.teamSelect && dom.teamSelect.value !== val) dom.teamSelect.value = val;
  if (dom.ddMpTeam && dom.ddMpTeam.value !== val) dom.ddMpTeam.value = val;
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
  if (dom.ddResultStatus) dom.ddResultStatus.textContent = "";
}

function resolveResultDriverName(entry) {
  if (entry?.name) return entry.name;
  if (entry?.player_name) return entry.player_name;
  const vid = entry?.vid ?? entry?.vehicle_id;
  if (vid != null) {
    if (vid === shell.mpPeerId || vid === 0) return shell.mpName;
    if (isRoomBot(vid)) return shell.mpBotNames.get(vid) || `AI #${vid - FIRST_BOT_ID + 1}`;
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

  const sortedScores = [...rawScores].sort((a, b) => {
    if (mode === "race") {
      return (b.laps || 0) - (a.laps || 0) || (b.next_checkpoint || 0) - (a.next_checkpoint || 0) || (b.score || 0) - (a.score || 0);
    }
    if (mode === "scored") {
      return (b.cash || 0) - (a.cash || 0) || (b.score || 0) - (a.score || 0);
    }
    if (mode === "potato") {
      return (b.wins || 0) - (a.wins || 0) || (a.losses || 0) - (b.losses || 0) || (b.score || 0) - (a.score || 0);
    }
    return (b.score || 0) - (a.score || 0) || (b.kills || 0) - (a.kills || 0);
  });

  if (dom.ddResultMeta) {
    const gname = shell.mpRoomName || arena;
    dom.ddResultMeta.textContent = `${gname}'s Game Results · ${(MODE_LABELS[mode] || mode).toUpperCase()} (${arena})`;
  }

  let winnerText = "";
  if (payload.winner_name) {
    winnerText = `Winner: ${payload.winner_name}`;
  } else if (Number(payload.winner_team) >= 1 && Number(payload.winner_team) <= 4) {
    winnerText = `Winner: ${teamMeta(payload.winner_team).label} Team`;
  } else if (mode === "ctt") {
    let bestScore = -1;
    let bestTeams = [];
    for (let t = 1; t <= 4; t += 1) {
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
    }
  } else if (sortedScores.length) {
    winnerText = `Winner: ${resolveResultDriverName(sortedScores[0])}`;
  }
  if (!winnerText) {
    const cleanBanner = String(payload.banner || "").replace(/^MATCH OVER\s*\|?\s*/i, "").trim();
    winnerText = cleanBanner || "MATCH OVER";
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
            cells.push(
              element("td", `$${Number(s.cash || 0).toLocaleString()}`),
              element("td", `${s.kills || 0} / ${s.deaths || 0}`),
            );
          } else if (mode === "potato") {
            cells.push(
              element("td", String(s.wins || 0)),
              element("td", String(s.losses || 0)),
              element("td", String(s.carries || 0)),
            );
          } else if (mode === "ctt") {
            cells.push(
              element("td", String(s.score || 0)),
              element("td", `${s.catches || 0} / ${s.saves || 0}`),
              element("td", `${s.kills || 0} / ${s.deaths || 0}`),
            );
          } else {
            cells.push(
              element("td", String(s.score || 0)),
              element("td", `${s.kills || 0} / ${s.deaths || 0}`),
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

function switchArena(id) {
  if (!id) return;
  hideMatchResult();
  const url = new URL(location.href);
  url.searchParams.set("level", id);
  history.replaceState(null, "", url);
  renderArenaSelect();
  dom.canvas.focus();
  shell.wasm?.switch_arena(id);
  startArenaMusic(id);
  sendMpMatch(id, dom.modeSelect?.value || "ctt");
}

function trackNumberForArena(arenaId) {
  const found = shell.arenas.find((a) => a.id === arenaId);
  const raw = found?.music_track;
  if (Number.isInteger(raw) && raw >= 2 && raw <= 11) return raw;
  // Exact retail m01..m15.msa Music_Track values (verified from i82.zfs)
  const fallback = {
    m01: 5, m02: 6, m03: 2, m04: 4, m05: 9, m06: 3, m07: 10, m08: 7,
    m09: 4, m10: 8, m11: 2, m12: 3, m13: 10, m14: 10, m15: 5,
  };
  return fallback[arenaId] ?? 2;
}

async function startArenaMusic(arenaId) {
  if (!shell.local && !shell.hosted) return;
  const trackNum = trackNumberForArena(arenaId);
  const trackFile = `track${String(trackNum).padStart(2, "0")}.ogg`;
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
  if (!shell.musicMuted && shell.musicAudio.src) {
    shell.musicAudio.play().catch(() => {});
  }
  updateMusicButton();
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
    stopLoopVoice("weaponLoop");
    stopLoopVoice("roadNoise");
    stopLoopVoice("ambient");
    stopLoopVoice("siren");
  }
  if (dom.ddAudioPill) dom.ddAudioPill.textContent = muted ? "MUTED" : "ON";
  shell.wasm?.set_audio_muted(muted);
  updateMusicButton();
}

async function launchLostFeaturesMod() {
  const statusEl = document.getElementById("lost-status");
  const vdf = document.getElementById("lost-vehicle")?.value || "ufogen01.vdf";
  let arena = document.getElementById("lost-arena")?.value || "m07a";
  const mode = document.getElementById("lost-mode")?.value || "killfest";
  const bots = Math.max(0, Math.min(7, Number(document.getElementById("lost-bots")?.value ?? 3)));
  const restoreAudio = Boolean(document.getElementById("lost-opt-audio")?.checked ?? true);

  shell.lostFeaturesActive = true;
  shell.wasm?.set_lost_features_mode?.(restoreAudio);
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
        const patched = baseText
          .replace(/Terrain_File\s*:\s*[^\r\n]+/i, "Terrain_File: m07a.mrm")
          .replace(
            /Mission_Description\s*:\s*[^\r\n]+/i,
            'Mission_Description: "Lost Terrain: Construction Site Alt (m07a.mrm)"',
          );
        const bytes = new TextEncoder().encode(patched);
        addOverlayFile("m07a.msa", bytes);
      } else {
        arena = "m10";
      }
    } catch {
      arena = "m10";
    }
  }

  if (dom.modeSelect) dom.modeSelect.value = mode;
  shell.wasm?.set_game_mode?.(mode);
  shell.wasm?.set_team_count?.(0);
  shell.wasm?.set_solo_ai_config?.(bots, 1);
  if (arena) switchArena(arena);
  shell.wasm?.set_player_vehicle?.(vdf);
  if (statusEl) {
    statusEl.textContent = `Lost Features active: ${vdf} on ${arena}.msa (${restoreAudio ? "cut DLL audio + wfx_burn ON" : "strict stock audio"})`;
  }
  hideDynaDyne();
}

function toggleMultiplayer(opts = null) {
  shell.lostFeaturesActive = false;
  shell.wasm?.set_lost_features_mode?.(false);
  if (shell.mpWs && !opts) {
    leaveMultiplayer();
    return;
  }
  if (shell.mpWs) leaveMultiplayer();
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
        custom_vdf: shell.tetris ? shell.tetris.buildVdfText() : undefined,
        paint: shell.tetris?.state?.paint || undefined,
      }),
    );
    dom.mpToggle.textContent = "Leave MP";
    shell.wasm?.set_mp_status(`MP: ${shell.mpRoomName.toUpperCase()}`);
    renderMpRoster();
    refreshLobbyRooms();
    shell.mpSentVdfHash = "";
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
          const vdfTxt = shell.tetris ? shell.tetris.buildVdfText() : "";
          const sendVdf = vdfTxt && vdfTxt !== shell.mpSentVdfHash ? vdfTxt : undefined;
          if (sendVdf) shell.mpSentVdfHash = vdfTxt;
          const paint = shell.tetris?.state?.paint || pose.paint || "";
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
                showMatchResult(ev);
              }
              if (shell.mpPeerId && shell.mpPeerId === shell.mpHostPeerId) {
                ws.send(JSON.stringify(ev));
              }
            } else if (ev.type === "match_over" || ev.type === "match_ended") {
              if (!shell.matchOverShown) showMatchResult(ev);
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
      const prev = shell.mpPeers.get(peer.peer_id) || {};
      const merged = {
        ...prev,
        ...peer,
        peer_id: peer.peer_id,
        name: peer.name || prev.name || `Driver-${peer.peer_id}`,
        team: typeof peer.team === "number" ? peer.team : (prev.team ?? 2),
        vehicle: peer.vehicle || prev.vehicle || "litstock.vdf",
        paint: peer.paint || prev.paint || "",
        pos: peer.pos || prev.pos || [2048, 10, 2048],
        rot: peer.rot || prev.rot || [0, 0, 0, 1],
        vel: peer.vel || prev.vel || [0, 0, 0],
        ping_ms: typeof peer.ping_ms === "number" ? peer.ping_ms : (prev.ping_ms || 0),
        ready: typeof peer.ready === "boolean" ? peer.ready : Boolean(prev.ready),
      };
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
      if (bot) return;
      if (merged.custom_vdf && shell.mpPeerVdfs?.get(merged.peer_id) !== merged.custom_vdf) {
        if (!shell.mpPeerVdfs) shell.mpPeerVdfs = new Map();
        shell.mpPeerVdfs.set(merged.peer_id, merged.custom_vdf);
        shell.wasm?.apply_remote_custom_vdf?.(merged.peer_id, merged.custom_vdf);
      }
      shell.wasm?.set_mp_status(`MP: ${shell.mpPeers.size + 1} PLAYERS`);
      renderMpRoster();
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
      if (!isMpHost()) {
        for (const bot of msg.bots || []) {
          if (isRoomBot(bot.peer_id)) upsert(bot, true);
        }
      }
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
        appendLobbyChat("System", "You are now the authoritative room host.");
      }
      renderMpRoster();
      if (shell.matchOverShown) updateMatchResultControls();
    } else if (msg.type === "peer_joined" || msg.type === "peer_state") {
      upsert(msg.peer);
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
        showMatchResult(msg);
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
      shell.mpPeers.delete(msg.peer_id);
      shell.mpPeerVdfs?.delete(msg.peer_id);
      shell.wasm?.remove_remote_peer(msg.peer_id);
      shell.wasm?.set_mp_status(`MP: ${shell.mpPeers.size + 1} PLAYERS`);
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
        const rttTag = ` · ${shell.mpRttMs}ms`;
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
        startArenaMusic(targetArena);
      }
      renderMpRoster();
      appendLobbyChat("System", "Host launched the match — rolling out!");
      dom.canvas?.focus();
    } else if (msg.type === "kicked") {
      if (msg.peer_id === shell.mpPeerId) {
        const reason = msg.reason || "The host has kicked you from the game.";
        if (dom.ddMpErr) dom.ddMpErr.textContent = reason;
        appendLobbyChat("System", reason);
        showDynaDyne("mp");
        leaveMultiplayer();
      }
    } else if (msg.type === "chat") {
      if (msg.channel === "team") {
        if (msg.team && msg.team === shell.mpTeam) {
          appendLobbyChat(`[TEAM] ${msg.from || msg.name || "Driver"}`, msg.text || "");
        }
      } else {
        appendLobbyChat(msg.from || msg.name || "Driver", msg.text || "");
      }
    }
  });

  const disconnect = () => {
    if (shell.mpWs === ws) leaveMultiplayer();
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
  if (shell.mpPeerId != null) shell.wasm?.set_mp_peer_id?.(0);
  shell.mpBotNames.clear();
  shell.mpAiBots = 0;
  shell.mpAiDifficulty = 1;
  shell.mpMaxPlayers = 8;
  shell.mpTeamCount = 0;
  shell.mpPeerId = null;
  shell.mpHostPeerId = null;
  shell.mpReady = false;
  shell.mpRoomRules = null;
  shell.tetris?.setRoomRules?.(null);
  if (dom.mpToggle) dom.mpToggle.textContent = "Join MP";
  shell.wasm?.set_mp_status("SOLO + BOTS");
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
          } else if (ev.type === "mode_sync" && ev.match_over && !shell.matchOverShown) {
            showMatchResult(ev);
          } else if ((ev.type === "match_over" || ev.type === "match_ended") && !shell.matchOverShown) {
            showMatchResult(ev);
          }
        }
      } catch {}
    }
    if (!shell.matchOverShown && shell.wasm.get_match_result_json) {
      try {
        const resRaw = shell.wasm.get_match_result_json();
        if (resRaw) {
          const parsed = JSON.parse(resRaw);
          if (parsed?.match_over) showMatchResult(parsed);
        }
      } catch {}
    }
  }, 250);
}

async function startClient() {
  try {
    shell.wasm = await import(new URL("./pkg/i82_client.js", location.href).href);
    await shell.wasm.default();
    shell.wasm.set_rear_view_mirror?.(shell.rearViewMirror);
  } catch (err) {
    showFatal(
      "The WebAssembly client did not start.",
      err,
      "Run scripts/build-web.sh to (re)build web/pkg, then reload this page.",
    );
    return;
  }
  dom.boot.hidden = true;
  dom.fatal.hidden = true;
  if (shell.mpPeerId != null) {
    shell.wasm?.set_mp_peer_id?.(shell.mpPeerId);
    syncMpAi();
  }
  for (const [name, bytes] of shell.queuedOverlay.splice(0)) addOverlayFile(name, bytes);
  startSoloEventPoll();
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
          for (const member of await readZfsDirectory(archive)) {
            add(member.name, PRIORITY.zfsMember, { archive, offset: member.offset, size: member.size });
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
  await prewarmLocalUiAssets();
  applyDynaDyneSkins();
  renderAssetSource();
  await loadArenas();
  if (shell.wasm) switchArena(currentArenaId());
  else await startClient();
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

function clearGamepadInput() {
  if (gamepadState.activeSent) {
    shell.wasm?.set_gamepad_input?.(0, 0, 0, false, false, false);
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
  if (anyActive || (gamepadState.activeSent && !isTouchInputActive())) {
    shell.wasm.set_gamepad_input?.(throttle, brake, steer, handbrake, fire, useSpecial);
    gamepadState.activeSent = anyActive;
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
  const anyActive = throttle > 0 || brake > 0 || Math.abs(steer) > 0.01 || handbrake || fire || useSpecial;
  if (anyActive || touchState.activeSent) {
    shell.wasm.set_gamepad_input?.(throttle, brake, steer, handbrake, fire, useSpecial);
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
        try { localStorage.setItem("i82_rear_view_mirror_v1", next ? "1" : "0"); } catch {}
        const chk = document.getElementById("opt-rear-mirror");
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
  dom.arenaSelect.addEventListener("change", () => switchArena(dom.arenaSelect.value));
  dom.modeSelect.addEventListener("change", () => {
    const mode = dom.modeSelect.value;
    shell.wasm?.set_game_mode(mode);
    dom.canvas.focus();
    sendMpMatch(currentArenaId(), mode);
  });
  dom.menuToggle.addEventListener("click", () => {
    if (dom.ddOverlay.hidden) showDynaDyne("main");
    else hideDynaDyne();
  });
  if (dom.ddMpName) dom.ddMpName.value = shell.mpName;
  document.querySelectorAll("[data-dd-nav]").forEach((btn) => {
    btn.addEventListener("click", () => showDynaDyne(btn.dataset.ddNav));
  });
  document.querySelectorAll("[data-dd-action]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const act = btn.dataset.ddAction;
      if (act === "resume") hideDynaDyne();
      else if (act === "toggle-audio") setMuted(!shell.musicMuted);
      else if (act === "play-poetry") playTaurusPoetry();
      else if (act === "pick-folder") pickLocalFolder();
      else if (act === "launch-lost") {
        launchLostFeaturesMod();
      } else if (act === "launch-quick") {
        shell.lostFeaturesActive = false;
        shell.wasm?.set_lost_features_mode?.(false);
        const a = dom.ddQuickArena?.value;
        const rawMode = dom.ddQuickMode?.value;
        const m = rawMode === "team_killfest" ? "killfest" : rawMode;
        const teamCount = rawMode === "team_killfest" ? 2 : 0;
        const bots = Math.max(0, Math.min(7, Number(dom.ddQuickBots?.value ?? 3)));
        const skill = Math.max(0, Math.min(2, Number(dom.ddQuickSkill?.value ?? 1)));
        if (m && dom.modeSelect) {
          dom.modeSelect.value = m;
          shell.wasm?.set_game_mode(m);
        }
        shell.wasm?.set_team_count?.(teamCount);
        shell.wasm?.set_solo_ai_config?.(bots, skill);
        if (a && a !== currentArenaId()) switchArena(a);
        if (shell.tetris && shell.wasm?.apply_custom_vdf) {
          shell.wasm.apply_custom_vdf(shell.tetris.buildVdfText());
        }
        hideDynaDyne();
      }
    });
  });
  dom.ddQuickArena?.addEventListener("change", renderInstantActionPresets);
  dom.ddQuickMode?.addEventListener("change", renderInstantActionPresets);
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
  dom.ddMpJoinGo?.addEventListener("click", () => {
    const selected = shell.mpRoomsList.find((r) => r.room === shell.mpSelectedRoomId) || shell.mpRoomsList[0];
    if (!selected) {
      if (dom.ddMpErr) dom.ddMpErr.textContent = "Pick a game or click Create Game.";
      return;
    }
    if (shell.tetris && shell.wasm?.apply_custom_vdf) {
      shell.wasm.apply_custom_vdf(shell.tetris.buildVdfText());
    }
    toggleMultiplayer({
      room: selected.room,
      roomName: selected.name,
      arena: selected.arena,
      mode: selected.mode,
      password: dom.ddMpJoinPw?.value || "",
      name: dom.ddMpName?.value || shell.mpName,
    });
    hideDynaDyne();
  });
  dom.hostLaunchBtn?.addEventListener("click", async () => {
    const gname = (dom.hostName?.value || "").trim();
    if (!gname) {
      if (dom.hostErr) dom.hostErr.textContent = "Please enter a Game Name.";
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
    const maxPlayers = Math.min(8, Math.max(2, Number(dom.hostMaxPlayers?.value || 8)));
    const timeLimitMin = Number(dom.hostTimeLimit?.value || 0);
    const conditionLimit = Math.min(999, Math.max(0, Number(dom.hostConditionLimit?.value || 0)));
    const potatoTimerSec = Number(dom.hostPotatoTimer?.value || 60);
    const maxValue = Number(dom.hostMaxValue?.value || 0);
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
      if (shell.tetris && shell.wasm?.apply_custom_vdf) {
        shell.wasm.apply_custom_vdf(shell.tetris.buildVdfText());
      }
      toggleMultiplayer({
        room: created.room,
        roomName: created.name,
        description,
        password,
        maxPlayers,
        arena,
        mode,
        name: callsign,
      });
      hideDynaDyne();
    } catch (e) {
      if (dom.hostErr) dom.hostErr.textContent = String(e);
    }
  });
  const sendChat = () => {
    const raw = dom.ddChatInput?.value.trim();
    if (!raw) return;
    dom.ddChatInput.value = "";
    if (shell.mpWs?.readyState === WebSocket.OPEN) {
      const isTeam = /^\/t\s+/i.test(raw);
      const text = isTeam ? raw.replace(/^\/t\s+/i, "") : raw;
      shell.mpWs.send(JSON.stringify({ type: "chat", text, channel: isTeam ? "team" : "all" }));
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
    if (shell.musicAudio) shell.musicAudio.volume = Math.max(0, Math.min(1, v));
  });
  bindVolSlider("opt-vol-vo", "opt-vol-vo-lbl", "volVo", 85, (v) => {
    if (shell.voAudio) shell.voAudio.volume = Math.max(0, Math.min(1, v));
    if (shell.poetryAudio) shell.poetryAudio.volume = Math.max(0, Math.min(1, v));
  });

  // Wave 48B: Optional Enhanced Graphics Mode (Classic 1999 1:1 default vs Enhanced)
  const gfxPreset = document.getElementById("opt-gfx-preset");
  const gfxUpscale = document.getElementById("opt-gfx-upscale");
  const gfxAniso = document.getElementById("opt-gfx-aniso");
  const gfxLighting = document.getElementById("opt-gfx-lighting");
  const gfxExtFog = document.getElementById("opt-gfx-extfog");
  const readGfxFlag = (k, def) => {
    const v = localStorage.getItem(k);
    return v === null ? def : v === "1";
  };
  const mirrorToggle = document.getElementById("opt-rear-view-mirror");
  shell.rearViewMirror = readGfxFlag("i82_rear_view_mirror", true);
  mirrorToggle.checked = shell.rearViewMirror;
  const setRearViewMirror = (enabled) => {
    shell.rearViewMirror = enabled;
    mirrorToggle.checked = enabled;
    localStorage.setItem("i82_rear_view_mirror", enabled ? "1" : "0");
    shell.wasm?.set_rear_view_mirror?.(enabled);
  };
  mirrorToggle.addEventListener("change", () => setRearViewMirror(mirrorToggle.checked));

  shell.gfxOpts = {
    upscale: readGfxFlag("i82_gfx_upscale", false),
    aniso: readGfxFlag("i82_gfx_aniso", false),
    lighting: readGfxFlag("i82_gfx_lighting", false),
    extFog: readGfxFlag("i82_gfx_extfog", true),
  };
  const syncGfxUiFromState = () => {
    const g = shell.gfxOpts;
    if (gfxUpscale) gfxUpscale.checked = g.upscale;
    if (gfxAniso) gfxAniso.checked = g.aniso;
    if (gfxLighting) gfxLighting.checked = g.lighting;
    if (gfxExtFog) gfxExtFog.checked = g.extFog;
    if (gfxPreset) {
      if (!g.upscale && !g.aniso && !g.lighting && g.extFog) gfxPreset.value = "classic";
      else if (g.upscale && g.aniso && g.lighting && g.extFog) gfxPreset.value = "enhanced";
      else gfxPreset.value = "custom";
    }
  };
  const pushGfxOpts = () => {
    const g = shell.gfxOpts;
    localStorage.setItem("i82_gfx_upscale", g.upscale ? "1" : "0");
    localStorage.setItem("i82_gfx_aniso", g.aniso ? "1" : "0");
    localStorage.setItem("i82_gfx_lighting", g.lighting ? "1" : "0");
    localStorage.setItem("i82_gfx_extfog", g.extFog ? "1" : "0");
    shell.wasm?.set_graphics_options?.(g.upscale, g.aniso, g.lighting, g.extFog);
  };
  shell.pushGfxOpts = pushGfxOpts;
  syncGfxUiFromState();
  gfxPreset?.addEventListener("change", () => {
    if (gfxPreset.value === "classic") {
      shell.gfxOpts = { upscale: false, aniso: false, lighting: false, extFog: true };
    } else if (gfxPreset.value === "enhanced") {
      shell.gfxOpts = { upscale: true, aniso: true, lighting: true, extFog: true };
    }
    syncGfxUiFromState();
    pushGfxOpts();
  });
  for (const [el, field] of [
    [gfxUpscale, "upscale"],
    [gfxAniso, "aniso"],
    [gfxLighting, "lighting"],
    [gfxExtFog, "extFog"],
  ]) {
    el?.addEventListener("change", () => {
      shell.gfxOpts[field] = Boolean(el.checked);
      syncGfxUiFromState();
      pushGfxOpts();
    });
  }

  dom.ingameChatInput?.addEventListener("keydown", (e) => {
    e.stopPropagation();
    if (e.key === "Enter") {
      e.preventDefault();
      const raw = dom.ingameChatInput.value.trim();
      dom.ingameChatInput.value = "";
      if (dom.ingameChatBar) dom.ingameChatBar.hidden = true;
      dom.canvas.focus();
      if (raw) {
        const isTeam = /^\/t\s+/i.test(raw);
        const text = isTeam ? raw.replace(/^\/t\s+/i, "") : raw;
        if (shell.mpWs?.readyState === WebSocket.OPEN) {
          shell.mpWs.send(JSON.stringify({ type: "chat", text, channel: isTeam ? "team" : "all" }));
        } else {
          appendLobbyChat(shell.mpName, text);
        }
      }
    } else if (e.key === "Escape") {
      e.preventDefault();
      dom.ingameChatInput.value = "";
      if (dom.ingameChatBar) dom.ingameChatBar.hidden = true;
      dom.canvas.focus();
    }
  });
  // Wave 49B: Optional Lost Features ride unlock in top-bar Ride picker (OFF by default for 1:1 stock mode)
  const LOST_PICKER_RIDES = [
    ["ufogen01.vdf", "[LOST] UFO (Hover Aircraft + eufo.wav)"],
    ["helgen01.vdf", "[LOST] Attack Helicopter (Hover Aircraft)"],
    ["rbtgen01.vdf", "[LOST] '82rina Giant Boss Robot"],
    ["t07rank.vdf", "[LOST] Rank's Rig ('80 MoleMaster Drill)"],
    ["bnkgen01.vdf", "[LOST] Area 49 Armored Turret Bunker"],
    ["t24bnkr.vdf", "[LOST] Police Armored Turret Bunker"],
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
  }
  window.__i82SyncLostRides = syncLostRidesInPicker;
  document.getElementById("lost-opt-unlock")?.addEventListener("change", (e) => {
    localStorage.setItem("i82_lost_unlock", e.target.checked ? "1" : "0");
    syncLostRidesInPicker();
  });
  syncLostRidesInPicker();

  dom.vehicleSelect.addEventListener("change", () => {
    shell.selectedGarageVdf = dom.vehicleSelect.value;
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
      if (!shell.musicMuted && (!shell.musicAudio || !shell.musicAudio.src || shell.musicAudio.paused)) {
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
      else hideDynaDyne();
      return;
    }
    if (!dom.ddOverlay.hidden) return;
    if (dom.ddMatchResult && !dom.ddMatchResult.hidden) return;
    if (dom.ingameChatBar && !dom.ingameChatBar.hidden) return;
    if (event.code === "Enter" && document.activeElement === dom.canvas && dom.ingameChatBar && dom.ingameChatInput) {
      event.preventDefault();
      dom.ingameChatBar.hidden = false;
      dom.ingameChatInput.focus();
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
  if (shell.hosted) {
    applyDynaDyneSkins();
    showDynaDyne("main");
    await loadVehiclesCatalog().catch(() => {});
  }
  if (shell.hosted || shell.local) {
    await startClient();
    if (dom.ddMainStatus) dom.ddMainStatus.textContent = "ARENA READY — PRESS ESC OR DRIVE NOW";
    if (shell.pendingCustomVdf && shell.wasm?.apply_custom_vdf) {
      shell.wasm.apply_custom_vdf(shell.pendingCustomVdf);
    }
    shell.pushGfxOpts?.();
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
