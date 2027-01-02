use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

#[cfg(not(target_arch = "wasm32"))]
use bevy::audio::{AudioPlayer, AudioSinkPlayback, PlaybackMode, PlaybackSettings, Volume};
use bevy::audio::{AudioSink, AudioSource};
use bevy::prelude::*;
use i82_sim::vehicle::TireAudio;
use i82_sim::weapons::{SimEvent, WeaponClass};
use i82_vfs::VfsProvider;

/// One playing world sound.
#[derive(Debug)]
struct PlayingCopy {
    started: f32,
    ends: f32,
    place: Option<Vec3>,
}

#[derive(Resource, Default)]
pub struct I82AudioBank {
    pub sources: HashMap<String, Handle<AudioSource>>,
    pub missing: HashSet<String>,
    pub muted: bool,
    pub music_paused: bool,
    /// When false (default), unshipped DLL WAV cues (`engndmg`/`trnsdmg`/`suspdmg`/`brakdmg`,
    /// `regencar`/`regenped`, `ppushcar`, `pmetwalk`/`picewalk`) stay silent matching retail 1999.
    /// Enabled only by the optional "Lost Features" showcase mod.
    pub lost_features_audio: bool,
    pub music_volume: f32,
    pub sfx_volume: f32,
    pub speech_volume: f32,
    pub active_engine_wav: Option<String>,
    pub active_skid_wav: Option<String>,
    pub active_road_wav: Option<String>,
    pub active_sticky_wav: Option<String>,
    pub active_weapon_loop_wav: Option<String>,
    pub active_music_track: Option<String>,
    /// The track played before this one, paused: closing the menu goes on where it was.
    pub parked_music: Option<(String, Entity)>,
    pub skid_spawned: bool,
    pub pending_skid_wav: Option<String>,
    pub pending_skid_timer: f32,
    pub pending_road_wav: Option<String>,
    pub pending_road_timer: f32,
    pub last_engine_pitch: f32,
    pub last_engine_vol: f32,
    pub last_skid_vol: f32,
    pub last_road_vol: f32,
    pub last_road_pitch: f32,
    pub last_sticky_vol: f32,
    pub last_played_time: HashMap<String, f32>,
    seconds: HashMap<String, f32>,
    copies: HashMap<String, Vec<PlayingCopy>>,
    /// 0x101eee89: a sound only starts within the map's view distance, in metres.
    pub hearing_limit: f32,
    /// Retail per-WAV volume overrides (`0.0..=1.0`) parsed from `master.vol`
    /// and the active level's `<level>.vol` (`Sound_Data { SoundName / SoundVolume }`).
    pub sound_volumes: HashMap<String, f32>,
}

impl I82AudioBank {
    /// The loops were turned down from outside (Pause, menu): the next update turns them up again.
    pub fn loops_silenced(&mut self) {
        self.last_engine_vol = -1.0;
        self.last_skid_vol = -1.0;
        self.last_road_vol = -1.0;
        self.last_sticky_vol = -1.0;
        self.active_weapon_loop_wav = None;
    }

    pub fn new() -> Self {
        Self {
            sources: HashMap::new(),
            missing: HashSet::new(),
            muted: false,
            music_paused: false,
            lost_features_audio: false,
            music_volume: 0.30,
            sfx_volume: 0.65,
            speech_volume: 0.65,
            active_engine_wav: None,
            active_skid_wav: None,
            active_road_wav: None,
            active_sticky_wav: None,
            active_weapon_loop_wav: None,
            active_music_track: None,
            parked_music: None,
            skid_spawned: false,
            pending_skid_wav: None,
            pending_skid_timer: 0.0,
            pending_road_wav: None,
            pending_road_timer: 0.0,
            last_engine_pitch: -1.0,
            last_engine_vol: -1.0,
            last_skid_vol: -1.0,
            last_road_vol: -1.0,
            last_road_pitch: -1.0,
            last_sticky_vol: -1.0,
            last_played_time: HashMap::new(),
            seconds: HashMap::new(),
            copies: HashMap::new(),
            hearing_limit: f32::INFINITY,
            sound_volumes: HashMap::new(),
        }
    }

    pub fn load_vol_overrides(&mut self, vfs: &dyn VfsProvider, level: &str) {
        self.sound_volumes.clear();
        if let Ok(bytes) = vfs.read_bytes("master.vol") {
            let text = String::from_utf8_lossy(&bytes);
            self.sound_volumes.extend(parse_vol_sound_volumes(&text));
            // 0x101bb54f asks for "Wpaidrop.wav" and the names are compared with their capitals,
            // so the sprayer never got its half volume.
            self.sound_volumes.remove("wpaidrop.wav");
        }
        let stem = level
            .trim()
            .trim_end_matches(".msa")
            .trim_end_matches(".MSA")
            .to_ascii_lowercase();
        if !stem.is_empty()
            && let Ok(bytes) = vfs.read_bytes(&format!("{stem}.vol"))
        {
            let text = String::from_utf8_lossy(&bytes);
            self.sound_volumes.extend(parse_vol_sound_volumes(&text));
        }
    }

    pub fn volume_scale(&self, wav: &str) -> f32 {
        let key = wav.trim().to_ascii_lowercase();
        self.sound_volumes.get(&key).copied().unwrap_or(1.0)
    }

    pub fn clear_missing(&mut self) {
        self.missing.clear();
    }

    pub fn load_or_get(
        &mut self,
        file_name: &str,
        vfs: &dyn VfsProvider,
        audio_assets: &mut Assets<AudioSource>,
    ) -> Option<Handle<AudioSource>> {
        let key = file_name.trim().to_ascii_lowercase();
        if key.is_empty() || self.missing.contains(&key) {
            return None;
        }
        if let Some(h) = self.sources.get(&key) {
            return Some(h.clone());
        }
        let Ok(raw_bytes) = vfs.read_bytes(&key) else {
            self.missing.insert(key);
            return None;
        };
        let bytes = transcode_ima_adpcm_wav_to_pcm16(&raw_bytes).unwrap_or(raw_bytes);
        self.seconds
            .insert(key.clone(), wav_seconds(&bytes).unwrap_or(0.0));
        let handle = audio_assets.add(AudioSource {
            bytes: Arc::from(bytes),
        });
        self.sources.insert(key, handle.clone());
        Some(handle)
    }

    pub fn allow_one_shot(&mut self, wav: &str, now_secs: f32, min_interval: f32) -> bool {
        let key = wav.trim().to_ascii_lowercase();
        if let Some(&prev) = self.last_played_time.get(&key)
            && now_secs - prev < min_interval
        {
            return false;
        }
        self.last_played_time.insert(key, now_secs);
        true
    }

    /// Whether a sound at `source` may start at all. Sounds without a place always may.
    pub fn in_earshot(&self, source: Option<Vec3>, listener: Vec3) -> bool {
        source.is_none_or(|s| s.distance_squared(listener) < self.hearing_limit.powi(2))
    }

    /// At most two copies of a file play at once (0x101eefae). `min_interval` holds back repeats
    /// from the same spot only, so that two crashes in one moment are both heard. The browser
    /// does not know the length of a file here and counts the copies in `app.js`. `speed` is how
    /// fast this copy plays.
    pub fn allow_copy(
        &mut self,
        wav: &str,
        place: Option<Vec3>,
        now_secs: f32,
        min_interval: f32,
        speed: f32,
    ) -> bool {
        const SAME_SPOT: f32 = 6.0;
        let key = wav.trim().to_ascii_lowercase();
        let seconds = self.seconds.get(&key).copied().unwrap_or(0.1);
        let copies = self.copies.entry(key).or_default();
        copies.retain(|c| now_secs < c.ends.max(c.started + min_interval));
        let repeat = copies.iter().any(|c| {
            now_secs - c.started < min_interval
                && match (c.place, place) {
                    (Some(a), Some(b)) => a.distance(b) < SAME_SPOT,
                    (a, b) => a.is_none() && b.is_none(),
                }
        });
        if repeat || copies.iter().filter(|c| now_secs < c.ends).count() >= 2 {
            return false;
        }
        copies.push(PlayingCopy {
            started: now_secs,
            ends: now_secs + seconds / speed.max(0.1),
            place,
        });
        true
    }
}

/// Parses retail `Sound_Data { SoundName: <file> SoundVolume: <0..=100> }` pairs
/// from Interstate '82 `.vol` files (`master.vol`, `t01.vol`..`t23.vol`).
pub fn parse_vol_sound_volumes(text: &str) -> HashMap<String, f32> {
    let mut out = HashMap::new();
    let mut in_sound_data = false;
    let mut depth = 0i32;
    let mut pending_name: Option<String> = None;

    for raw_line in text.lines() {
        let line = raw_line.split("//").next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let low = line.to_ascii_lowercase();
        if !in_sound_data {
            if low.starts_with("sound_data") {
                in_sound_data = true;
                depth = line.matches('{').count() as i32 - line.matches('}').count() as i32;
            }
            continue;
        }
        depth += line.matches('{').count() as i32;
        if let Some(rest) = line
            .strip_prefix("SoundName:")
            .or_else(|| line.strip_prefix("soundname:"))
        {
            let name = rest.trim().trim_matches('"').to_ascii_lowercase();
            if !name.is_empty() {
                pending_name = Some(name);
            }
        } else if let Some(rest) = line
            .strip_prefix("SoundVolume:")
            .or_else(|| line.strip_prefix("soundvolume:"))
            && let Ok(val) = rest.trim().parse::<f32>()
            && let Some(name) = pending_name.take()
        {
            out.insert(name, (val / 100.0).clamp(0.0, 1.0));
        }
        depth -= line.matches('}').count() as i32;
        if depth <= 0 && line.contains('}') {
            in_sound_data = false;
            pending_name = None;
        }
    }
    out
}

#[derive(Component)]
pub struct EngineAudioMarker;

#[derive(Component)]
pub struct SkidAudioMarker;

#[derive(Component)]
pub struct RoadNoiseAudioMarker;

#[derive(Component)]
pub struct StickyAudioMarker;

#[derive(Component)]
pub struct WeaponLoopAudioMarker;

#[derive(Component)]
pub struct MusicAudioMarker;

/// Tag for native desktop looping world voices (map ambient, local/remote police sirens,
/// nearby non-player engines, vehicle fire/stall loops, and secondary linked weapon loops).
#[derive(Component, Clone, Debug)]
pub struct NativeWorldLoopMarker {
    pub key: String,
    pub wav: String,
    #[cfg(not(target_arch = "wasm32"))]
    dial: Option<stereo::PanDial>,
}

/// Desired state of one looping world voice on native desktop.
#[derive(Clone, Debug)]
pub struct WorldLoopVoice {
    pub key: String,
    pub wav: String,
    pub pitch: f32,
    pub vol: f32,
    /// -1 left to 1 right; `None` for a sound without a place, which keeps its own channels.
    pub pan: Option<f32>,
}

/// Decode Microsoft IMA ADPCM (`wFormatTag == 17`) WAVs (used by all 589 retail
/// `Data/VO/*.wav` clips including Taurus poetry and Arena Announcer) into standard
/// 16-bit PCM WAV bytes playable by both native rodio and browser Web Audio API.
pub fn transcode_ima_adpcm_wav_to_pcm16(wav: &[u8]) -> Option<Vec<u8>> {
    if wav.len() < 44 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return None;
    }
    let mut pos = 12usize;
    let mut fmt_tag = 0u16;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut block_align = 0u16;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= wav.len() {
        let id = &wav[pos..pos + 4];
        let sz = u32::from_le_bytes(wav[pos + 4..pos + 8].try_into().ok()?) as usize;
        let body_start = pos + 8;
        let body_end = body_start.saturating_add(sz).min(wav.len());
        if id == b"fmt " && body_end - body_start >= 16 {
            let b = &wav[body_start..body_end];
            fmt_tag = u16::from_le_bytes([b[0], b[1]]);
            channels = u16::from_le_bytes([b[2], b[3]]);
            sample_rate = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
            block_align = u16::from_le_bytes([b[12], b[13]]);
        } else if id == b"data" {
            data_slice = Some(&wav[body_start..body_end]);
        }
        pos = body_end + (sz & 1);
    }

    if fmt_tag != 17 || channels != 1 || block_align < 4 || sample_rate == 0 {
        return None;
    }
    let data = data_slice?;

    const INDEX_TABLE: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];
    const STEP_TABLE: [i32; 89] = [
        7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60,
        66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371,
        408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878,
        2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845,
        8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086,
        29794, 32767,
    ];

    let ba = block_align as usize;
    let mut pcm: Vec<i16> = Vec::with_capacity((data.len() / ba) * ((ba - 4) * 2 + 1));
    let mut off = 0usize;
    while off + 4 <= data.len() {
        let block_end = (off + ba).min(data.len());
        let mut pred = i16::from_le_bytes([data[off], data[off + 1]]) as i32;
        let mut step_idx = (data[off + 2] as i32).clamp(0, 88);
        pcm.push(pred as i16);
        for &byte in &data[off + 4..block_end] {
            for nib in [byte & 0x0f, byte >> 4] {
                let step = STEP_TABLE[step_idx as usize];
                let mut diff = step >> 3;
                if (nib & 1) != 0 {
                    diff += step >> 2;
                }
                if (nib & 2) != 0 {
                    diff += step >> 1;
                }
                if (nib & 4) != 0 {
                    diff += step;
                }
                if (nib & 8) != 0 {
                    pred -= diff;
                } else {
                    pred += diff;
                }
                pred = pred.clamp(-32768, 32767);
                step_idx = (step_idx + INDEX_TABLE[nib as usize]).clamp(0, 88);
                pcm.push(pred as i16);
            }
        }
        off += ba;
    }

    let data_bytes = (pcm.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for s in pcm {
        out.extend_from_slice(&s.to_le_bytes());
    }
    Some(out)
}

pub fn is_looping_weapon_wav(wav: &str) -> bool {
    let low = wav.trim().to_ascii_lowercase();
    matches!(
        low.as_str(),
        "wlmgun.wav"
            // 0x101beb58, 0x101becef: what the machine guns really play, held while they fire.
            | "wmacfire.wav"
            | "whacfire.wav"
            | "wflamthr.wav"
            | "wcutlase.wav"
            | "wvulcan.wav"
            | "whmgun.wav"
            | "wpaispla.wav"
    )
}

pub fn surface_skid_wav(surface_name: Option<&str>) -> &'static str {
    let low = surface_name.unwrap_or("").to_ascii_lowercase();
    if low.contains("metal") || low.contains("steel") || low.contains("grate") {
        "tmetskid.wav"
    } else if low.contains("sand") {
        "tsanslid.wav"
    } else if low.contains("dirt") || low.contains("grass") || low.contains("gravel") {
        "tdirslid.wav"
    } else if low.contains("mud") {
        "tmudslid.wav"
    } else if low.contains("water") {
        "twatslid.wav"
    } else if low.contains("snow") {
        "tsnoslid.wav"
    } else if low.contains("ice") {
        "ticeslid.wav"
    } else {
        "tconskid.wav"
    }
}

pub fn surface_roll_wav(surface_name: Option<&str>) -> &'static str {
    let low = surface_name.unwrap_or("").to_ascii_lowercase();
    if low.contains("metal") || low.contains("steel") || low.contains("grate") {
        "tmetroll.wav"
    } else if low.contains("sand") {
        "tsanroll.wav"
    } else if low.contains("dirt") || low.contains("grass") || low.contains("gravel") {
        "tdirroll.wav"
    } else if low.contains("mud") {
        "tmudroll.wav"
    } else if low.contains("water") {
        "twatroll.wav"
    } else if low.contains("snow") {
        "tsnoroll.wav"
    } else if low.contains("ice") {
        "ticeroll.wav"
    } else {
        "tconroll.wav"
    }
}

/// Retail `SfcAudio.def` `Impact` mapping: Water maps to `tsnoimpa.wav`, all other surfaces map to `tconimpa.wav`.
pub fn surface_impact_wav(surface_name: Option<&str>) -> &'static str {
    let low = surface_name.unwrap_or("").to_ascii_lowercase();
    if low.contains("water") {
        "tsnoimpa.wav"
    } else {
        "tconimpa.wav"
    }
}

pub fn ped_footstep_wav(surface_name: Option<&str>) -> &'static str {
    ped_footstep_wav_opt(surface_name, true).unwrap_or("pconwalk.wav")
}

