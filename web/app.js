import init, * as wasm from "./pkg/i82_client.js";

const canvas = document.getElementById("i82-canvas");
const splash = document.getElementById("boot-splash");
const bootStatus = document.getElementById("boot-status");
const mobileOverlay = document.getElementById("mobile-controls");
const dirInput = document.getElementById("file-picker-dir");
const msaInput = document.getElementById("file-picker-msa");

const isTouchDevice =
  window.matchMedia?.("(pointer: coarse)").matches ||
  "ontouchstart" in window ||
  navigator.maxTouchPoints > 0;

let audioCtx = null;
const wavCache = new Map();
let musicEl = null;
let currentTrack = 0;

function ensureAudioContext() {
  if (!audioCtx) {
    const Ctx = window.AudioContext || window.webkitAudioContext;
    if (Ctx) audioCtx = new Ctx();
  }
  if (audioCtx?.state === "suspended") {
    audioCtx.resume().catch(() => {});
  }
}

window.addEventListener("pointerdown", () => {
  ensureAudioContext();
  canvas?.focus({ preventScroll: true });
}, { passive: true });
window.addEventListener("keydown", (e) => {
  ensureAudioContext();
  if (e.key === "Escape" && !e.repeat) {
    e.preventDefault();
    e.stopPropagation();
    wasm.press_shell_escape?.();
  }
}, { capture: true });

async function playOneShotWav(wav, volume = 0.85) {
  if (!audioCtx || audioCtx.state !== "running" || !wav) return;
  const key = wav.trim().toLowerCase();
  if (!key) return;
  try {
    let buf = wavCache.get(key);
    if (!buf) {
      let resp = await fetch(`/assets/file/${encodeURIComponent(key)}`);
      if (!resp.ok) resp = await fetch(`/assets/vo/${encodeURIComponent(key)}`);
      if (!resp.ok) return;
      const arr = await resp.arrayBuffer();
      buf = await audioCtx.decodeAudioData(arr);
      wavCache.set(key, buf);
    }
    const src = audioCtx.createBufferSource();
    const gain = audioCtx.createGain();
    src.buffer = buf;
    gain.gain.value = Math.max(0, Math.min(1, volume));
    src.connect(gain);
    gain.connect(audioCtx.destination);
    src.start(0);
  } catch {
  }
}

function syncMusicTrack(trackNum, muted) {
  if (!trackNum || trackNum <= 0 || muted) {
    if (musicEl && !musicEl.paused) musicEl.pause();
    return;
  }
  const num = String(trackNum).padStart(2, "0");
  if (currentTrack !== trackNum || !musicEl) {
    currentTrack = trackNum;
    if (musicEl) musicEl.pause();
    musicEl = new Audio(`/assets/file/Track${num}.ogg`);
    musicEl.loop = true;
    musicEl.volume = 0.35;
  }
  if (audioCtx?.state === "running" && musicEl.paused) {
    musicEl.play().catch(() => {});
  }
}

async function mountDirectoryHandle(dirHandle) {
  let count = 0;
  async function walk(handle) {
    for await (const [, entry] of handle.entries()) {
      if (entry.kind === "file") {
        const file = await entry.getFile();
        const low = file.name.toLowerCase();
        if (/\.(msa|mrm|stf|sbx|six|vdf|cdf|wdf|def|txt|cfg|rim|tga|bmp|wav|zfs|vol|ldl)$/.test(low)) {
          const bytes = new Uint8Array(await file.arrayBuffer());
          wasm.load_overlay_file(file.name, bytes);
          count++;
        }
      } else if (entry.kind === "directory") {
        await walk(entry);
      }
    }
  }
  await walk(dirHandle);
  if (count > 0) wasm.refresh_shell_catalog?.();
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
  for (const f of files) {
    const bytes = new Uint8Array(await f.arrayBuffer());
    wasm.load_overlay_file(f.name, bytes);
  }
  if (files.length > 0) wasm.refresh_shell_catalog?.();
  dirInput.value = "";
});

msaInput?.addEventListener("change", async () => {
  const file = msaInput.files?.[0];
  if (!file) return;
  const bytes = new Uint8Array(await file.arrayBuffer());
  wasm.load_overlay_file(file.name, bytes);
  wasm.refresh_shell_catalog?.();
  wasm.switch_arena(file.name);
  msaInput.value = "";
});

const touch = { steer: 0, gas: 0, brake: 0, fire: false, spec: false, active: false };

function bindMobileControls() {
  if (!isTouchDevice) return;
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

  const bindHold = (id, onChange) => {
    const el = document.getElementById(id);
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
    el.addEventListener("pointerup", () => set(false));
    el.addEventListener("pointercancel", () => set(false));
  };
  bindHold("mc-gas", (v) => (touch.gas = v ? 1 : 0));
  bindHold("mc-brake", (v) => (touch.brake = v ? 1 : 0));
  bindHold("mc-fire", (v) => (touch.fire = v));
  bindHold("mc-spec", (v) => (touch.spec = v));

  document.getElementById("mc-menu").addEventListener("click", () => {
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
        }
      }
      const eventsRaw = wasm.drain_audio_events_json?.();
      if (eventsRaw && eventsRaw !== "[]") {
        for (const ev of JSON.parse(eventsRaw)) {
          if (ev?.wav) playOneShotWav(ev.wav, ev.vol ?? 0.85);
        }
      }
      const stateRaw = wasm.get_audio_state_json?.();
      if (stateRaw) {
        const st = JSON.parse(stateRaw);
        syncMusicTrack(st.music_track || 0, Boolean(st.muted));
      }
      const menuOpen = wasm.is_shell_menu_open?.() ?? false;
      mobileOverlay.classList.toggle("is-visible", isTouchDevice && !menuOpen);
      if (isTouchDevice && !menuOpen && touch.active) {
        wasm.set_gamepad_input?.(
          touch.gas,
          touch.brake,
          touch.steer,
          false,
          touch.fire,
          touch.spec,
          true,
        );
      }
    } catch {
    }
  }, 60);
}

async function main() {
  try {
    bindMobileControls();
    bootStatus.textContent = "Initializing Open82 WebAssembly...";
    await init();
    window.__open82Wasm = wasm;
    canvas.focus();
    splash.classList.add("is-hidden");
    startHostBridgeLoop();
  } catch (err) {
    bootStatus.textContent = `Boot error: ${err?.message || err}`;
    console.error(err);
  }
}

main();