/// Footstep clip for a surface. The 1999 game ships these clips but never plays them,
/// so they are heard only with Lost Features.
pub fn ped_footstep_wav_opt(
    surface_name: Option<&str>,
    lost_features_audio: bool,
) -> Option<&'static str> {
    if !lost_features_audio {
        return None;
    }
    let low = surface_name.unwrap_or("").to_ascii_lowercase();
    Some(if low.contains("ice") || low.contains("snow") {
        "psnowalk.wav"
    } else if low.contains("sand") {
        "psanwalk.wav"
    } else if low.contains("dirt") || low.contains("grass") || low.contains("gravel") {
        "pdirwalk.wav"
    } else if low.contains("mud") {
        "pmudwalk.wav"
    } else if low.contains("water") {
        "pwatwalk.wav"
    } else {
        "pconwalk.wav"
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnouncerEvent {
    MatchStart,
    TroutTaken,
    TroutSaved,
    TroutScored,
    HotPotatoPass,
    HotPotatoBoom,
    Kill,
    Victory,
}

/// Retail 68-slot MP CB Radio announcer VO clips from `mbrawl.slc` / `mpotat.slc`
/// (`Data/VO/*.wav`), covering all shipped radio lines (excluding only unshipped `an005v22/23.wav`).
pub fn mode_announcer_vo(ev: AnnouncerEvent, seed: u32) -> &'static str {
    let pool: &[&str] = match ev {
        AnnouncerEvent::MatchStart => &[
            "an103v17.wav",
            "an103v18.wav",
            "gncopv00.wav",
            "gnsssv01.wav",
            "an005v15.wav",
            "an005v16.wav",
        ],
        AnnouncerEvent::TroutTaken => &[
            "gnskyv15.wav",
            "gncopv01.wav",
            "an113v08.wav",
            "an113v09.wav",
            "an113v10.wav",
            "an005v17.wav",
        ],
        AnnouncerEvent::TroutSaved => &[
            "gntauv96.wav",
            "gnoklv02.wav",
            "gncopv02.wav",
            "an113v11.wav",
            "an005v18.wav",
        ],
        AnnouncerEvent::TroutScored => &[
            "gntauv64.wav",
            "gnskyv27.wav",
            "an118v04.wav",
            "an113v12.wav",
            "an113v13.wav",
        ],
        AnnouncerEvent::HotPotatoPass => &[
            "an103v06.wav",
            "an103v07.wav",
            "gnsssv03.wav",
            "an005v19.wav",
            "an005v20.wav",
        ],
        AnnouncerEvent::HotPotatoBoom => &[
            "gntauv62.wav",
            "an118v08.wav",
            "an118v09.wav",
            "an118v10.wav",
            "an005v21.wav",
        ],
        AnnouncerEvent::Kill => &[
            "gntauv61.wav",
            "gntaua63.wav",
            "gntauv65.wav",
            "gntauv89.wav",
            "gntauv90.wav",
            "gntauv91.wav",
            "gntauv92.wav",
            "gntauv93.wav",
            "an118v11.wav",
            "an118v12.wav",
            "an118v13.wav",
        ],
        AnnouncerEvent::Victory => &["an118v02.wav", "an118v03.wav", "an118v05.wav"],
    };
    pool[(seed as usize) % pool.len()]
}

/// Retail NA6 (`mbrawl.slc` / `mpotat.slc` + `simtext.txt` #100–#109, #134):
/// maps simulation events (including both first-person and third-person `simtext.txt` lines)
/// to the structured `AnnouncerEvent` and minimum cooldown seconds.
pub fn announcer_event_for_sim_event(ev: &SimEvent) -> Option<(AnnouncerEvent, f32)> {
    match ev {
        SimEvent::VehicleDestroyed { .. } => Some((AnnouncerEvent::Kill, 5.0)),
        SimEvent::FeedMessage(m) => {
            let low = m.to_ascii_lowercase();
            if low.contains("victory") || low.contains("has won") || low.contains("you win") {
                Some((AnnouncerEvent::Victory, 6.0))
            } else if low.contains("scored with") {
                Some((AnnouncerEvent::TroutScored, 4.0))
            } else if low.contains("saved") && low.contains("trout") {
                Some((AnnouncerEvent::TroutSaved, 4.0))
            } else if low.contains("taken") && low.contains("trout") {
                Some((AnnouncerEvent::TroutTaken, 4.0))
            } else if low.contains("held the hot potato too long") {
                Some((AnnouncerEvent::HotPotatoBoom, 4.0))
            } else if low.contains("has the hot potato") || low.contains("you have the hot potato")
            {
                Some((AnnouncerEvent::HotPotatoPass, 4.0))
            } else {
                None
            }
        }
        _ => None,
    }
}

pub fn mode_announcement_wav(banner: &str) -> Option<&'static str> {
    let low = banner.trim().to_ascii_lowercase();
    if low.is_empty() {
        return None;
    }
    // Retail NA5: do not play invented bcheerup.wav / sirenon.wav stings on mode banners.
    if low.contains("hot potato") || low.contains("potato") || low.contains("boom in") {
        Some("ckalarm1.wav")
    } else if low.contains("trout") && (low.contains("saved") || low.contains("returned")) {
        Some("magping.wav")
    } else {
        None
    }
}

pub fn component_damage_wav(part_index: usize) -> &'static str {
    match part_index {
        0 => "eexodama.wav",
        1 => "gearwalk.wav",
        2 => "vcrashlt.wav",
        3 => "brakesnd.wav",
        _ => "eexodama.wav",
    }
}

/// Retail `wav.zfs` omits `engndmg.wav`, `trnsdmg.wav`, `suspdmg.wav`, and `brakdmg.wav`.
/// Stock play (`lost_features_audio == false`) keeps them silent like retail 1999; Lost Features
/// mode restores them with shipped `wav.zfs` counterparts.
pub fn component_damage_wav_opt(
    part_index: usize,
    lost_features_audio: bool,
) -> Option<&'static str> {
    if lost_features_audio {
        Some(component_damage_wav(part_index))
    } else {
        None
    }
}

pub fn hot_potato_alarm_wav() -> &'static str {
    "ckalarm1.wav"
}

pub fn empty_weapon_click_wav() -> &'static str {
    "wpnclick.wav"
}

/// 0x101cb0c0
pub fn shield_deflect_wav() -> &'static str {
    "shield.wav"
}

pub fn radar_contact_wav() -> &'static str {
    "ckradar0.wav"
}

pub fn rollover_scrape_wav() -> &'static str {
    "carroll.wav"
}

pub fn bullet_ricochet_wav() -> &'static str {
    "ricochet.wav"
}

pub fn ped_hit_by_vehicle_wav() -> &'static str {
    "phitvehi.wav"
}

pub fn gate_open_wav() -> &'static str {
    "bdoor49o.wav"
}

pub fn gate_close_wav() -> &'static str {
    "bdoor49c.wav"
}

pub fn switch_trigger_wav() -> &'static str {
    "bswitchn.wav"
}

pub fn tower_collapse_wav() -> &'static str {
    "btowfall.wav"
}

pub fn engine_wav_for_tier(
    engine_tier: u8,
    stock_wav: Option<&str>,
    perf_wav: Option<&str>,
) -> String {
    let clean = |opt: Option<&str>| {
        opt.map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase)
    };
    let stock = clean(stock_wav);
    let perf = clean(perf_wav);
    let picked = if engine_tier >= 2 {
        perf.or(stock)
    } else {
        stock.or(perf)
    };
    picked.unwrap_or_else(|| "engxohig.wav".to_string())
}

pub fn level_ambient_wav(level_stem: &str) -> Option<&'static str> {
    let norm = level_stem.trim().to_ascii_lowercase();
    let stem = norm.strip_suffix(".msa").unwrap_or(&norm);
    // Retail NA4: only m01, m06, and m12 declare continuous ambient sound loops in retail `.msa`.
    match stem {
        "m01" | "m12" => Some("adeserta.wav"),
        "m06" => Some("adesertd.wav"),
        _ => None,
    }
}

pub fn event_audio_cue(ev: &SimEvent) -> Option<(String, f32, f32)> {
    event_audio_cue_with_pos(ev).map(|(w, v, i, _)| (w, v, i))
}

pub fn event_audio_cue_with_pos(ev: &SimEvent) -> Option<(String, f32, f32, Option<Vec3>)> {
    event_audio_cue_with_pos_opts(ev, false)
}

pub fn event_audio_cue_with_pos_opts(
    ev: &SimEvent,
    lost_features_audio: bool,
) -> Option<(String, f32, f32, Option<Vec3>)> {
    event_audio_cue_with_pos_opts_for(ev, lost_features_audio, None)
}

/// 50 to 100 of 127, loudest at 3000 damage (0x101d0748, 0x10063592).
fn impact_volume(damage: f32) -> f32 {
    (50. + 50. * damage / 3000.).clamp(50., 100.) / 127.
}

/// Maps a simulation event to a one-shot audio cue.
///
/// Retail NA1: continuous looping weapon WAVs (`wlmgun`, `whmgun`, `wvulcan`, `wcutlase`,
/// `wflamthr`) are only suppressed for `local_player_vid` (which owns a dedicated smooth loop
/// voice); AI and remote vehicle shots MUST remain audible.
pub fn event_audio_cue_with_pos_opts_for(
    ev: &SimEvent,
    lost_features_audio: bool,
    local_player_vid: Option<u32>,
) -> Option<(String, f32, f32, Option<Vec3>)> {
    match ev {
        SimEvent::WeaponFired {
            vehicle_id,
            class,
            sound,
            position,
            ..
        } => {
            let mapped = match class {
                WeaponClass::SpecialNo2 => "bnitro.wav",
                WeaponClass::SpecialSuccler => "succler.wav",
                WeaponClass::SpecialExtinguisher => "exting.wav",
                WeaponClass::Rocket => "wrockfire.wav",
                _ => sound.as_str(),
            };
            if is_looping_weapon_wav(mapped) && local_player_vid == Some(*vehicle_id) {
                return None;
            }
            // 0x101bb845: only one's own paint sprayer makes a noise.
            if mapped == "wpaidrop.wav" && local_player_vid != Some(*vehicle_id) {
                return None;
            }
            let min_int = if mapped == "wpaispla.wav" {
                0.5
            } else if is_looping_weapon_wav(mapped) {
                0.14
            } else if matches!(class, WeaponClass::Slug | WeaponClass::Cannon) {
                0.08
            } else {
                0.20
            };
            Some((
                mapped.to_ascii_lowercase(),
                RETAIL_DEFAULT_VOL,
                min_int,
                Some(*position),
            ))
        }
        // The oil and fire droppers make their noise themselves.
        SimEvent::HazardDropped { kind, position, .. } => {
            (*kind == i82_sim::weapons::HazardKind::ProximityMine).then(|| {
                (
                    "wminedrp.wav".to_string(),
                    RETAIL_DEFAULT_VOL,
                    0.25,
                    Some(*position),
                )
            })
        }
        SimEvent::Explosion {
            look: i82_sim::weapons::BlastLook::Unseen,
            ..
        }
        | SimEvent::CarWanted { .. }
        | SimEvent::SpawnClaimed { .. }
        | SimEvent::BulletDust { .. }
        | SimEvent::HeavySpark { .. }
        | SimEvent::LarsImpact { .. } => None,
        SimEvent::Explosion { position, .. } => Some((
            "xplosion.wav".to_string(),
            RETAIL_DEFAULT_VOL,
            0.28,
            Some(*position),
        )),
        SimEvent::VehicleDestroyed { on_foot: true, .. }
        | SimEvent::DriverKilled { .. }
        | SimEvent::WreckBlastHit { .. }
        | SimEvent::PotatoDetonated { .. } => None,
        SimEvent::VehicleDestroyed { position, .. } => Some((
            "cardeath.wav".to_string(),
            RETAIL_DEFAULT_VOL,
            0.35,
            Some(*position),
        )),
        SimEvent::VehicleCollision {
            damage,
            position,
            structo_bumper,
            carbide_cutters,
            ..
        } => {
            // Blades have a loop of their own for as long as they touch.
            if *carbide_cutters && *damage <= 0. {
                return None;
            }
            let wav = if *structo_bumper {
                "structo.wav"
            } else {
                "rockhit.wav"
            };
            Some((
                wav.to_string(),
                impact_volume(*damage),
                0.28,
                Some(*position),
            ))
        }
        SimEvent::Impact {
            sound,
            position,
            damage,
        } => Some((
            sound.to_ascii_lowercase(),
            impact_volume(*damage),
            0.15,
            Some(*position),
        )),
        SimEvent::DamageAlarm => Some(("ckalarm1.wav".to_string(), RETAIL_DEFAULT_VOL, 0.05, None)),
        // 0x1014189d
        SimEvent::SeekerAlarm { shielded } => {
            let wav = if *shielded {
                "alrmshld.wav"
            } else {
                "clockon2.wav"
            };
            Some((wav.to_string(), RETAIL_DEFAULT_VOL, 0.05, None))
        }
        // 0x10094830..0x100949da
        SimEvent::TargetKey { found } => {
            let wav = if *found { "wpselect.wav" } else { "notfit.wav" };
            Some((wav.to_string(), 0.55, 0.10, None))
        }
        // Always 100 of 127 (0x101be385).
        SimEvent::VehicleHit { position, .. } => {
            Some(("wmgr1.wav".to_string(), 100. / 127., 0.16, Some(*position)))
        }
        SimEvent::PropBroken {
            sound,
            position,
            loudness,
            ..
        } => Some((sound.to_ascii_lowercase(), *loudness, 0.18, Some(*position))),
        SimEvent::GateSound { sound, position } => Some((
            sound.to_ascii_lowercase(),
            RETAIL_DEFAULT_VOL,
            0.30,
            Some(*position),
        )),
        SimEvent::TransmissionGrind { position, .. } => {
            // Unshipped DLL cue `trnsdmg.wav`: silent in stock 1999 mode, restored in Lost Features mod.
            lost_features_audio.then(|| {
                (
                    component_damage_wav(1).to_string(),
                    0.68,
                    0.45,
                    Some(*position),
                )
            })
        }
        SimEvent::BrakeDamageCue { volume_pct, .. } => {
            // Unshipped DLL cue `brakdmg.wav` (0x10065528 / 0x1026c870, volume [0,40,60,80,100]%):
            // silent in stock 1999 mode, restored with shipped counterpart in Lost Features mod.
            (lost_features_audio && *volume_pct > 0).then(|| {
                (
                    component_damage_wav(3).to_string(),
                    (f32::from(*volume_pct) / 100.0).clamp(0.25, 0.85),
                    0.35,
                    None,
                )
            })
        }
        SimEvent::SuspensionClunk { .. } => {
            // Unshipped DLL cue `suspdmg.wav` (0x100654b4 / 0x1026c880):
            // silent in stock 1999 mode, restored with shipped counterpart in Lost Features mod.
            lost_features_audio.then(|| (component_damage_wav(2).to_string(), 0.65, 0.30, None))
        }
        SimEvent::WeaponEmptyClick { .. } => Some((
            empty_weapon_click_wav().to_string(),
            RETAIL_DEFAULT_VOL,
            0.25,
            None,
        )),
        SimEvent::ShieldDeflect { position, .. } => Some((
            shield_deflect_wav().to_string(),
            RETAIL_DEFAULT_VOL,
            0.28,
            Some(*position),
        )),
        // The dart's own noise loops while it is attached, see `VehicleState::dart_sounds`.
        SimEvent::KarpoonHit { position, .. } => Some((
            "wkarhit.wav".to_string(),
            RETAIL_DEFAULT_VOL,
            0.25,
            Some(*position),
        )),
        SimEvent::PaintSplat { .. } => None,
        SimEvent::LarsBeam { position } => Some((
            "wlarfirc.wav".to_string(),
            RETAIL_DEFAULT_VOL,
            0.40,
            Some(*position),
        )),
        SimEvent::BulletRicochet { position, .. } => Some((
            bullet_ricochet_wav().to_string(),
            RETAIL_DEFAULT_VOL,
            0.22,
            Some(*position),
        )),
        // entaudio.def lists ricochet.wav for a shot pedestrian.
        SimEvent::PedestrianShot { position, .. } => Some((
            bullet_ricochet_wav().to_string(),
            RETAIL_DEFAULT_VOL,
            0.22,
            Some(*position),
        )),
        // 0x101d0698: louder with the damage, like any knock.
        SimEvent::PedestrianRammed { position, damage } => Some((
            ped_hit_by_vehicle_wav().to_string(),
            impact_volume(*damage),
            0.25,
            Some(*position),
        )),
        SimEvent::VehiclePushed { position } => {
            // Unshipped DLL cue `ppushcar.wav`: silent in stock 1999 mode, restored in Lost Features mod.
            lost_features_audio.then(|| ("carroll.wav".to_string(), 0.72, 0.35, Some(*position)))
        }
        SimEvent::RegenCar { position } | SimEvent::RegenPed { position } => {
            // Unshipped DLL cues `regencar.wav`/`regenped.wav`: silent in stock 1999 mode, restored in Lost Features mod.
            lost_features_audio.then(|| ("regen.wav".to_string(), 0.62, 0.90, Some(*position)))
        }
        SimEvent::MineBounce { position } => Some((
            "wgrdbnc.wav".to_string(),
            RETAIL_DEFAULT_VOL,
            0.25,
            Some(*position),
        )),
        // 0x10069c1d, 0x1009a012. The player's own is played on the change of view.
        SimEvent::CarDoor { position, boarding } => {
            let wav = if *boarding {
                "poutocar.wav"
            } else {
                "pintocar.wav"
            };
            Some((wav.to_string(), RETAIL_DEFAULT_VOL, 0.15, Some(*position)))
        }
        SimEvent::DriverEjected { .. } => None,
        SimEvent::CountermeasureDeployed { position, .. } => {
            // Retail `gspchaf1/2.wdf` and `gspflar1/2.wdf` both specify `Firing_Sound: mortar.wav`
            // (DLL has no hardcoded override for the 5 specials; `wsmodrop.wav` belongs to cut `gdsmoke.wdf`).
            Some((
                "mortar.wav".to_string(),
                RETAIL_DEFAULT_VOL,
                0.20,
                Some(*position),
            ))
        }
        // One voice at a time: see `MissionVoice`.
        SimEvent::MissionVo { .. }
        | SimEvent::MissionVoStop
        | SimEvent::MissionObjective { .. }
        | SimEvent::MissionResult { .. }
        | SimEvent::FeedMessage(_)
        | SimEvent::HelperMessage(_) => None,
    }
}

/// Resolved continuous Skid and RoadNoise loop targets shared by the native
/// Bevy mixer and the WASM/WebAudio bridge.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TireLoopMix {
    pub skid_wav: Option<&'static str>,
    pub skid_vol: f32,
    pub road_wav: Option<&'static str>,
    pub road_vol: f32,
    pub road_pitch: f32,
}

/// Maps DLL-verified `SimSession::player_tire_audio()` eligibility flags into
/// independent Skid and RoadNoise loop WAVs, gains, and pitch.
///
/// - Both loops may be active simultaneously (e.g., engine-off coast >3 m/s while
///   skidding over an `OL`/Concrete/Ice tile).
/// - Either or both loops are silenced (`None`, `0.0`) whenever `TireAudio`
///   reports `None` (on foot, missing/airborne WHRF tile, engine running for
///   RoadNoise, or insufficient wheel skid latches / <1 m/s for Skid) or `muted`.
pub fn resolve_tire_loop_mix<'a>(
    tire_audio: TireAudio,
    in_water: bool,
    muted: bool,
    sfx_volume: f32,
    mut surface_name_for: impl FnMut(u8) -> Option<&'a str>,
) -> TireLoopMix {
    // 0x10065280..0x10065493 sets neither volume nor speed.
    let road_pitch = 1.0;
    if muted {
        return TireLoopMix {
            skid_wav: None,
            skid_vol: 0.0,
            road_wav: None,
            road_vol: 0.0,
            road_pitch,
        };
    }
    let skid_wav = tire_audio.skid.map(|idx| {
        if in_water {
            "twatslid.wav"
        } else {
            surface_skid_wav(surface_name_for(idx))
        }
    });
    let skid_vol = if skid_wav.is_some() {
        (RETAIL_DEFAULT_VOL * sfx_volume).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let road_wav = tire_audio.road_noise.map(|idx| {
        if in_water {
            "twatroll.wav"
        } else {
            surface_roll_wav(surface_name_for(idx))
        }
    });
    let road_vol = if road_wav.is_some() {
        (RETAIL_DEFAULT_VOL * sfx_volume).clamp(0.0, 1.0)
    } else {
        0.0
    };
    TireLoopMix {
        skid_wav,
        skid_vol,
        road_wav,
        road_vol,
        road_pitch,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn sync_engine_and_skid_audio<F1, F2, F3, F4>(
    commands: &mut Commands,
    bank: &mut I82AudioBank,
    vfs: &dyn VfsProvider,
    audio_assets: &mut Assets<AudioSource>,
    dt: f32,
    engine_wav: Option<&str>,
    tire_mix: TireLoopMix,
    weapon_loop_wav: Option<&str>,
    rpm: f32,
    engine_running: bool,
    on_foot: bool,
    engine_sinks: &mut Query<(Entity, Option<&mut AudioSink>), F1>,
    skid_sinks: &mut Query<(Entity, Option<&mut AudioSink>), F2>,
    road_noise_sinks: &mut Query<(Entity, Option<&mut AudioSink>), F3>,
    weapon_loop_sinks: &mut Query<(Entity, Option<&mut AudioSink>), F4>,
) where
    F1: bevy::ecs::query::QueryFilter,
    F2: bevy::ecs::query::QueryFilter,
    F3: bevy::ecs::query::QueryFilter,
    F4: bevy::ecs::query::QueryFilter,
{
    let _ = dt;
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (
            commands,
            bank,
            vfs,
            audio_assets,
            engine_wav,
            tire_mix,
            weapon_loop_wav,
            rpm,
            engine_running,
            on_foot,
            engine_sinks,
            skid_sinks,
            road_noise_sinks,
            weapon_loop_sinks,
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let desired_wav = engine_wav.unwrap_or("engxohig.wav").to_ascii_lowercase();

        if bank.active_engine_wav.as_deref() != Some(desired_wav.as_str()) {
            for (entity, _) in engine_sinks.iter() {
                commands.entity(entity).despawn();
            }
            if let Some(handle) = bank
                .load_or_get(&desired_wav, vfs, audio_assets)
                .or_else(|| bank.load_or_get("engxohig.wav", vfs, audio_assets))
            {
                let mut settings = PlaybackSettings::LOOP;
                settings.volume = Volume::Linear(if bank.muted || !engine_running || on_foot {
                    0.0
                } else {
                    RETAIL_ENGINE_BASE_VOL * bank.sfx_volume
                });
                commands.spawn((EngineAudioMarker, AudioPlayer::new(handle), settings));
                bank.active_engine_wav = Some(desired_wav);
                bank.last_engine_pitch = -1.0;
                bank.last_engine_vol = -1.0;
            }
        } else {
            let speed_pitch = retail_engine_pitch(rpm);
            let target_vol = if bank.muted || !engine_running || on_foot {
                0.0
            } else {
                RETAIL_ENGINE_BASE_VOL * bank.sfx_volume
            };

            // A new loop has no sink for a few frames; a value counts only once a sink has it.
            if (speed_pitch - bank.last_engine_pitch).abs() > 0.02 {
                for (_, sink) in engine_sinks.iter_mut() {
                    if let Some(sink) = sink {
                        sink.set_speed(speed_pitch);
                        bank.last_engine_pitch = speed_pitch;
                    }
                }
            }
            if (target_vol - bank.last_engine_vol).abs() > 0.015 {
                for (_, sink) in engine_sinks.iter_mut() {
                    if let Some(mut sink) = sink {
                        sink.set_volume(Volume::Linear(target_vol));
                        bank.last_engine_vol = target_vol;
                    }
                }
            }
        }

        // Independent Skid loop driven directly by DLL-verified `TireAudio::skid`.
        // Despawns prior marker entities unconditionally (even before `AudioSink` attaches)
        // so rapid material swaps, wet carjacks, and wrecks never leak duplicate handles.
        if let Some(desired_skid_raw) = tire_mix.skid_wav
            && !bank.muted
            && tire_mix.skid_vol > 0.0
        {
            let desired_skid = desired_skid_raw.to_ascii_lowercase();
            let skid_vol = tire_mix.skid_vol.clamp(0.0, 1.0);
            bank.pending_skid_wav = None;
            bank.pending_skid_timer = 0.0;
            if bank.active_skid_wav.as_deref() != Some(desired_skid.as_str()) {
                for (entity, _) in skid_sinks.iter() {
                    commands.entity(entity).despawn();
                }
                if let Some(handle) = bank
                    .load_or_get(&desired_skid, vfs, audio_assets)
                    .or_else(|| bank.load_or_get("tconskid.wav", vfs, audio_assets))
                {
                    let mut settings = PlaybackSettings::LOOP;
                    settings.volume = Volume::Linear(skid_vol);
                    commands.spawn((SkidAudioMarker, AudioPlayer::new(handle), settings));
                    bank.active_skid_wav = Some(desired_skid);
                    bank.skid_spawned = true;
                    bank.last_skid_vol = skid_vol;
                }
            } else if (skid_vol - bank.last_skid_vol).abs() > 0.015 {
                for (_, sink) in skid_sinks.iter_mut() {
                    if let Some(mut sink) = sink {
                        sink.set_volume(Volume::Linear(skid_vol));
                        bank.last_skid_vol = skid_vol;
                    }
                }
            }
        } else {
            bank.pending_skid_wav = None;
            bank.pending_skid_timer = 0.0;
            bank.last_skid_vol = 0.0;
            if bank.active_skid_wav.is_some() || !skid_sinks.is_empty() {
                for (entity, sink) in skid_sinks.iter_mut() {
                    if let Some(mut sink) = sink {
                        sink.set_volume(Volume::Linear(0.0));
                    }
                    commands.entity(entity).despawn();
                }
                bank.active_skid_wav = None;
                bank.skid_spawned = false;
            }
        }

        // Independent RoadNoise loop driven directly by DLL-verified `TireAudio::road_noise`.
        if let Some(desired_road_raw) = tire_mix.road_wav
            && !bank.muted
            && tire_mix.road_vol > 0.0
        {
            let desired_road = desired_road_raw.to_ascii_lowercase();
            let road_vol = tire_mix.road_vol.clamp(0.0, 1.0);
            let road_pitch = tire_mix.road_pitch.clamp(0.70, 1.35);
            bank.pending_road_wav = None;
            bank.pending_road_timer = 0.0;
            if bank.active_road_wav.as_deref() != Some(desired_road.as_str()) {
                for (entity, _) in road_noise_sinks.iter() {
                    commands.entity(entity).despawn();
                }
                if let Some(handle) = bank
                    .load_or_get(&desired_road, vfs, audio_assets)
                    .or_else(|| bank.load_or_get("tconroll.wav", vfs, audio_assets))
                {
                    let mut settings = PlaybackSettings::LOOP;
                    settings.volume = Volume::Linear(road_vol);
                    settings.speed = road_pitch;
                    commands.spawn((RoadNoiseAudioMarker, AudioPlayer::new(handle), settings));
                    bank.active_road_wav = Some(desired_road);
                    bank.last_road_vol = road_vol;
                    bank.last_road_pitch = road_pitch;
                }
            } else {
                if (road_pitch - bank.last_road_pitch).abs() > 0.02 {
                    for (_, sink) in road_noise_sinks.iter_mut() {
                        if let Some(sink) = sink {
                            sink.set_speed(road_pitch);
                            bank.last_road_pitch = road_pitch;
                        }
                    }
                }
                if (road_vol - bank.last_road_vol).abs() > 0.015 {
                    for (_, sink) in road_noise_sinks.iter_mut() {
                        if let Some(mut sink) = sink {
                            sink.set_volume(Volume::Linear(road_vol));
                            bank.last_road_vol = road_vol;
                        }
                    }
                }
            }
        } else {
            bank.pending_road_wav = None;
            bank.pending_road_timer = 0.0;
            bank.last_road_vol = 0.0;
            if bank.active_road_wav.is_some() || !road_noise_sinks.is_empty() {
                for (entity, sink) in road_noise_sinks.iter_mut() {
                    if let Some(mut sink) = sink {
                        sink.set_volume(Volume::Linear(0.0));
                    }
                    commands.entity(entity).despawn();
                }
                bank.active_road_wav = None;
                bank.last_road_pitch = -1.0;
            }
        }

        let desired_wpn = if bank.muted || on_foot {
            None
        } else {
            weapon_loop_wav.map(|w| w.to_ascii_lowercase())
        };
        if bank.active_weapon_loop_wav != desired_wpn {
            for (entity, _) in weapon_loop_sinks.iter() {
                commands.entity(entity).despawn();
            }
            if let Some(wav) = desired_wpn.clone()
                && let Some(handle) = bank.load_or_get(&wav, vfs, audio_assets)
            {
                let mut settings = PlaybackSettings::LOOP;
                let vol_mix = bank.volume_scale(&wav);
                settings.volume =
                    Volume::Linear((0.62 * bank.sfx_volume * vol_mix).clamp(0.0, 1.0));
                commands.spawn((WeaponLoopAudioMarker, AudioPlayer::new(handle), settings));
            }
            bank.active_weapon_loop_wav = desired_wpn;
        }
    }
}

/// Evaluates retail `.msa` `Object_Header` looping `Sticky_Sound` emitters
/// (`(world_pos, wav_name, radius)`), selecting the loudest emitter within radius
/// using linear falloff. Returns `(None, 0.0)` when muted or out of range.
pub fn select_sticky_loop<'a>(
    listener_pos: Vec3,
    sources: &'a [(Vec3, String, f32)],
    muted: bool,
    base_vol: f32,
) -> (Option<&'a str>, f32) {
    if muted || base_vol <= 0.0 {
        return (None, 0.0);
    }
    let mut best: Option<(&'a str, f32)> = None;
    for (pos, wav, radius) in sources {
        if *radius <= 0.0 || wav.trim().is_empty() {
            continue;
        }
        let dist = listener_pos.distance(*pos);
        if dist >= *radius {
            continue;
        }
        let vol = ((1.0 - dist / *radius) * base_vol).clamp(0.0, 1.0);
        if vol > 0.004 && best.is_none_or(|(_, b)| vol > b) {
            best = Some((wav.as_str(), vol));
        }
    }
    match best {
        Some((w, v)) => (Some(w), v),
        None => (None, 0.0),
    }
}

pub fn sync_sticky_audio<F: bevy::ecs::query::QueryFilter>(
    commands: &mut Commands,
    bank: &mut I82AudioBank,
    vfs: &dyn VfsProvider,
    audio_assets: &mut Assets<AudioSource>,
    sticky_wav: Option<&str>,
    sticky_vol: f32,
    sticky_sinks: &mut Query<(Entity, Option<&mut AudioSink>), F>,
) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (
            commands,
            bank,
            vfs,
            audio_assets,
            sticky_wav,
            sticky_vol,
            sticky_sinks,
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(wav_raw) = sticky_wav
            && !bank.muted
            && sticky_vol > 0.004
        {
            let desired = wav_raw.to_ascii_lowercase();
            let vol = (sticky_vol * bank.volume_scale(&desired)).clamp(0.0, 1.0);
            if bank.active_sticky_wav.as_deref() != Some(desired.as_str()) {
                for (entity, _) in sticky_sinks.iter() {
                    commands.entity(entity).despawn();
                }
                if let Some(handle) = bank.load_or_get(&desired, vfs, audio_assets) {
                    let mut settings = PlaybackSettings::LOOP;
                    settings.volume = Volume::Linear(vol);
                    commands.spawn((StickyAudioMarker, AudioPlayer::new(handle), settings));
                    bank.active_sticky_wav = Some(desired);
                    bank.last_sticky_vol = vol;
                }
            } else if (vol - bank.last_sticky_vol).abs() > 0.015 {
                for (_, sink) in sticky_sinks.iter_mut() {
                    if let Some(mut sink) = sink {
                        sink.set_volume(Volume::Linear(vol));
                        bank.last_sticky_vol = vol;
                    }
                }
            }
        } else {
            bank.last_sticky_vol = 0.0;
            if bank.active_sticky_wav.is_some() || !sticky_sinks.is_empty() {
                for (entity, sink) in sticky_sinks.iter_mut() {
                    if let Some(mut sink) = sink {
                        sink.set_volume(Volume::Linear(0.0));
                    }
                    commands.entity(entity).despawn();
                }
                bank.active_sticky_wav = None;
            }
        }
    }
}

/// Synchronizes native desktop looping world voices (map ambient, police sirens, nearby
/// non-player vehicle engines, fire/stall loops, and secondary linked weapons) so native
/// desktop matches WebAudio parity (P1-3).
pub fn sync_native_world_loops<F: bevy::ecs::query::QueryFilter>(
    commands: &mut Commands,
    bank: &mut I82AudioBank,
    vfs: &dyn VfsProvider,
    audio_assets: &mut Assets<AudioSource>,
    desired: &[WorldLoopVoice],
    sinks: &mut Query<(Entity, &NativeWorldLoopMarker, Option<&mut AudioSink>), F>,
) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (commands, bank, vfs, audio_assets, desired, sinks);
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        if bank.muted || desired.is_empty() {
            for (entity, _, sink) in sinks.iter_mut() {
                if let Some(mut sink) = sink {
                    sink.set_volume(Volume::Linear(0.0));
                }
                commands.entity(entity).despawn();
            }
            return;
        }

        let mut desired_map: HashMap<&str, &WorldLoopVoice> = HashMap::new();
        for v in desired.iter().take(8) {
            if v.vol > 0.008 && !v.wav.trim().is_empty() {
                desired_map.insert(v.key.as_str(), v);
            }
        }

        let mut live_keys: HashSet<String> = HashSet::new();
        for (entity, marker, sink) in sinks.iter_mut() {
            if let Some(want) = desired_map.get(marker.key.as_str())
                && marker.wav.eq_ignore_ascii_case(want.wav.trim())
            {
                live_keys.insert(marker.key.clone());
                if let (Some(dial), Some(pan)) = (&marker.dial, want.pan) {
                    dial.set(pan);
                }
                if let Some(mut sink) = sink {
                    let vol =
                        (want.vol * bank.sfx_volume * bank.volume_scale(&want.wav)).clamp(0.0, 1.0);
                    sink.set_volume(Volume::Linear(vol));
                    sink.set_speed(want.pitch.clamp(0.45, 2.5));
                }
            } else {
                if let Some(mut sink) = sink {
                    sink.set_volume(Volume::Linear(0.0));
                }
                commands.entity(entity).despawn();
            }
        }

        for want in desired_map.values() {
            if live_keys.contains(&want.key) {
                continue;
            }
            let wav_key = want.wav.trim().to_ascii_lowercase();
            if let Some(handle) = bank.load_or_get(&wav_key, vfs, audio_assets) {
                let vol =
                    (want.vol * bank.sfx_volume * bank.volume_scale(&wav_key)).clamp(0.0, 1.0);
                let mut settings = PlaybackSettings::LOOP;
                settings.volume = Volume::Linear(vol);
                settings.speed = want.pitch.clamp(0.45, 2.5);
                let dial = want.pan.map(stereo::PanDial::new);
                let marker = NativeWorldLoopMarker {
                    key: want.key.clone(),
                    wav: wav_key,
                    dial: dial.clone(),
                };
                if let Some(dial) = dial
                    && let Some(source) = audio_assets.get(&handle).cloned()
                {
                    // The sound starts itself over; Bevy's own loop would replay the first round
                    // with its old direction.
                    settings.mode = PlaybackMode::Once;
                    let shot = stereo::StereoShot {
                        source,
                        dial,
                        again: true,
                    };
                    commands.queue(move |world: &mut World| {
                        let mut shots = world.resource_mut::<Assets<stereo::StereoShot>>();
                        let player = AudioPlayer(shots.add(shot));
                        world.spawn((marker, player, settings));
                    });
                } else {
                    commands.spawn((marker, AudioPlayer::new(handle), settings));
                }
            }
        }
    }
}

pub fn ensure_level_music<F: bevy::ecs::query::QueryFilter>(
    commands: &mut Commands,
    bank: &mut I82AudioBank,
    vfs: &dyn VfsProvider,
    audio_assets: &mut Assets<AudioSource>,
    track_number: Option<u32>,
    music_sinks: &mut Query<(Entity, Option<&mut AudioSink>), F>,
) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (commands, bank, vfs, audio_assets, track_number, music_sinks);
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let track_idx = track_number.unwrap_or(2).clamp(2, 11);
        let track_name = format!("track{track_idx:02}.ogg");
        if bank.active_music_track.as_deref() == Some(track_name.as_str()) {
            let vol = if bank.muted || bank.music_paused {
                0.0
            } else {
                bank.music_volume
            };
            for (_, sink) in music_sinks.iter_mut() {
                if let Some(mut sink) = sink {
                    sink.set_volume(Volume::Linear(vol));
                    if bank.music_paused {
                        sink.pause();
                    } else {
                        sink.play();
                    }
                }
            }
            return;
        }

        let parked = bank.parked_music.take();
        let playing = bank.active_music_track.take();
        for (entity, sink) in music_sinks.iter_mut() {
            if let (Some(mut sink), Some(name), None) = (sink, &playing, &bank.parked_music) {
                sink.set_volume(Volume::Linear(0.0));
                sink.pause();
                commands.entity(entity).remove::<MusicAudioMarker>();
                bank.parked_music = Some((name.clone(), entity));
            } else {
                commands.entity(entity).despawn();
            }
        }
        if let Some((name, entity)) = parked {
            if name == track_name {
                commands.entity(entity).insert(MusicAudioMarker);
                bank.active_music_track = Some(track_name);
                return;
            }
            commands.entity(entity).despawn();
        }

        let candidates = [
            track_name.clone(),
            format!("music/{track_name}"),
            "track02.ogg".to_string(),
        ];
        for cand in &candidates {
            if let Some(handle) = bank.load_or_get(cand, vfs, audio_assets) {
                let mut settings = PlaybackSettings::LOOP;
                settings.paused = bank.music_paused;
                settings.volume = Volume::Linear(if bank.muted || bank.music_paused {
                    0.0
                } else {
                    bank.music_volume
                });
                commands.spawn((MusicAudioMarker, AudioPlayer::new(handle), settings));
                bank.active_music_track = Some(track_name);
                break;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn play_one_shot(
    commands: &mut Commands,
    bank: &mut I82AudioBank,
    vfs: &dyn VfsProvider,
    audio_assets: &mut Assets<AudioSource>,
    wav: &str,
    vol_scale: f32,
    now_secs: f32,
    min_interval: f32,
) {
    play_one_shot_at(
        commands,
        bank,
        vfs,
        audio_assets,
        wav,
        vol_scale,
        one_shot_speed(wav, now_secs),
        now_secs,
        min_interval,
    );
}

/// `speed` 1 is the recording as it is.
#[allow(clippy::too_many_arguments)]
pub fn play_one_shot_at(
    commands: &mut Commands,
    bank: &mut I82AudioBank,
    vfs: &dyn VfsProvider,
    audio_assets: &mut Assets<AudioSource>,
    wav: &str,
    vol_scale: f32,
    speed: f32,
    now_secs: f32,
    min_interval: f32,
) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (
            commands,
            bank,
            vfs,
            audio_assets,
            wav,
            vol_scale,
            speed,
            now_secs,
            min_interval,
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        if bank.muted || !bank.allow_one_shot(wav, now_secs, min_interval) {
            return;
        }
        if let Some(handle) = bank.load_or_get(wav, vfs, audio_assets) {
            let vol_mix = bank.volume_scale(wav);
            let mut settings = PlaybackSettings::DESPAWN;
            settings.volume =
                Volume::Linear((bank.sfx_volume * vol_scale * vol_mix).clamp(0.0, 1.0));
            settings.speed = speed;
            commands.spawn((AudioPlayer::new(handle), settings));
        }
    }
}

/// The two distance fields on a Miles 3D sample, in world metres. These
/// belong to the handle, so two instances of the same WAV can differ.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SampleDistances {
    pub min_dist: f32,
    pub max_dist: f32,
}

impl SampleDistances {
    // 0x101f54b0 constructor, then the overrides via 0x101f0720 → vtable +10.
    const STANDARD: Self = Self::new(15., 100.);
    const BLAST: Self = Self::new(100., 300.);
    const HEAVY: Self = Self::new(40., 150.);
    const LOCAL: Self = Self::new(5., 50.);
    const INTERACTION: Self = Self::new(3., 10.);

    const fn new(min_dist: f32, max_dist: f32) -> Self {
        Self { min_dist, max_dist }
    }

    /// Retail registrations for standalone samples and loops. Callers with
    /// a simulation event should use `for_event` to resolve shared WAVs.
    pub fn for_wav(wav: &str) -> Self {
        let lower;
        let name = if wav.bytes().any(|b| b.is_ascii_uppercase()) {
            lower = wav.to_ascii_lowercase();
            lower.as_str()
        } else {
            wav
        };
        match name {
            "xplosion.wav" | "cardeath.wav" | "regencar.wav" | "wlarfira.wav" | "wlarfirc.wav" => {
                Self::BLAST
            }
            "wcanfire.wav" | "wrockfire.wav" | "wmisfire.wav" | "wkarfire.wav" | "wmortarx.wav" => {
                Self::HEAVY
            }
            "h45chxxx.wav" | "regenped.wav" | "brakdmg.wav" | "suspdmg.wav" | "engndmg.wav"
            | "trnsdmg.wav" | "chiphiss.wav" | "cough.wav" | "wgrdbnc.wav" | "wpaidrop.wav"
            | "wminedrp.wav" | "wsmodrop.wav" => Self::LOCAL,
            // SfcAudio.def, Skid and RoadNoise (0x1006538c, 0x10065493).
            "tconskid.wav" | "tdirslid.wav" | "tsanslid.wav" | "tsnoslid.wav" | "ticeslid.wav"
            | "tmudslid.wav" | "tmetskid.wav" | "twatslid.wav" | "tconroll.wav"
            | "tdirroll.wav" | "tsanroll.wav" | "tsnoroll.wav" | "ticeroll.wav"
            | "tmudroll.wav" | "tmetroll.wav" | "twatroll.wav" => Self::LOCAL,
            "pintocar.wav" | "poutocar.wav" | "ppushcar.wav" | "wpnclick.wav" => Self::INTERACTION,
            "siren.wav" => Self::new(0., 64.),
            _ => Self::STANDARD,
        }
    }

    pub fn for_event(event: &SimEvent, wav: &str) -> Self {
        use WeaponClass::*;
        match event {
            // The weapon builder owns the handle even when a WDF substitutes
            // another recording. Countermeasures use the generic special path.
            SimEvent::WeaponFired { class, .. } => match class {
                Cannon | Rocket | IrMissile | RadarMissile | KarpoonChip | KarpoonHavik
                | KarpoonMagma | Mortar => Self::HEAVY,
                OrbitalUplink => Self::BLAST,
                DropperMine | DropperPopUpMine | DropperSmoke | DropperPaint => Self::LOCAL,
                _ => Self::for_wav(wav),
            },
            // 0x1019f3b8 overrides only the .45 projectile. MG and material
            // ricochets use the constructor pair, despite the identical WAV.
            SimEvent::BulletRicochet {
                from_handgun: true, ..
            } => Self::new(50., 50.),
            // Keep the original handle's range for Lost Features substitutions.
            SimEvent::TransmissionGrind { .. }
            | SimEvent::RegenPed { .. }
            | SimEvent::BrakeDamageCue { .. }
            | SimEvent::SuspensionClunk { .. } => Self::LOCAL,
            SimEvent::RegenCar { .. } => Self::BLAST,
            SimEvent::VehiclePushed { .. } => Self::INTERACTION,
            // 0x101a2f44
            SimEvent::GateSound { sound, .. } if sound == "cough.wav" => Self::LOCAL,
            // 0x101f0290 creates a fresh handle for transient world sounds.
            SimEvent::PropBroken { rammed: true, .. } | SimEvent::GateSound { .. } => {
                Self::STANDARD
            }
            // 0x100b04c6, 0x100b1a91
            SimEvent::PropBroken { rammed: false, .. } => Self::BLAST,
            _ => Self::for_wav(wav),
        }
    }

    /// DirectSound3D's default inverse-distance rolloff, with the retail
    /// buffer's MUTE3DATMAXDISTANCE flag (MSSDS3DS.M3D 0x2800254e).
    pub fn gain(self, distance: f32) -> f32 {
        if !distance.is_finite() || distance > self.max_dist {
            return 0.;
        }
        // Miles permits a zero minimum (siren). Use the bundled software
        // provider's 0.0001 floor (MSSFAST.M3D 0x2b0015fb..0x2b00160d).
        let near = self.min_dist.max(0.0001);
        near / distance.max(near)
    }

    fn stereo_mix(
        self,
        source: Option<Vec3>,
        listener_pos: Vec3,
        listener_right: Vec3,
    ) -> (f32, f32) {
        let Some(source) = source else {
            return (1.0, 0.0);
        };
        let delta = source - listener_pos;
        let distance = delta.length();
        let gain = self.gain(distance);
        let pan = if gain > 0. && distance > 2.5 {
            let direction = delta.with_y(0.0).normalize_or_zero();
            (direction.dot(listener_right) * (distance / 12.0).min(1.0)).clamp(-0.92, 0.92)
        } else {
            0.0
        };
        (gain, pan)
    }
}

/// Retail DLL `0x101ef436..0x101ef4bf` (NA3): engine playback speed ratio from RPM.
/// `Pitch % = clamp(45 + (rpm - 1050) * 0.0211009, 45, 160)`.
pub fn retail_engine_pitch(rpm: f32) -> f32 {
    // 0x101ef4a1: in whole percents.
    (45.0 + (rpm - 1050.0) * 0.0211009)
        .clamp(45.0, 160.0)
        .round()
        / 100.0
}

/// Retail DLL `0x101ef4bf` constant base engine volume (55 / 127).
pub const RETAIL_ENGINE_BASE_VOL: f32 = 55.0 / 127.0;
/// Every sound without a volume of its own (0x101f03b0).
pub const RETAIL_DEFAULT_VOL: f32 = 80.0 / 127.0;

/// Sounds the original plays 85 to 114 percent as fast, by chance (0x101f04cd, 0x101ef979,
/// 0x101ed342). Engines, guns, horn, tyres and menu sounds keep their speed.
pub fn one_shot_speed(wav: &str, now_secs: f32) -> f32 {
    let wav = wav.trim().to_ascii_lowercase();
    let varies = wav.ends_with("impa.wav")
        || matches!(
            wav.as_str(),
            "rockhit.wav"
                | "structo.wav"
                | "cough.wav"
                | "wmgr1.wav"
                | "xplosion.wav"
                | "cardeath.wav"
                | "ricochet.wav"
                | "pintocar.wav"
                | "poutocar.wav"
                | "regen.wav"
                | "wkarhit.wav"
                | "wgrdbnc.wav"
        );
    if varies { random_speed(now_secs) } else { 1.0 }
}

/// `rand() % 30 + 85` percent, drawn anew for every sound, also for two in one frame.
pub fn random_speed(now_secs: f32) -> f32 {
    static DRAWN: AtomicU32 = AtomicU32::new(0);
    let drawn = DRAWN.fetch_add(0x6d2b_79f5, Ordering::Relaxed);
    let mut n = (now_secs.to_bits() ^ drawn).wrapping_mul(0x9e37_79b9);
    n ^= n >> 15;
    (85 + n.wrapping_mul(0x85eb_ca6b) % 30) as f32 / 100.0
}

/// The speed of an event's sound. Breaking things name their own sound files.
pub fn event_speed(event: &SimEvent, wav: &str, now_secs: f32) -> f32 {
    match event {
        SimEvent::PropBroken { .. }
        | SimEvent::Impact { .. }
        | SimEvent::PedestrianRammed { .. } => random_speed(now_secs),
        _ => one_shot_speed(wav, now_secs),
    }
}

/// Shared descriptor for per-car positional looping audio voices (NA1/NA2/NA7).
#[derive(Debug, Clone, PartialEq)]
pub struct PositionalVoiceLoop {
    pub id: String,
    pub wav: String,
    pub pitch: f32,
    pub vol: f32,
    pub pos: [f32; 3],
    pub min_dist: f32,
    pub max_dist: f32,
}

/// Retail Miles 3D inverse-distance + stereo pan helper for positional looping voices (NA1/NA2/NA7).
pub fn positional_stereo_mix(
    source: Vec3,
    min_dist: f32,
    max_dist: f32,
    listener_pos: Vec3,
    listener_right: Vec3,
) -> (f32, f32) {
    SampleDistances { min_dist, max_dist }.stereo_mix(Some(source), listener_pos, listener_right)
}

/// Keep native and browser events on the same curve. UI and radio cues
/// without a position bypass both distance and panning.
pub fn event_stereo_mix_for(
    event: &SimEvent,
    wav: &str,
    source: Option<Vec3>,
    listener_pos: Vec3,
    listener_right: Vec3,
) -> (f32, f32) {
    SampleDistances::for_event(event, wav).stereo_mix(source, listener_pos, listener_right)
}

/// Mix an unclassified 3D sample at the constructor distances.
pub fn event_stereo_mix(
    source: Option<Vec3>,
    listener_pos: Vec3,
    listener_right: Vec3,
) -> (f32, f32) {
    SampleDistances::STANDARD.stereo_mix(source, listener_pos, listener_right)
}

/// Gain for a 3D sample without a distance override.
pub fn event_distance_gain(distance: f32) -> f32 {
    SampleDistances::STANDARD.gain(distance)
}

// Bevy's spatial sink applies its own inverse-square attenuation. Stream the
// cached mono WAV with Web Audio's equal-power gains instead, so Miles
// distance gain is applied exactly once. No per-shot PCM buffer is needed.
#[cfg(not(target_arch = "wasm32"))]
mod stereo {
    use super::*;
    use bevy::audio::{AddAudioSource, ChannelCount, Decodable, SampleRate, Source};
    use std::sync::atomic::{AtomicU32, Ordering};

    pub fn register_stereo_audio(app: &mut App) {
        app.add_audio_source::<StereoShot>();
    }

    /// Direction of a playing sound, which the game turns while the mixer reads it.
    #[derive(Debug, Clone)]
    pub(super) struct PanDial(Arc<AtomicU32>);

    impl PanDial {
        pub fn new(pan: f32) -> Self {
            Self(Arc::new(AtomicU32::new(pan.to_bits())))
        }

        pub fn set(&self, pan: f32) {
            self.0.store(pan.to_bits(), Ordering::Relaxed);
        }

        /// Equal-power gains for the left and the right ear.
        fn ears(&self) -> (f32, f32) {
            let pan = f32::from_bits(self.0.load(Ordering::Relaxed));
            let (right, left) = ((pan + 1.0) * std::f32::consts::FRAC_PI_4).sin_cos();
            (left, right)
        }
    }

    #[derive(Asset, TypePath)]
    pub(super) struct StereoShot {
        pub source: AudioSource,
        pub dial: PanDial,
        /// Start over at the end.
        pub again: bool,
    }

    impl Decodable for StereoShot {
        type Decoder = StereoDecoder;

        fn decoder(&self) -> StereoDecoder {
            StereoDecoder {
                input: self.source.decoder(),
                again: self.again.then(|| self.source.clone()),
                ears: self.dial.ears(),
                dial: self.dial.clone(),
                pending: None,
            }
        }
    }

    pub(super) struct StereoDecoder {
        input: <AudioSource as Decodable>::Decoder,
        again: Option<AudioSource>,
        dial: PanDial,
        ears: (f32, f32),
        pending: Option<f32>,
    }

    impl Iterator for StereoDecoder {
        type Item = f32;

        fn next(&mut self) -> Option<f32> {
            if let Some(right) = self.pending.take() {
                return Some(right);
            }
            let first = match self.input.next() {
                Some(sample) => sample,
                None => {
                    self.input = self.again.as_ref()?.decoder();
                    self.input.next()?
                }
            };
            let channels = self.input.channels().get();
            let mut mono = first;
            for _ in 1..channels {
                mono += self.input.next()?;
            }
            mono /= f32::from(channels);
            // About 20 ms to a new direction, so that turning makes no clicks.
            let (left, right) = self.dial.ears();
            self.ears.0 += (left - self.ears.0) * 0.002;
            self.ears.1 += (right - self.ears.1) * 0.002;
            self.pending = Some(mono * self.ears.1);
            Some(mono * self.ears.0)
        }
    }

    impl Source for StereoDecoder {
        fn current_span_len(&self) -> Option<usize> {
            // WAVs keep a fixed sample rate and channel count.
            None
        }

        fn channels(&self) -> ChannelCount {
            ChannelCount::new(2).unwrap()
        }

        fn sample_rate(&self) -> SampleRate {
            self.input.sample_rate()
        }

        fn total_duration(&self) -> Option<std::time::Duration> {
            if self.again.is_some() {
                return None;
            }
            self.input.total_duration()
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use stereo::register_stereo_audio;

/// The mission line being spoken.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Component)]
pub struct MissionVoice;

/// Starts a mission line and returns how long it takes, 0 if it cannot be played. A muted line
/// still takes its time, so that scenes keep their pace.
#[cfg(not(target_arch = "wasm32"))]
pub fn play_mission_voice(
    commands: &mut Commands,
    bank: &mut I82AudioBank,
    vfs: &dyn VfsProvider,
    audio_assets: &mut Assets<AudioSource>,
    clip: &str,
) -> f32 {
    let Some(handle) = bank.load_or_get(clip, vfs, audio_assets) else {
        warn!("Voice clip {clip} is missing");
        return 0.0;
    };
    let seconds = audio_assets
        .get(&handle)
        .and_then(|source| wav_seconds(&source.bytes))
        .unwrap_or(0.0);
    if !bank.muted {
        let volume = (bank.speech_volume * 0.88 * bank.volume_scale(clip)).clamp(0.0, 1.0);
        commands.spawn((
            MissionVoice,
            AudioPlayer::new(handle),
            PlaybackSettings::DESPAWN.with_volume(Volume::Linear(volume)),
        ));
    }
    seconds
}

/// Length of a mission line for a game without sound, 0 if the clip is missing.
#[cfg(not(target_arch = "wasm32"))]
pub fn mission_voice_seconds(vfs: &dyn VfsProvider, clip: &str) -> f32 {
    let Ok(raw) = vfs.read_bytes(&clip.trim().to_ascii_lowercase()) else {
        warn!("Voice clip {clip} is missing");
        return 0.0;
    };
    wav_seconds(&transcode_ima_adpcm_wav_to_pcm16(&raw).unwrap_or(raw)).unwrap_or(0.0)
}

/// Length of an uncompressed WAV.
fn wav_seconds(bytes: &[u8]) -> Option<f32> {
    let word = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let (mut at, mut rate) = (12, 0);
    while let (Some(id), Some(size)) = (bytes.get(at..at + 4), word(at + 4)) {
        match id {
            b"fmt " => rate = word(at + 16)?,
            b"data" if rate > 0 => {
                let size = (size as usize).min(bytes.len() - at - 8);
                return Some(size as f32 / rate as f32);
            }
            _ => {}
        }
        at += 8 + size as usize + (size as usize & 1);
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub fn play_sim_events_audio(
    commands: &mut Commands,
    bank: &mut I82AudioBank,
    vfs: &dyn VfsProvider,
    audio_assets: &mut Assets<AudioSource>,
    events: &[SimEvent],
    listener_pos: Vec3,
    listener_right: Vec3,
    now_secs: f32,
) {
    play_sim_events_audio_for(
        commands,
        bank,
        vfs,
        audio_assets,
        events,
        listener_pos,
        listener_right,
        now_secs,
        None,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn play_sim_events_audio_for(
    commands: &mut Commands,
    bank: &mut I82AudioBank,
    vfs: &dyn VfsProvider,
    audio_assets: &mut Assets<AudioSource>,
    events: &[SimEvent],
    listener_pos: Vec3,
    listener_right: Vec3,
    now_secs: f32,
    local_player_vid: Option<u32>,
) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (
            commands,
            bank,
            vfs,
            audio_assets,
            events,
            listener_pos,
            listener_right,
            now_secs,
            local_player_vid,
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        if bank.muted {
            return;
        }
        let lost_audio = bank.lost_features_audio;
        for ev in events {
            if let Some((wav, vol_scale, min_int, source)) =
                event_audio_cue_with_pos_opts_for(ev, lost_audio, local_player_vid)
            {
                let (gain, pan) =
                    event_stereo_mix_for(ev, &wav, source, listener_pos, listener_right);
                // Guns that loop are held by the caller for as long as they fire.
                if gain == 0.0
                    || is_looping_weapon_wav(&wav)
                    || !bank.in_earshot(source, listener_pos)
                {
                    continue;
                }
                let Some(handle) = bank.load_or_get(&wav, vfs, audio_assets) else {
                    continue;
                };
                let speed = event_speed(ev, &wav, now_secs);
                if !bank.allow_copy(&wav, source, now_secs, min_int, speed) {
                    continue;
                }
                let vol_mix = bank.volume_scale(&wav);
                let volume = (bank.sfx_volume * (vol_scale * gain * vol_mix)).clamp(0.0, 1.0);
                let settings = PlaybackSettings::DESPAWN
                    .with_volume(Volume::Linear(volume))
                    .with_speed(speed);
                // Match the browser's center deadband. This also leaves UI
                // and other non-positional clips in their original channels.
                if pan.abs() > 0.02
                    && let Some(source) = audio_assets.get(&handle).cloned()
                {
                    let shot = stereo::StereoShot {
                        source,
                        dial: stereo::PanDial::new(pan),
                        again: false,
                    };
                    commands.queue(move |world: &mut World| {
                        let mut shots = world.resource_mut::<Assets<stereo::StereoShot>>();
                        let player = AudioPlayer(shots.add(shot));
                        world.spawn((player, settings));
                    });
                } else {
                    commands.spawn((AudioPlayer::new(handle), settings));
                }
            }
            // mbrawl.slc and mpotat.slc hold these lines but never reach them.
            if lost_audio
                && let Some((aev, min_vo)) = announcer_event_for_sim_event(ev)
                && bank.allow_one_shot("__cb_radio_vo__", now_secs, min_vo)
            {
                let seed = (now_secs * 100.0) as u32;
                let clip = mode_announcer_vo(aev, seed);
                if let Some(handle) = bank.load_or_get(clip, vfs, audio_assets) {
                    let volume = (0.78 * bank.speech_volume).clamp(0.0, 1.0);
                    commands.spawn((
                        AudioPlayer::new(handle),
                        PlaybackSettings::DESPAWN.with_volume(Volume::Linear(volume)),
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_shots_swap_channels_on_turn_and_nonpositional_cues_stay_centered() {
        use bevy::audio::Decodable;
        // A mono PCM16 impulse exercises the actual stereo decoder without
        // requiring the retail archive, an audio device or a running mixer.
        let impulse = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\x02\0\0\0\0\x40";
        let listener = Vec3::new(32.0, 1.0, 7.0);
        let play = |position, right| {
            let mut world = World::new();
            world.init_resource::<Assets<stereo::StereoShot>>();
            let mut audio = Assets::default();
            let mut bank = I82AudioBank::new();
            let handle = audio.add(AudioSource {
                bytes: Arc::from(&impulse[..]),
            });
            bank.sources.insert("h45chxxx.wav".into(), handle.clone());
            bank.sources
                .insert(empty_weapon_click_wav().into(), handle.clone());
            let radio = mode_announcer_vo(AnnouncerEvent::MatchStart, 0);
            bank.sources.insert(radio.into(), handle);
            let vfs = i82_vfs::MemoryOverlayProvider::new();
            play_sim_events_audio(
                &mut world.commands(),
                &mut bank,
                &vfs,
                &mut audio,
                &[
                    SimEvent::WeaponFired {
                        vehicle_id: 2,
                        class: WeaponClass::Slug,
                        sound: "h45chxxx.wav".into(),
                        position,
                        projectile_id: None,
                    },
                    SimEvent::WeaponEmptyClick { vehicle_id: 1 },
                ],
                listener,
                right,
                1.0,
            );
            play_one_shot(
                &mut world.commands(),
                &mut bank,
                &vfs,
                &mut audio,
                radio,
                1.0,
                1.0,
                0.0,
            );
            world.flush();
            // Only the shot uses a stereo source. UI and radio remain direct.
            assert_eq!(world.query::<&AudioPlayer>().iter(&world).count(), 2);
            let (player, settings) = world
                .query::<(&AudioPlayer<stereo::StereoShot>, &PlaybackSettings)>()
                .single(&world)
                .unwrap();
            let mut decoder = world
                .resource::<Assets<stereo::StereoShot>>()
                .get(&player.0)
                .unwrap()
                .decoder();
            Vec2::new(decoder.next().unwrap(), decoder.next().unwrap())
                * settings.volume.to_linear()
        };
        let left = listener - Vec3::X * 35.0;
        let right = listener + Vec3::X * 35.0;
        let a = play(left, Vec3::X);
        let b = play(right, Vec3::X);
        assert!(a.x > a.y && b.y > b.x);
        assert!((a.length() - b.length()).abs() < 1e-5);
        assert_eq!(play(left, Vec3::NEG_X), b);
        assert_eq!(play(right, Vec3::NEG_X), a);
        for axis in [Vec3::X, Vec3::NEG_X] {
            assert_eq!(event_stereo_mix(None, listener, axis), (1.0, 0.0));
            assert_eq!(
                event_stereo_mix(Some(listener + axis), listener, axis).1,
                0.0
            );
        }
    }

    #[test]
    fn combat_audio_falls_off_inversely_and_culls_beyond_maximum() {
        assert_eq!(event_distance_gain(0.0), 1.0);
        assert_eq!(event_distance_gain(15.0), 1.0);
        assert_eq!(event_distance_gain(30.0), 0.5);
        assert_eq!(event_distance_gain(60.0), 0.25);
        assert_eq!(event_distance_gain(100.0), 0.15);
        assert_eq!(event_distance_gain(100.01), 0.0);
        assert_eq!(event_distance_gain(140.0), 0.0);
        assert_eq!(event_distance_gain(200.0), 0.0);
    }

    #[test]
    fn wave145_miles_sample_registrations() {
        for (min, max, names) in [
            (
                100.,
                300.,
                "xplosion.wav CarDeath.wav regencar.wav wlarfira.wav wlarfirc.wav",
            ),
            (
                40.,
                150.,
                "wcanfire.wav wrockfire.wav wmisfire.wav wkarfire.wav wmortarx.wav",
            ),
            (
                15.,
                100.,
                "wmacfire.wav whacfire.wav ricochet.wav wmgr1.wav rockhit.wav engxohig.wav vfirblaz.wav generic.wav",
            ),
            (
                5.,
                50.,
                "h45chxxx.wav regenped.wav brakdmg.wav suspdmg.wav engndmg.wav trnsdmg.wav chiphiss.wav cough.wav wgrdbnc.wav wpaidrop.wav wminedrp.wav wsmodrop.wav",
            ),
            (
                3.,
                10.,
                "pintocar.wav poutocar.wav ppushcar.wav wpnclick.wav",
            ),
            (0., 64., "siren.wav"),
        ] {
            for wav in names.split_whitespace() {
                let range = SampleDistances::for_wav(wav);
                assert_eq!((range.min_dist, range.max_dist), (min, max), "{wav}");
                assert_eq!(range.gain(min), 1.);
                assert_eq!(range.gain(max), min.max(0.0001) / max);
                assert_eq!(range.gain(max + 0.001), 0.);
            }
        }
        for surface in [
            "Concrete",
            "Dirt",
            "Sand",
            "Snow",
            "Ice",
            "Mud",
            "MetalGrating",
            "Water",
        ] {
            for wav in [
                surface_skid_wav(Some(surface)),
                surface_roll_wav(Some(surface)),
            ] {
                assert_eq!(SampleDistances::for_wav(wav), SampleDistances::LOCAL);
            }
        }
    }

    #[test]
    fn wave145_handles_share_wavs_without_sharing_distances() {
        let position = Vec3::Y * 50.;
        let mix = |ev: SimEvent, listener| {
            let (wav, _, _, source) = event_audio_cue_with_pos_opts(&ev, true).unwrap();
            event_stereo_mix_for(&ev, &wav, source, listener, Vec3::X)
        };
        let ricochet = |from_handgun| SimEvent::BulletRicochet {
            position,
            from_handgun,
        };
        assert_eq!(mix(ricochet(true), Vec3::ZERO), (1., 0.));
        assert_eq!(mix(ricochet(true), Vec3::NEG_Y), (0., 0.));
        assert_eq!(mix(ricochet(false), Vec3::ZERO), (0.3, 0.));
        assert_eq!(mix(SimEvent::RegenCar { position }, Vec3::ZERO), (1., 0.));
        assert_eq!(mix(SimEvent::RegenPed { position }, Vec3::ZERO), (0.1, 0.));
        assert_eq!(
            mix(
                SimEvent::GateSound {
                    sound: "regen.wav".into(),
                    position
                },
                Vec3::ZERO
            ),
            (0.3, 0.)
        );
        assert_eq!(
            mix(
                SimEvent::WeaponFired {
                    vehicle_id: 2,
                    class: WeaponClass::IrMissile,
                    sound: "missile.wav".into(),
                    position,
                    projectile_id: None,
                },
                Vec3::ZERO
            ),
            (0.8, 0.)
        );
        assert_eq!(
            event_audio_cue(&SimEvent::CarDoor {
                position: Vec3::ZERO,
                boarding: false
            })
            .unwrap()
            .0,
            "pintocar.wav"
        );
    }

    #[test]
    fn wav_length_comes_from_the_data_chunk() {
        let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x04\0\0\0\x08\0\0\0\x02\0\x10\0data\x04\0\0\0\0\x40\0\0";
        assert_eq!(wav_seconds(wav), Some(0.5));
        assert_eq!(wav_seconds(&wav[..30]), None);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn distant_combat_does_not_suppress_nearby_hits_or_attenuate_ui() {
        let mut world = World::new();
        let mut bank = I82AudioBank::new();
        bank.sources
            .insert("xplosion.wav".into(), Handle::default());
        bank.sources
            .insert(empty_weapon_click_wav().into(), Handle::default());
        let listener = Vec3::new(500.0, 10.0, -80.0);
        let explosion = |position| SimEvent::Explosion {
            position,
            radius: 1.0,
            look: i82_sim::weapons::BlastLook::Plain,
        };
        play_sim_events_audio(
            &mut world.commands(),
            &mut bank,
            &i82_vfs::MemoryOverlayProvider::new(),
            &mut Assets::default(),
            &[
                explosion(listener + Vec3::X * 301.0),
                explosion(listener + Vec3::Y * 200.0),
                SimEvent::WeaponEmptyClick { vehicle_id: 1 },
            ],
            listener,
            Vec3::X,
            1.0,
        );
        world.flush();
        let mut volumes: Vec<_> = world
            .query::<&PlaybackSettings>()
            .iter(&world)
            .map(|settings| settings.volume.to_linear())
            .collect();
        volumes.sort_by(f32::total_cmp);
        assert_eq!(
            volumes,
            [
                bank.sfx_volume * (RETAIL_DEFAULT_VOL * 0.5),
                bank.sfx_volume * RETAIL_DEFAULT_VOL
            ]
        );
    }

    #[test]
    fn surface_skid_and_roll_match_sfcaudio_def() {
        let cases = [
            (Some("MetalGrating"), "tmetskid.wav", "tmetroll.wav"),
            (Some("Sand"), "tsanslid.wav", "tsanroll.wav"),
            (Some("Dirt"), "tdirslid.wav", "tdirroll.wav"),
            (Some("Mud"), "tmudslid.wav", "tmudroll.wav"),
            (Some("Water"), "twatslid.wav", "twatroll.wav"),
            (Some("Snow"), "tsnoslid.wav", "tsnoroll.wav"),
            (Some("Ice"), "ticeslid.wav", "ticeroll.wav"),
            (Some("Concrete"), "tconskid.wav", "tconroll.wav"),
            (None, "tconskid.wav", "tconroll.wav"),
        ];
        for (surface, expected_skid, expected_roll) in cases {
            assert_eq!(surface_skid_wav(surface), expected_skid);
            assert_eq!(surface_roll_wav(surface), expected_roll);
        }
        assert_eq!(surface_impact_wav(Some("Water")), "tsnoimpa.wav");
        assert_eq!(surface_impact_wav(Some("Concrete")), "tconimpa.wav");
        assert_eq!(surface_impact_wav(Some("Snow")), "tconimpa.wav");
        assert_eq!(surface_impact_wav(None), "tconimpa.wav");
    }

    #[test]
    fn ped_footstep_wav_maps_all_sfcaudio_surfaces() {
        let cases = [
            (Some("MetalGrating"), "pconwalk.wav"),
            (Some("Sand"), "psanwalk.wav"),
            (Some("Dirt"), "pdirwalk.wav"),
            (Some("Grass"), "pdirwalk.wav"),
            (Some("Mud"), "pmudwalk.wav"),
            (Some("Water"), "pwatwalk.wav"),
            (Some("Snow"), "psnowalk.wav"),
            (Some("Ice"), "psnowalk.wav"),
            (Some("Concrete"), "pconwalk.wav"),
            (None, "pconwalk.wav"),
        ];
        for (surface, expected) in cases {
            assert_eq!(ped_footstep_wav(surface), expected);
        }
    }

    #[test]
    fn mode_announcement_wav_matches_trout_potato_and_victory_cues() {
        // Retail NA5: no invented bcheerup.wav or sirenon.wav stings on mode banners.
        assert_eq!(mode_announcement_wav("Blue team has won!"), None);
        assert_eq!(mode_announcement_wav("VICTORY - Taurus wins!"), None);
        assert_eq!(
            mode_announcement_wav("Taurus has scored with Red team's trout!"),
            None
        );
        assert_eq!(
            mode_announcement_wav("Taurus has saved Blue team's trout"),
            Some("magping.wav")
        );
        assert_eq!(
            mode_announcement_wav("Taurus has taken Red team's trout!"),
            None
        );
        assert_eq!(
            mode_announcement_wav("Hot Potato | Holder: Taurus | BOOM in 4.2s"),
            Some("ckalarm1.wav")
        );
        assert_eq!(
            mode_announcement_wav("Taurus has the hot potato!"),
            Some("ckalarm1.wav")
        );
        assert_eq!(
            mode_announcement_wav("Kill Fest | Leader: Taurus (3 kills)"),
            None
        );
        assert_eq!(mode_announcement_wav(""), None);
    }

    #[test]
    fn wave148_retail_engine_pitch_and_nonlocal_looping_guns() {
        assert!((retail_engine_pitch(1050.0) - 0.45).abs() < 1e-4);
        assert!((retail_engine_pitch(500.0) - 0.45).abs() < 1e-4);
        assert!((retail_engine_pitch(6500.0) - 1.60).abs() < 0.005);
        assert!((retail_engine_pitch(9000.0) - 1.60).abs() < 1e-4);

        let enemy_mg = SimEvent::WeaponFired {
            vehicle_id: 2,
            class: WeaponClass::Slug,
            sound: "wlmgun.wav".into(),
            position: Vec3::new(10.0, 0.0, 0.0),
            projectile_id: None,
        };
        assert!(event_audio_cue_with_pos_opts_for(&enemy_mg, false, Some(1)).is_some());
        assert!(event_audio_cue_with_pos_opts_for(&enemy_mg, false, Some(2)).is_none());

        // Retail NA6: both first-person (#100-#104, #134) and third-person simtext lines map cleanly.
        assert_eq!(
            announcer_event_for_sim_event(&SimEvent::FeedMessage(
                "You have saved your trout".to_string()
            )),
            Some((AnnouncerEvent::TroutSaved, 4.0))
        );
        assert_eq!(
            announcer_event_for_sim_event(&SimEvent::FeedMessage(
                "You have taken Red team's trout".to_string()
            )),
            Some((AnnouncerEvent::TroutTaken, 4.0))
        );
        assert_eq!(
            announcer_event_for_sim_event(&SimEvent::FeedMessage(
                "You held the hot potato too long!".to_string()
            )),
            Some((AnnouncerEvent::HotPotatoBoom, 4.0))
        );
        assert_eq!(
            announcer_event_for_sim_event(&SimEvent::FeedMessage(
                "Taurus has scored with Blue team's trout!".to_string()
            )),
            Some((AnnouncerEvent::TroutScored, 4.0))
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn mapped_surface_footstep_and_announcement_wavs_exist_in_vfs() {
        let game_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.is_dir() {
            return;
        }
        let vfs = i82_vfs::LocalDirProvider::open(&game_dir).expect("open game data VFS");
        let surfaces = [
            Some("MetalGrating"),
            Some("Sand"),
            Some("Dirt"),
            Some("Mud"),
            Some("Water"),
            Some("Snow"),
            Some("Ice"),
            Some("Concrete"),
            None,
        ];
        for s in surfaces {
            for wav in [
                surface_skid_wav(s),
                surface_roll_wav(s),
                ped_footstep_wav(s),
            ] {
                let bytes = vfs
                    .read_bytes(wav)
                    .unwrap_or_else(|e| panic!("missing {wav} for surface {s:?}: {e}"));
                assert!(!bytes.is_empty(), "{wav} should be non-empty");
            }
        }
        let banners = [
            "Taurus has saved Blue team's trout",
            "Hot Potato | Holder: Taurus | BOOM in 4.2s",
        ];
        for b in banners {
            let wav = mode_announcement_wav(b)
                .unwrap_or_else(|| panic!("expected announcement wav for banner: {b}"));
            let bytes = vfs
                .read_bytes(wav)
                .unwrap_or_else(|e| panic!("missing announcement wav {wav}: {e}"));
            assert!(!bytes.is_empty(), "{wav} should be non-empty");
        }
    }

    #[test]
    fn vehicle_hit_uses_metal_bullet_impact_wav() {
        let cue = event_audio_cue(&SimEvent::VehicleHit {
            from_handgun: false,
            target_id: 1,
            attacker_id: 2,
            damage: 50.0,
            position: Vec3::ZERO,
            weapon_class: WeaponClass::Slug,
            person: false,
        })
        .expect("vehicle hit should produce audio cue");
        assert_eq!(cue.0, "wmgr1.wav");
        assert_eq!(cue.1, 100. / 127.);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn transcodes_retail_ima_adpcm_vo_wav_to_pcm16() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let vo =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82/Data/VO/antrav00.wav");
        if !vo.is_file() {
            return;
        }
        let raw = std::fs::read(&vo).expect("read antrav00.wav");
        let pcm = transcode_ima_adpcm_wav_to_pcm16(&raw)
            .expect("antrav00.wav should decode from IMA ADPCM to PCM16");
        assert_eq!(&pcm[0..4], b"RIFF");
        assert_eq!(&pcm[8..12], b"WAVE");
        assert_eq!(u16::from_le_bytes([pcm[20], pcm[21]]), 1);
        assert!(pcm.len() > raw.len() * 3);
    }

    #[test]
    fn component_damage_hot_potato_engine_tier_and_ambient_helpers() {
        assert_eq!(component_damage_wav(0), "eexodama.wav");
        assert_eq!(component_damage_wav(1), "gearwalk.wav");
        assert_eq!(component_damage_wav(2), "vcrashlt.wav");
        assert_eq!(component_damage_wav(3), "brakesnd.wav");
        assert_eq!(component_damage_wav(99), "eexodama.wav");

        assert_eq!(hot_potato_alarm_wav(), "ckalarm1.wav");

        assert_eq!(
            engine_wav_for_tier(0, Some("EngXOHig.wav"), Some("EIMarx.wav")),
            "engxohig.wav"
        );
        assert_eq!(
            engine_wav_for_tier(1, Some("engxohig.wav"), Some("eimarx.wav")),
            "engxohig.wav"
        );
        assert_eq!(
            engine_wav_for_tier(2, Some("engxohig.wav"), Some("EIMarx.wav")),
            "eimarx.wav"
        );
        assert_eq!(
            engine_wav_for_tier(3, Some("engxohig.wav"), None),
            "engxohig.wav"
        );
        assert_eq!(engine_wav_for_tier(2, None, Some("  ")), "engxohig.wav");

        assert_eq!(level_ambient_wav("m01"), Some("adeserta.wav"));
        assert_eq!(level_ambient_wav("M01.MSA"), Some("adeserta.wav"));
        assert_eq!(level_ambient_wav("m06"), Some("adesertd.wav"));
        assert_eq!(level_ambient_wav("m12.msa"), Some("adeserta.wav"));
        assert_eq!(level_ambient_wav("m02"), None);
        assert_eq!(level_ambient_wav("m05"), None);
        assert_eq!(level_ambient_wav("m08"), None);
        assert_eq!(level_ambient_wav("m03"), None);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave9b_audio_helper_wavs_exist_in_vfs() {
        let game_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.is_dir() {
            return;
        }
        let vfs = i82_vfs::LocalDirProvider::open(&game_dir).expect("open game data VFS");

        for part_index in 0..4 {
            let wav = component_damage_wav(part_index);
            let bytes = vfs.read_bytes(wav).unwrap_or_else(|e| {
                panic!("missing component_damage_wav({part_index}) = {wav}: {e}")
            });
            assert!(!bytes.is_empty(), "{wav} should be non-empty");
        }

        let hp = hot_potato_alarm_wav();
        assert!(
            !vfs.read_bytes(hp)
                .unwrap_or_else(|e| panic!("missing hot_potato_alarm_wav {hp}: {e}"))
                .is_empty()
        );

        for (tier, stock, perf) in [
            (0, Some("engxohig.wav"), Some("eimarx.wav")),
            (2, Some("engxohig.wav"), Some("eimarx.wav")),
            (2, Some("eufo.wav"), None),
            (0, None, None),
        ] {
            let wav = engine_wav_for_tier(tier, stock, perf);
            let bytes = vfs
                .read_bytes(&wav)
                .unwrap_or_else(|e| panic!("missing engine_wav_for_tier {wav}: {e}"));
            assert!(!bytes.is_empty(), "{wav} should be non-empty");
        }

        for idx in 1..=15 {
            let stem = format!("m{idx:02}");
            if let Some(wav) = level_ambient_wav(&stem) {
                let bytes = vfs
                    .read_bytes(wav)
                    .unwrap_or_else(|e| panic!("missing level_ambient_wav({stem}) = {wav}: {e}"));
                assert!(!bytes.is_empty(), "{wav} should be non-empty");
            }
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave10b_combat_and_world_wav_helpers_exist_in_vfs() {
        let expected = [
            (
                "empty_weapon_click_wav",
                empty_weapon_click_wav(),
                "wpnclick.wav",
            ),
            ("shield_deflect_wav", shield_deflect_wav(), "shield.wav"),
            ("radar_contact_wav", radar_contact_wav(), "ckradar0.wav"),
            ("rollover_scrape_wav", rollover_scrape_wav(), "carroll.wav"),
            ("bullet_ricochet_wav", bullet_ricochet_wav(), "ricochet.wav"),
            (
                "ped_hit_by_vehicle_wav",
                ped_hit_by_vehicle_wav(),
                "phitvehi.wav",
            ),
            ("gate_open_wav", gate_open_wav(), "bdoor49o.wav"),
            ("gate_close_wav", gate_close_wav(), "bdoor49c.wav"),
            ("switch_trigger_wav", switch_trigger_wav(), "bswitchn.wav"),
            ("tower_collapse_wav", tower_collapse_wav(), "btowfall.wav"),
        ];
        for (label, actual, want) in expected {
            assert_eq!(actual, want, "{label} filename mismatch");
        }

        let game_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.is_dir() {
            return;
        }
        let vfs = i82_vfs::LocalDirProvider::open(&game_dir).expect("open game data VFS");
        for (label, wav, _) in expected {
            let bytes = vfs
                .read_bytes(wav)
                .unwrap_or_else(|e| panic!("missing {label} = {wav}: {e}"));
            assert!(!bytes.is_empty(), "{label} ({wav}) should be non-empty");
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn mode_announcer_vo_clips_exist_and_decode_from_ima_adpcm() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let events = [
            AnnouncerEvent::MatchStart,
            AnnouncerEvent::TroutTaken,
            AnnouncerEvent::TroutSaved,
            AnnouncerEvent::TroutScored,
            AnnouncerEvent::HotPotatoPass,
            AnnouncerEvent::HotPotatoBoom,
            AnnouncerEvent::Kill,
            AnnouncerEvent::Victory,
        ];
        let mut clips = HashSet::new();
        for ev in events {
            for seed in 0..16u32 {
                let clip = mode_announcer_vo(ev, seed);
                assert!(clip.ends_with(".wav"), "expected .wav filename, got {clip}");
                clips.insert(clip);
            }
        }
        assert_eq!(
            clips.len(),
            46,
            "expected all 46 verified shipped MP CB radio VO clips"
        );

        let vo_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82/Data/VO");
        if !vo_dir.is_dir() {
            return;
        }
        for clip in clips {
            let path = vo_dir.join(clip);
            assert!(
                path.is_file(),
                "missing retail VO file on disk: {}",
                path.display()
            );
            let raw = std::fs::read(&path)
                .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
            let pcm = transcode_ima_adpcm_wav_to_pcm16(&raw)
                .unwrap_or_else(|| panic!("failed to decode IMA ADPCM VO clip: {clip}"));
            assert_eq!(&pcm[0..4], b"RIFF", "{clip} missing RIFF header");
            assert_eq!(&pcm[8..12], b"WAVE", "{clip} missing WAVE header");
            assert_eq!(
                u16::from_le_bytes([pcm[20], pcm[21]]),
                1,
                "{clip} should decode to PCM format tag 1"
            );
            assert!(pcm.len() > 44, "{clip} decoded PCM should be non-empty");
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave34_missing_retail_audio_cues_map_and_exist() {
        // Shipped retail WAV (`wgrdbnc.wav`) always plays in stock mode
        let bounce = SimEvent::MineBounce {
            position: Vec3::ZERO,
        };
        assert_eq!(
            event_audio_cue_with_pos_opts(&bounce, false).map(|c| c.0),
            Some("wgrdbnc.wav".to_string())
        );

        // Unshipped DLL WAVs stay silent in stock mode (strict 1:1 retail) and activate in Lost Features mod
        let lost_cases = [
            (
                SimEvent::VehiclePushed {
                    position: Vec3::ZERO,
                },
                "carroll.wav",
            ),
            (
                SimEvent::RegenCar {
                    position: Vec3::ZERO,
                },
                "regen.wav",
            ),
            (
                SimEvent::RegenPed {
                    position: Vec3::ZERO,
                },
                "regen.wav",
            ),
            (
                SimEvent::TransmissionGrind {
                    vehicle_id: 1,
                    position: Vec3::ZERO,
                },
                "gearwalk.wav",
            ),
        ];
        assert!(component_damage_wav_opt(0, false).is_none());
        assert_eq!(component_damage_wav_opt(0, true), Some("eexodama.wav"));
        assert!(ped_footstep_wav_opt(Some("MetalGrating"), false).is_none());
        assert!(ped_footstep_wav_opt(Some("Ice"), false).is_none());
        // `PedWalk` is in sfcaudio.def, but the original never asks for it.
        assert!(ped_footstep_wav_opt(Some("Concrete"), false).is_none());
        assert!(
            (0..500)
                .map(|i| random_speed(i as f32 * 0.37))
                .all(|s| (0.85..1.15).contains(&s))
        );
        let same_frame: HashSet<u32> = (0..10).map(|_| random_speed(5.0).to_bits()).collect();
        assert!(same_frame.len() > 3);
        assert_eq!(one_shot_speed("whmgun.wav", 3.7), 1.0);

        let game_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let vfs = game_dir
            .is_dir()
            .then(|| i82_vfs::LocalDirProvider::open(&game_dir).expect("open game data VFS"));
        for (ev, expected) in lost_cases {
            assert!(
                event_audio_cue_with_pos_opts(&ev, false).is_none(),
                "unshipped DLL cue {expected} must stay off in stock play"
            );
            let cue = event_audio_cue_with_pos_opts(&ev, true)
                .expect("Lost Features mode should restore unshipped cue");
            assert_eq!(cue.0, expected);
            if let Some(ref v) = vfs {
                let bytes = v
                    .read_bytes(expected)
                    .unwrap_or_else(|e| panic!("missing retail wav {expected}: {e}"));
                assert!(!bytes.is_empty(), "{expected} must be non-empty");
            }
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave78_master_and_chapter_vol_sound_volumes_parse_from_vfs() {
        let parsed = parse_vol_sound_volumes(
            "// comment\nSound_Data {\n  SoundName: wmacfire.wav\n  SoundVolume: 50\n  SoundName: clockon3.wav\n  SoundVolume: 40\n}\nPoetry_Data {\n  SoundName: ignored.wav\n}\n",
        );
        assert_eq!(parsed.get("wmacfire.wav").copied(), Some(0.5));
        assert_eq!(parsed.get("clockon3.wav").copied(), Some(0.4));
        assert!(!parsed.contains_key("ignored.wav"));

        let game_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.is_dir() {
            return;
        }
        let vfs = i82_vfs::LocalDirProvider::open(&game_dir).expect("open game data VFS");
        let mut bank = I82AudioBank::new();
        bank.load_vol_overrides(&vfs, "t01.msa");
        assert_eq!(bank.volume_scale("wpaidrop.wav"), 1.0);
        assert!((bank.volume_scale("wmacfire.wav") - 0.50).abs() < 1e-4);
        assert!((bank.volume_scale("clockon3.wav") - 0.40).abs() < 1e-4);
        assert!((bank.volume_scale("fkalarm1.wav") - 0.70).abs() < 1e-4);
        assert!((bank.volume_scale("avegtraf.wav") - 0.35).abs() < 1e-4);
        assert!((bank.volume_scale("xplosion.wav") - 1.0).abs() < 1e-4);

        bank.load_vol_overrides(&vfs, "t16");
        assert!((bank.volume_scale("btoxicws.wav") - 0.60).abs() < 1e-4);
        assert!((bank.volume_scale("blavapit.wav") - 1.0).abs() < 1e-4);
        assert!(
            (bank.volume_scale("avegtraf.wav") - 1.0).abs() < 1e-4,
            "previous chapter .vol override must clear on level reload"
        );
    }

    #[test]
    fn wave91_resolve_tire_loop_mix_independent_and_simultaneous_cues() {
        let lookup = |idx: u8| match idx {
            1 => Some("Paved-Road"),
            2 => Some("Dirt"),
            10 => Some("Ice"),
            _ => None,
        };

        // Both silent (e.g., on foot, null WHRF tile, or engine-on non-skidding).
        let silent = resolve_tire_loop_mix(TireAudio::default(), false, false, 0.65, lookup);
        assert_eq!(silent.skid_wav, None);
        assert_eq!(silent.skid_vol, 0.0);
        assert_eq!(silent.road_wav, None);
        assert_eq!(silent.road_vol, 0.0);

        // Skid only (engine running, skidding on Ice).
        let skid_only = resolve_tire_loop_mix(
            TireAudio {
                skid: Some(10),
                road_noise: None,
            },
            false,
            false,
            0.65,
            lookup,
        );
        assert_eq!(skid_only.skid_wav, Some("ticeslid.wav"));
        assert!((skid_only.skid_vol - RETAIL_DEFAULT_VOL * 0.65).abs() < 1e-5);
        assert_eq!(skid_only.road_wav, None);
        assert_eq!(skid_only.road_vol, 0.0);

        // RoadNoise only (engine off, grounded, coasting >3 m/s on Dirt, not skidding).
        let road_only = resolve_tire_loop_mix(
            TireAudio {
                skid: None,
                road_noise: Some(2),
            },
            false,
            false,
            0.65,
            lookup,
        );
        assert_eq!(road_only.skid_wav, None);
        assert_eq!(road_only.skid_vol, 0.0);
        assert_eq!(road_only.road_wav, Some("tdirroll.wav"));
        assert!((road_only.road_vol - RETAIL_DEFAULT_VOL * 0.65).abs() < 1e-5);
        assert_eq!(road_only.road_pitch, 1.0);

        // Simultaneous Skid + RoadNoise (engine off coast >3 m/s while skidding over OL Concrete).
        let both = resolve_tire_loop_mix(
            TireAudio {
                skid: Some(1),
                road_noise: Some(1),
            },
            false,
            false,
            0.65,
            lookup,
        );
        assert_eq!(both.skid_wav, Some("tconskid.wav"));
        assert!(both.skid_vol > 0.2);
        assert_eq!(both.road_wav, Some("tconroll.wav"));
        assert!(both.road_vol > 0.1);

        // Water overrides surface WAV names while preserving eligibility flags.
        let water = resolve_tire_loop_mix(
            TireAudio {
                skid: Some(1),
                road_noise: Some(1),
            },
            true,
            false,
            0.65,
            lookup,
        );
        assert_eq!(water.skid_wav, Some("twatslid.wav"));
        assert_eq!(water.road_wav, Some("twatroll.wav"));

        // Muted silences both independent loops.
        let muted = resolve_tire_loop_mix(
            TireAudio {
                skid: Some(1),
                road_noise: Some(1),
            },
            false,
            true,
            0.65,
            lookup,
        );
        assert_eq!(muted.skid_wav, None);
        assert_eq!(muted.skid_vol, 0.0);
        assert_eq!(muted.road_wav, None);
        assert_eq!(muted.road_vol, 0.0);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn wave91_native_mixer_drives_independent_skid_and_road_noise_entities() {
        struct StubWavVfs;
        impl VfsProvider for StubWavVfs {
            fn read_bytes(&self, name: &str) -> i82_vfs::VfsResult<Vec<u8>> {
                if name.to_ascii_lowercase().ends_with(".wav") {
                    Ok(vec![0u8; 44])
                } else {
                    Err(i82_vfs::VfsError::NotFound(name.to_string()))
                }
            }
            fn exists(&self, name: &str) -> bool {
                name.to_ascii_lowercase().ends_with(".wav")
            }
            fn list_files(&self) -> Vec<String> {
                Vec::new()
            }
            fn list_by_ext(&self, ext: &str) -> Vec<String> {
                let _ = ext;
                Vec::new()
            }
            fn entry_info(&self, _name: &str) -> Option<i82_vfs::VfsEntryInfo> {
                None
            }
        }

        let mut world = World::new();
        world.insert_resource(I82AudioBank::new());
        world.insert_resource(Assets::<AudioSource>::default());
        let vfs = StubWavVfs;

        type LoopAudioState<'w, 's> = bevy::ecs::system::SystemState<(
            Commands<'w, 's>,
            ResMut<'w, I82AudioBank>,
            ResMut<'w, Assets<AudioSource>>,
            Query<'w, 's, (Entity, Option<&'static mut AudioSink>), With<EngineAudioMarker>>,
            Query<
                'w,
                's,
                (Entity, Option<&'static mut AudioSink>),
                (
                    With<SkidAudioMarker>,
                    Without<EngineAudioMarker>,
                    Without<RoadNoiseAudioMarker>,
                    Without<WeaponLoopAudioMarker>,
                ),
            >,
            Query<
                'w,
                's,
                (Entity, Option<&'static mut AudioSink>),
                (
                    With<RoadNoiseAudioMarker>,
                    Without<EngineAudioMarker>,
                    Without<SkidAudioMarker>,
                    Without<WeaponLoopAudioMarker>,
                ),
            >,
            Query<
                'w,
                's,
                (Entity, Option<&'static mut AudioSink>),
                (
                    With<WeaponLoopAudioMarker>,
                    Without<EngineAudioMarker>,
                    Without<SkidAudioMarker>,
                    Without<RoadNoiseAudioMarker>,
                ),
            >,
        )>;

        let run_step = |world: &mut World, mix: TireLoopMix, dt: f32| {
            let mut state: LoopAudioState = bevy::ecs::system::SystemState::new(world);
            let (mut commands, mut bank, mut assets, mut eng_q, mut skid_q, mut road_q, mut wpn_q) =
                state.get_mut(world).expect("system state");
            sync_engine_and_skid_audio(
                &mut commands,
                &mut bank,
                &vfs,
                &mut assets,
                dt,
                Some("engxohig.wav"),
                mix,
                None,
                1200.0,
                false,
                false,
                &mut eng_q,
                &mut skid_q,
                &mut road_q,
                &mut wpn_q,
            );
            state.apply(world);
        };

        // Step 1: Engine-off coasting (RoadNoise active, Skid silent).
        let coast = TireLoopMix {
            skid_wav: None,
            skid_vol: 0.0,
            road_wav: Some("tconroll.wav"),
            road_vol: 0.14,
            road_pitch: 0.95,
        };
        run_step(&mut world, coast, 0.05);
        {
            let bank = world.resource::<I82AudioBank>();
            assert_eq!(bank.active_road_wav.as_deref(), Some("tconroll.wav"));
            assert!((bank.last_road_vol - 0.14).abs() < 1e-5);
            assert!((bank.last_road_pitch - 0.95).abs() < 1e-5);
            assert_eq!(bank.active_skid_wav, None);
            assert_eq!(bank.last_skid_vol, 0.0);
        }
        assert_eq!(
            world
                .query_filtered::<Entity, With<RoadNoiseAudioMarker>>()
                .iter(&world)
                .count(),
            1
        );
        assert_eq!(
            world
                .query_filtered::<Entity, With<SkidAudioMarker>>()
                .iter(&world)
                .count(),
            0
        );

        // Step 2: Simultaneous Skid + RoadNoise over Concrete/OL.
        let both = TireLoopMix {
            skid_wav: Some("tconskid.wav"),
            skid_vol: 0.22,
            road_wav: Some("tconroll.wav"),
            road_vol: 0.14,
            road_pitch: 1.02,
        };
        run_step(&mut world, both, 0.05);
        {
            let bank = world.resource::<I82AudioBank>();
            assert_eq!(bank.active_skid_wav.as_deref(), Some("tconskid.wav"));
            assert!((bank.last_skid_vol - 0.22).abs() < 1e-5);
            assert_eq!(bank.active_road_wav.as_deref(), Some("tconroll.wav"));
            // No sink has taken the new pitch yet, so it must be offered again next frame.
            assert!((bank.last_road_pitch - 0.95).abs() < 1e-5);
        }
        assert_eq!(
            world
                .query_filtered::<Entity, With<SkidAudioMarker>>()
                .iter(&world)
                .count(),
            1
        );
        assert_eq!(
            world
                .query_filtered::<Entity, With<RoadNoiseAudioMarker>>()
                .iter(&world)
                .count(),
            1
        );

        // Step 3: Skid clears while RoadNoise stays active, then both silence on null tile.
        run_step(&mut world, coast, 0.05);
        {
            let bank = world.resource::<I82AudioBank>();
            assert_eq!(bank.last_skid_vol, 0.0);
            assert!((bank.last_road_vol - 0.14).abs() < 1e-5);
        }
        run_step(&mut world, TireLoopMix::default(), 0.05);
        {
            let bank = world.resource::<I82AudioBank>();
            assert_eq!(bank.last_skid_vol, 0.0);
            assert_eq!(bank.last_road_vol, 0.0);
        }

        // Step 4: Starting fresh skid on Dirt switches immediately from silent Concrete.
        let dirt_skid = TireLoopMix {
            skid_wav: Some("tdirslid.wav"),
            skid_vol: 0.22,
            road_wav: None,
            road_vol: 0.0,
            road_pitch: 0.85,
        };
        run_step(&mut world, dirt_skid, 0.016);
        {
            let bank = world.resource::<I82AudioBank>();
            assert_eq!(bank.active_skid_wav.as_deref(), Some("tdirslid.wav"));
            assert!((bank.last_skid_vol - 0.22).abs() < 1e-5);
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave92_countermeasure_and_special_wdf_firing_sounds_match_retail() {
        let flare = SimEvent::CountermeasureDeployed {
            vehicle_id: 1,
            is_flare: true,
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
        };
        let chaff = SimEvent::CountermeasureDeployed {
            vehicle_id: 1,
            is_flare: false,
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
        };
        assert_eq!(
            event_audio_cue(&flare).map(|c| c.0),
            Some("mortar.wav".to_string())
        );
        assert_eq!(
            event_audio_cue(&chaff).map(|c| c.0),
            Some("mortar.wav".to_string())
        );
        let paint_fire = SimEvent::WeaponFired {
            vehicle_id: 1,
            class: WeaponClass::DropperPaint,
            sound: "wpaidrop.wav".to_string(),
            position: Vec3::ZERO,
            projectile_id: None,
        };
        assert_eq!(
            event_audio_cue_with_pos_opts_for(&paint_fire, false, Some(1)).map(|c| c.0),
            Some("wpaidrop.wav".to_string())
        );

        let game_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.is_dir() {
            return;
        }
        let vfs = i82_vfs::LocalDirProvider::open(&game_dir).expect("open game data VFS");
        for wav in [
            "mortar.wav",
            "bnitro.wav",
            "succler.wav",
            "exting.wav",
            "wpaidrop.wav",
        ] {
            let bytes = vfs
                .read_bytes(wav)
                .unwrap_or_else(|e| panic!("missing retail wav {wav}: {e}"));
            assert!(!bytes.is_empty(), "{wav} must be non-empty");
        }
    }

    #[test]
    fn wave93_select_sticky_loop_attenuates_and_picks_loudest_in_radius() {
        let sources = vec![
            (
                Vec3::new(771.3, 1.0, 703.8),
                "littled.wav".to_string(),
                35.0,
            ),
            (
                Vec3::new(900.0, 1.0, 703.8),
                "envrain2.wav".to_string(),
                20.0,
            ),
        ];

        // At emitter origin -> full base volume.
        let (w0, v0) = select_sticky_loop(Vec3::new(771.3, 1.0, 703.8), &sources, false, 0.50);
        assert_eq!(w0, Some("littled.wav"));
        assert!((v0 - 0.50).abs() < 1e-5);

        // Halfway to 35 m radius -> half volume.
        let (w1, v1) = select_sticky_loop(Vec3::new(788.8, 1.0, 703.8), &sources, false, 0.50);
        assert_eq!(w1, Some("littled.wav"));
        assert!((v1 - 0.25).abs() < 1e-4);

        // Beyond 35 m radius -> silent.
        let (w2, v2) = select_sticky_loop(Vec3::new(810.0, 1.0, 703.8), &sources, false, 0.50);
        assert_eq!(w2, None);
        assert_eq!(v2, 0.0);

        // Muted -> silent even at origin.
        let (w3, v3) = select_sticky_loop(Vec3::new(771.3, 1.0, 703.8), &sources, true, 0.50);
        assert_eq!(w3, None);
        assert_eq!(v3, 0.0);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn wave96_weapon_loop_respects_master_vol_and_music_switch_despawns_without_sink() {
        let vfs = i82_vfs::MemoryOverlayProvider::new();
        for name in ["engxohig.wav", "wflamthr.wav", "track02.ogg", "track08.ogg"] {
            vfs.insert(name, vec![0u8; 64]);
        }
        vfs.insert(
            "master.vol",
            b"Sound_Data {\n  SoundName: wflamthr.wav\n  SoundVolume: 50\n}\n".to_vec(),
        );

        let mut world = World::new();
        let mut bank = I82AudioBank::new();
        bank.sfx_volume = 0.80;
        bank.load_vol_overrides(&vfs, "m10");
        world.insert_resource(bank);
        world.insert_resource(Assets::<AudioSource>::default());

        type LoopState<'w, 's> = bevy::ecs::system::SystemState<(
            Commands<'w, 's>,
            ResMut<'w, I82AudioBank>,
            ResMut<'w, Assets<AudioSource>>,
            Query<
                'w,
                's,
                (Entity, Option<&'static mut AudioSink>),
                (
                    With<EngineAudioMarker>,
                    Without<SkidAudioMarker>,
                    Without<RoadNoiseAudioMarker>,
                    Without<WeaponLoopAudioMarker>,
                ),
            >,
            Query<
                'w,
                's,
                (Entity, Option<&'static mut AudioSink>),
                (
                    With<SkidAudioMarker>,
                    Without<EngineAudioMarker>,
                    Without<RoadNoiseAudioMarker>,
                    Without<WeaponLoopAudioMarker>,
                ),
            >,
            Query<
                'w,
                's,
                (Entity, Option<&'static mut AudioSink>),
                (
                    With<RoadNoiseAudioMarker>,
                    Without<EngineAudioMarker>,
                    Without<SkidAudioMarker>,
                    Without<WeaponLoopAudioMarker>,
                ),
            >,
            Query<
                'w,
                's,
                (Entity, Option<&'static mut AudioSink>),
                (
                    With<WeaponLoopAudioMarker>,
                    Without<EngineAudioMarker>,
                    Without<SkidAudioMarker>,
                    Without<RoadNoiseAudioMarker>,
                ),
            >,
        )>;

        {
            let mut st: LoopState = bevy::ecs::system::SystemState::new(&mut world);
            let (mut cmds, mut b, mut assets, mut eq, mut sq, mut rq, mut wq) =
                st.get_mut(&mut world).expect("loop state");
            sync_engine_and_skid_audio(
                &mut cmds,
                &mut b,
                &vfs,
                &mut assets,
                1.0 / 60.0,
                Some("engxohig.wav"),
                TireLoopMix::default(),
                Some("wflamthr.wav"),
                2000.0,
                true,
                false,
                &mut eq,
                &mut sq,
                &mut rq,
                &mut wq,
            );
            st.apply(&mut world);
        }

        let mut wpn_settings =
            world.query_filtered::<&PlaybackSettings, With<WeaponLoopAudioMarker>>();
        let settings: Vec<_> = wpn_settings.iter(&world).collect();
        assert_eq!(settings.len(), 1);
        let expected_vol = 0.62 * 0.80 * 0.50;
        assert!(
            (settings[0].volume.to_linear() - expected_vol).abs() < 1e-4,
            "expected wflamthr.wav loop volume {expected_vol}, got {}",
            settings[0].volume.to_linear()
        );

        type MusicState<'w, 's> = bevy::ecs::system::SystemState<(
            Commands<'w, 's>,
            ResMut<'w, I82AudioBank>,
            ResMut<'w, Assets<AudioSource>>,
            Query<'w, 's, (Entity, Option<&'static mut AudioSink>), With<MusicAudioMarker>>,
        )>;
        for track in [2u32, 8u32] {
            let mut st: MusicState = bevy::ecs::system::SystemState::new(&mut world);
            let (mut cmds, mut b, mut assets, mut mq) =
                st.get_mut(&mut world).expect("music state");
            ensure_level_music(&mut cmds, &mut b, &vfs, &mut assets, Some(track), &mut mq);
            st.apply(&mut world);
        }
        let mut music_q = world.query_filtered::<Entity, With<MusicAudioMarker>>();
        assert_eq!(
            music_q.iter(&world).count(),
            1,
            "switching music tracks before AudioSink attaches must despawn the old entity"
        );
    }

    #[test]
    fn wave105_brake_and_suspension_damage_cues_respect_lost_features_audio_gate() {
        let brake_ev = SimEvent::BrakeDamageCue {
            vehicle_id: 1,
            volume_pct: 60,
        };
        let brake_zero = SimEvent::BrakeDamageCue {
            vehicle_id: 1,
            volume_pct: 0,
        };
        let susp_ev = SimEvent::SuspensionClunk { vehicle_id: 1 };

        // Stock 1:1 1999 play: unshipped DLL cues stay silent (zero 404s).
        assert_eq!(event_audio_cue_with_pos_opts(&brake_ev, false), None);
        assert_eq!(event_audio_cue_with_pos_opts(&susp_ev, false), None);

        // Lost Features mod: play shipped wav.zfs counterparts with DLL volume scaling.
        assert_eq!(event_audio_cue_with_pos_opts(&brake_zero, true), None);
        let (b_wav, b_vol, _, _) = event_audio_cue_with_pos_opts(&brake_ev, true)
            .expect("brake cue in lost features mode");
        assert_eq!(b_wav, "brakesnd.wav");
        assert!((b_vol - 0.60).abs() < 1e-4);

        let (s_wav, s_vol, _, _) = event_audio_cue_with_pos_opts(&susp_ev, true)
            .expect("suspension cue in lost features mode");
        assert_eq!(s_wav, "vcrashlt.wav");
        assert!((s_vol - 0.65).abs() < 1e-4);
    }

    #[test]
    fn wave124_ensure_level_music_honors_music_paused_on_spawn() {
        let mut world = World::new();
        let mut bank = I82AudioBank::new();
        bank.music_paused = true;
        world.insert_resource(bank);
        world.insert_resource(Assets::<AudioSource>::default());
        let vfs = i82_vfs::MemoryOverlayProvider::new();
        vfs.insert("track04.ogg", vec![0u8; 16]);

        type MusicState<'w, 's> = bevy::ecs::system::SystemState<(
            Commands<'w, 's>,
            ResMut<'w, I82AudioBank>,
            ResMut<'w, Assets<AudioSource>>,
            Query<'w, 's, (Entity, Option<&'static mut AudioSink>), With<MusicAudioMarker>>,
        )>;
        let mut st: MusicState = bevy::ecs::system::SystemState::new(&mut world);
        let (mut cmds, mut b, mut assets, mut mq) = st.get_mut(&mut world).expect("music state");
        ensure_level_music(&mut cmds, &mut b, &vfs, &mut assets, Some(4), &mut mq);
        st.apply(&mut world);

        let mut q = world.query_filtered::<&PlaybackSettings, With<MusicAudioMarker>>();
        let settings: Vec<_> = q.iter(&world).collect();
        assert_eq!(settings.len(), 1);
        assert!(settings[0].paused);
        assert_eq!(settings[0].volume.to_linear(), 0.0);
    }

    #[test]
    fn wave136_vehicle_collision_uses_structo_flag_and_cutter_precedence() {
        let cutter_and_bumper = SimEvent::VehicleCollision {
            a_id: 1,
            b_id: 2,
            impact_speed: 30.0,
            damage: 0.0,
            position: Vec3::ZERO,
            structo_bumper: true,
            carbide_cutters: true,
        };
        // The blades are heard as a loop.
        assert!(event_audio_cue_with_pos_opts(&cutter_and_bumper, false).is_none());

        let bumper_only = SimEvent::VehicleCollision {
            a_id: 1,
            b_id: 2,
            impact_speed: 10.0,
            damage: 0.0,
            position: Vec3::ZERO,
            structo_bumper: true,
            carbide_cutters: false,
        };
        let (wav, _, _, _) = event_audio_cue_with_pos_opts(&bumper_only, false).unwrap();
        assert_eq!(wav, "structo.wav");

        let high_speed_no_bumper = SimEvent::VehicleCollision {
            a_id: 1,
            b_id: 2,
            impact_speed: 35.0,
            damage: 0.0,
            position: Vec3::ZERO,
            structo_bumper: false,
            carbide_cutters: false,
        };
        let (wav, _, _, _) = event_audio_cue_with_pos_opts(&high_speed_no_bumper, false).unwrap();
        assert_eq!(wav, "rockhit.wav");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn two_copies_of_a_sound_at_most_and_repeats_held_back_per_spot() {
        let mut bank = I82AudioBank::new();
        bank.seconds.insert("rockhit.wav".into(), 1.3);
        let here = Some(Vec3::ZERO);
        let there = Some(Vec3::X * 40.);
        let mut ask = |place, now| bank.allow_copy("RockHit.wav", place, now, 0.28, 1.0);
        assert!(ask(here, 1.0));
        assert!(!ask(here, 1.1), "the same crash again");
        assert!(ask(there, 1.1), "another crash at the same moment");
        assert!(!ask(here, 1.5), "two are still playing");
        assert!(ask(here, 2.35), "the first one is over");
    }

    #[test]
    fn a_looping_voice_starts_over_and_follows_its_direction() {
        use bevy::audio::Decodable;
        let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        wav.extend(8000_u32.to_le_bytes());
        wav.extend(16000_u32.to_le_bytes());
        wav.extend([2, 0, 16, 0]);
        wav.extend(b"data");
        wav.extend(200_u32.to_le_bytes());
        wav.extend([0x00, 0x40].repeat(100));
        let size = wav.len() as u32 - 8;
        wav[4..8].copy_from_slice(&size.to_le_bytes());
        let dial = stereo::PanDial::new(-1.0);
        let shot = stereo::StereoShot {
            source: AudioSource { bytes: wav.into() },
            dial: dial.clone(),
            again: true,
        };
        let mut sound = shot.decoder();
        let first: Vec<f32> = sound.by_ref().take(2).collect();
        assert!(first[0] > 0.49 && first[1].abs() < 1e-3, "{first:?}");
        dial.set(1.0);
        let later: Vec<f32> = sound.skip(20_000).take(2).collect();
        assert!(later[0].abs() < 1e-3 && later[1] > 0.49, "{later:?}");
    }

    #[test]
    fn wave177_native_world_loops_spawn_update_and_despawn_ambient_siren_and_nearby_engines() {
        struct StubVfs;
        impl VfsProvider for StubVfs {
            fn read_bytes(&self, _name: &str) -> Result<Vec<u8>, i82_vfs::VfsError> {
                Ok(vec![b'R', b'I', b'F', b'F', 0, 0, 0, 0])
            }
            fn exists(&self, _name: &str) -> bool {
                true
            }
            fn list_files(&self) -> Vec<String> {
                vec![
                    "adeserta.wav".into(),
                    "siren.wav".into(),
                    "engxohig.wav".into(),
                ]
            }
            fn list_by_ext(&self, _ext: &str) -> Vec<String> {
                self.list_files()
            }
            fn entry_info(&self, _name: &str) -> Option<i82_vfs::VfsEntryInfo> {
                None
            }
        }

        let mut world = World::new();
        world.insert_resource(I82AudioBank::new());
        world.insert_resource(Assets::<AudioSource>::default());
        world.insert_resource(Assets::<stereo::StereoShot>::default());
        let vfs = StubVfs;

        let voices = vec![
            WorldLoopVoice {
                key: "ambient".into(),
                wav: "adeserta.wav".into(),
                pitch: 1.0,
                vol: 0.14,
                pan: None,
            },
            WorldLoopVoice {
                key: "siren_2".into(),
                wav: "siren.wav".into(),
                pitch: 1.0,
                vol: 0.35,
                pan: Some(-0.5),
            },
            WorldLoopVoice {
                key: "eng_2".into(),
                wav: "engxohig.wav".into(),
                pitch: 1.25,
                vol: 0.28,
                pan: Some(0.5),
            },
        ];

        let run_sync = |world: &mut World, list: &[WorldLoopVoice]| {
            let mut state = bevy::ecs::system::SystemState::<(
                Commands,
                ResMut<I82AudioBank>,
                ResMut<Assets<AudioSource>>,
                Query<(Entity, &NativeWorldLoopMarker, Option<&mut AudioSink>)>,
            )>::new(world);
            {
                let (mut commands, mut bank, mut assets, mut sinks) = state.get_mut(world).unwrap();
                sync_native_world_loops(
                    &mut commands,
                    &mut bank,
                    &vfs,
                    &mut assets,
                    list,
                    &mut sinks,
                );
            }
            state.apply(world);
        };

        run_sync(&mut world, &voices);
        let spawned: Vec<String> = world
            .query::<&NativeWorldLoopMarker>()
            .iter(&world)
            .map(|m| m.key.clone())
            .collect();
        assert_eq!(spawned.len(), 3);
        assert!(spawned.iter().any(|k| k == "ambient"));
        assert!(spawned.iter().any(|k| k == "siren_2"));
        assert!(spawned.iter().any(|k| k == "eng_2"));

        // Removing siren_2 despawns only that voice.
        run_sync(&mut world, &[voices[0].clone(), voices[2].clone()]);
        let after_drop: Vec<String> = world
            .query::<&NativeWorldLoopMarker>()
            .iter(&world)
            .map(|m| m.key.clone())
            .collect();
        assert_eq!(after_drop.len(), 2);
        assert!(!after_drop.iter().any(|k| k == "siren_2"));

        // Muting clears all looping world voices cleanly.
        world.resource_mut::<I82AudioBank>().muted = true;
        run_sync(&mut world, &voices);
        assert_eq!(
            world.query::<&NativeWorldLoopMarker>().iter(&world).count(),
            0
        );
    }

    #[test]
    fn sounds_start_only_within_the_view_distance() {
        let mut bank = I82AudioBank::new();
        let far = Some(Vec3::new(0.0, 0.0, 180.0));
        assert!(bank.in_earshot(far, Vec3::ZERO));
        bank.hearing_limit = 175.0;
        assert!(!bank.in_earshot(far, Vec3::ZERO));
        assert!(!bank.in_earshot(Some(Vec3::X * 175.0), Vec3::ZERO));
        assert!(bank.in_earshot(Some(Vec3::Y * 174.9), Vec3::ZERO));
        assert!(bank.in_earshot(None, Vec3::ZERO));
    }
}
