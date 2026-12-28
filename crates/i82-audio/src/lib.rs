use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[cfg(not(target_arch = "wasm32"))]
use bevy::audio::{AudioPlayer, AudioSinkPlayback, PlaybackSettings, Volume};
use bevy::audio::{AudioSink, AudioSource};
use bevy::prelude::*;
use i82_sim::weapons::{SimEvent, WeaponClass};
use i82_vfs::VfsProvider;

#[derive(Resource, Default)]
pub struct I82AudioBank {
    pub sources: HashMap<String, Handle<AudioSource>>,
    pub missing: HashSet<String>,
    pub muted: bool,
    /// When false (default), unshipped DLL WAV cues (`engndmg`/`trnsdmg`/`suspdmg`/`brakdmg`,
    /// `regencar`/`regenped`, `ppushcar`, `pmetwalk`/`picewalk`) stay silent matching retail 1999.
    /// Enabled only by the optional "Lost Features" showcase mod.
    pub lost_features_audio: bool,
    pub music_volume: f32,
    pub sfx_volume: f32,
    pub active_engine_wav: Option<String>,
    pub active_skid_wav: Option<String>,
    pub active_weapon_loop_wav: Option<String>,
    pub active_music_track: Option<String>,
    pub skid_spawned: bool,
    pub pending_skid_wav: Option<String>,
    pub pending_skid_timer: f32,
    pub last_engine_pitch: f32,
    pub last_engine_vol: f32,
    pub last_skid_vol: f32,
    pub last_played_time: HashMap<String, f32>,
}

impl I82AudioBank {
    pub fn new() -> Self {
        Self {
            sources: HashMap::new(),
            missing: HashSet::new(),
            muted: false,
            lost_features_audio: false,
            music_volume: 0.30,
            sfx_volume: 0.65,
            active_engine_wav: None,
            active_skid_wav: None,
            active_weapon_loop_wav: None,
            active_music_track: None,
            skid_spawned: false,
            pending_skid_wav: None,
            pending_skid_timer: 0.0,
            last_engine_pitch: -1.0,
            last_engine_vol: -1.0,
            last_skid_vol: -1.0,
            last_played_time: HashMap::new(),
        }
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
}

#[derive(Component)]
pub struct EngineAudioMarker;

#[derive(Component)]
pub struct SkidAudioMarker;

#[derive(Component)]
pub struct WeaponLoopAudioMarker;

#[derive(Component)]
pub struct MusicAudioMarker;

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
        "wlmgun.wav" | "wflamthr.wav" | "wcutlase.wav" | "wvulcan.wav" | "whmgun.wav"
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

pub fn ped_footstep_wav(surface_name: Option<&str>) -> &'static str {
    ped_footstep_wav_opt(surface_name, true).unwrap_or("pconwalk.wav")
}

/// Strict retail `SfcAudio.def` `PedWalk` mapping: `wav.zfs` ships 6 of 8 clips
/// (`pmetwalk.wav` and `picewalk.wav` are absent). In stock play (`lost_features_audio == false`)
/// Metal/Ice footsteps stay silent like retail 1999; in Lost Features mode they fall back to
/// `pconwalk.wav` / `psnowalk.wav`.
pub fn ped_footstep_wav_opt(
    surface_name: Option<&str>,
    lost_features_audio: bool,
) -> Option<&'static str> {
    let low = surface_name.unwrap_or("").to_ascii_lowercase();
    if low.contains("metal") || low.contains("steel") || low.contains("grate") {
        if lost_features_audio {
            Some("pconwalk.wav")
        } else {
            None
        }
    } else if low.contains("ice") {
        if lost_features_audio {
            Some("psnowalk.wav")
        } else {
            None
        }
    } else if low.contains("sand") {
        Some("psanwalk.wav")
    } else if low.contains("dirt") || low.contains("grass") || low.contains("gravel") {
        Some("pdirwalk.wav")
    } else if low.contains("mud") {
        Some("pmudwalk.wav")
    } else if low.contains("water") {
        Some("pwatwalk.wav")
    } else if low.contains("snow") {
        Some("psnowalk.wav")
    } else {
        Some("pconwalk.wav")
    }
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

pub fn mode_announcement_wav(banner: &str) -> Option<&'static str> {
    let low = banner.trim().to_ascii_lowercase();
    if low.is_empty() {
        return None;
    }
    if low.contains("victory")
        || low.contains("has won")
        || low.contains("you win")
        || low.contains("winner")
        || low.contains("scored with")
    {
        Some("bcheerup.wav")
    } else if low.contains("hot potato") || low.contains("potato") || low.contains("boom in") {
        Some("ckalarm1.wav")
    } else if low.contains("trout") {
        if low.contains("saved") || low.contains("returned") {
            Some("magping.wav")
        } else {
            Some("sirenon.wav")
        }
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

pub fn shield_deflect_wav() -> &'static str {
    "alrmshld.wav"
}

pub fn radar_warning_wav() -> &'static str {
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
    match stem {
        "m01" | "m12" | "a01" | "a02" | "t16" | "t17" => Some("adeserta.wav"),
        "m02" | "t06" => Some("acountry.wav"),
        "m04" | "m09" => Some("brivlarg.wav"),
        "m05" => Some("avegtraf.wav"),
        "m06" | "t09" | "t11" | "t21" => Some("adesertd.wav"),
        "m07" | "m10" | "m15" | "t03" | "t04" => Some("adesertb.wav"),
        "m08" => Some("a49under.wav"),
        "m11" => Some("adesertc.wav"),
        "m13" => Some("wind.wav"),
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
    match ev {
        SimEvent::WeaponFired {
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
            if is_looping_weapon_wav(mapped) {
                return None;
            }
            Some((mapped.to_ascii_lowercase(), 0.72, 0.22, Some(*position)))
        }
        SimEvent::HazardDropped { kind, position, .. } => {
            let wav = match kind {
                i82_sim::weapons::HazardKind::OilSlick => "wfiredrp.wav",
                i82_sim::weapons::HazardKind::FirePatch => "wfiredrp.wav",
                i82_sim::weapons::HazardKind::ProximityMine => "wminedrp.wav",
            };
            Some((wav.to_string(), 0.72, 0.25, Some(*position)))
        }
        SimEvent::Explosion { position, .. } => {
            Some(("xplosion.wav".to_string(), 0.85, 0.28, Some(*position)))
        }
        SimEvent::VehicleDestroyed { position, .. } => {
            Some(("cardeath.wav".to_string(), 0.90, 0.35, Some(*position)))
        }
        SimEvent::VehicleCollision {
            impact_speed,
            position,
            carbide_cutters,
            ..
        } => {
            let wav = if *carbide_cutters {
                "wcarbcut.wav"
            } else if *impact_speed > 24.0 {
                "structo.wav"
            } else if *impact_speed > 13.0 {
                "rockhit.wav"
            } else if *impact_speed > 7.5 {
                "tconimpa.wav"
            } else {
                "vcrashlt.wav"
            };
            Some((
                wav.to_string(),
                (*impact_speed / 22.0).clamp(0.35, 0.85),
                0.28,
                Some(*position),
            ))
        }
        SimEvent::VehicleHit { position, .. } => {
            Some(("wmgr1.wav".to_string(), 0.48, 0.16, Some(*position)))
        }
        SimEvent::PropBroken {
            sound, position, ..
        } => Some((sound.to_ascii_lowercase(), 0.78, 0.18, Some(*position))),
        SimEvent::GateSound { sound, position } => {
            Some((sound.to_ascii_lowercase(), 0.76, 0.30, Some(*position)))
        }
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
        SimEvent::WeaponEmptyClick { .. } => {
            Some((empty_weapon_click_wav().to_string(), 0.58, 0.25, None))
        }
        SimEvent::ShieldDeflect { position, .. } => Some((
            shield_deflect_wav().to_string(),
            0.65,
            0.28,
            Some(*position),
        )),
        SimEvent::KarpoonHit {
            class, position, ..
        } => {
            let wav = match class {
                WeaponClass::KarpoonHavik => "wkarhav2.wav",
                WeaponClass::KarpoonChip => "cough.wav",
                WeaponClass::KarpoonMagma => "magping.wav",
                _ => "wkarhit.wav",
            };
            Some((wav.to_string(), 0.78, 0.25, Some(*position)))
        }
        SimEvent::PaintSplat { position } => {
            Some(("wpaispla.wav".to_string(), 0.75, 0.30, Some(*position)))
        }
        SimEvent::LarsImpact { position } => {
            Some(("wlarfirc.wav".to_string(), 0.95, 0.40, Some(*position)))
        }
        SimEvent::BulletRicochet { position } => Some((
            bullet_ricochet_wav().to_string(),
            0.42,
            0.22,
            Some(*position),
        )),
        SimEvent::PedestrianRammed { position, .. } => Some((
            ped_hit_by_vehicle_wav().to_string(),
            0.85,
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
        SimEvent::MineBounce { position } => {
            Some(("wgrdbnc.wav".to_string(), 0.65, 0.25, Some(*position)))
        }
        SimEvent::DriverEjected { .. } => Some(("poutocar.wav".to_string(), 0.80, 0.35, None)),
        SimEvent::CountermeasureDeployed {
            is_flare, position, ..
        } => {
            let wav = if *is_flare {
                "wfiredrp.wav"
            } else {
                "wsmodrop.wav"
            };
            Some((wav.to_string(), 0.72, 0.20, Some(*position)))
        }
        SimEvent::FeedMessage(_) => None,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn sync_engine_and_skid_audio<F1, F2, F3>(
    commands: &mut Commands,
    bank: &mut I82AudioBank,
    vfs: &dyn VfsProvider,
    audio_assets: &mut Assets<AudioSource>,
    dt: f32,
    engine_wav: Option<&str>,
    skid_wav: Option<&str>,
    weapon_loop_wav: Option<&str>,
    rpm: f32,
    engine_running: bool,
    skidding: bool,
    on_foot: bool,
    engine_sinks: &mut Query<(Entity, &mut AudioSink), F1>,
    skid_sinks: &mut Query<(Entity, &mut AudioSink), F2>,
    weapon_loop_sinks: &mut Query<(Entity, &mut AudioSink), F3>,
) where
    F1: bevy::ecs::query::QueryFilter,
    F2: bevy::ecs::query::QueryFilter,
    F3: bevy::ecs::query::QueryFilter,
{
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (
            commands,
            bank,
            vfs,
            audio_assets,
            dt,
            engine_wav,
            skid_wav,
            weapon_loop_wav,
            rpm,
            engine_running,
            skidding,
            on_foot,
            engine_sinks,
            skid_sinks,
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
                settings.volume = Volume::Linear(if bank.muted {
                    0.0
                } else {
                    0.28 * bank.sfx_volume
                });
                commands.spawn((EngineAudioMarker, AudioPlayer::new(handle), settings));
                bank.active_engine_wav = Some(desired_wav);
                bank.last_engine_pitch = -1.0;
                bank.last_engine_vol = -1.0;
            }
        } else {
            let speed_pitch = (0.62 + (rpm / 6500.0).clamp(0.0, 1.0) * 1.18).clamp(0.55, 1.9);
            let target_vol = if bank.muted || !engine_running || on_foot {
                0.0
            } else {
                (0.20 + (rpm / 6500.0) * 0.28) * bank.sfx_volume
            };

            if (speed_pitch - bank.last_engine_pitch).abs() > 0.02 {
                bank.last_engine_pitch = speed_pitch;
                for (_, sink) in engine_sinks.iter_mut() {
                    sink.set_speed(speed_pitch);
                }
            }
            if (target_vol - bank.last_engine_vol).abs() > 0.015 {
                bank.last_engine_vol = target_vol;
                for (_, mut sink) in engine_sinks.iter_mut() {
                    sink.set_volume(Volume::Linear(target_vol));
                }
            }
        }

        let desired_skid = skid_wav.unwrap_or("tconskid.wav").to_ascii_lowercase();
        if bank.active_skid_wav.as_deref() != Some(desired_skid.as_str()) {
            if bank.active_skid_wav.is_none() {
                if let Some(handle) = bank
                    .load_or_get(&desired_skid, vfs, audio_assets)
                    .or_else(|| bank.load_or_get("tconskid.wav", vfs, audio_assets))
                {
                    let mut settings = PlaybackSettings::LOOP;
                    settings.volume = Volume::Linear(0.0);
                    commands.spawn((SkidAudioMarker, AudioPlayer::new(handle), settings));
                    bank.active_skid_wav = Some(desired_skid);
                    bank.skid_spawned = true;
                }
            } else if bank.pending_skid_wav.as_deref() == Some(desired_skid.as_str()) {
                bank.pending_skid_timer += dt;
                if bank.pending_skid_timer >= 0.35 {
                    for (entity, _) in skid_sinks.iter() {
                        commands.entity(entity).despawn();
                    }
                    if let Some(handle) = bank
                        .load_or_get(&desired_skid, vfs, audio_assets)
                        .or_else(|| bank.load_or_get("tconskid.wav", vfs, audio_assets))
                    {
                        let mut settings = PlaybackSettings::LOOP;
                        settings.volume = Volume::Linear(0.0);
                        commands.spawn((SkidAudioMarker, AudioPlayer::new(handle), settings));
                        bank.active_skid_wav = Some(desired_skid);
                        bank.last_skid_vol = -1.0;
                    }
                    bank.pending_skid_wav = None;
                    bank.pending_skid_timer = 0.0;
                }
            } else {
                bank.pending_skid_wav = Some(desired_skid);
                bank.pending_skid_timer = 0.0;
            }
        } else {
            bank.pending_skid_wav = None;
            bank.pending_skid_timer = 0.0;
        }

        let skid_vol = if bank.muted || !skidding || on_foot {
            0.0
        } else {
            0.35 * bank.sfx_volume
        };
        if (skid_vol - bank.last_skid_vol).abs() > 0.015 {
            bank.last_skid_vol = skid_vol;
            for (_, mut sink) in skid_sinks.iter_mut() {
                sink.set_volume(Volume::Linear(skid_vol));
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
                settings.volume = Volume::Linear(0.62 * bank.sfx_volume);
                commands.spawn((WeaponLoopAudioMarker, AudioPlayer::new(handle), settings));
            }
            bank.active_weapon_loop_wav = desired_wpn;
        }
    }
}

pub fn ensure_level_music<F: bevy::ecs::query::QueryFilter>(
    commands: &mut Commands,
    bank: &mut I82AudioBank,
    vfs: &dyn VfsProvider,
    audio_assets: &mut Assets<AudioSource>,
    track_number: Option<u32>,
    music_sinks: &mut Query<(Entity, &mut AudioSink), F>,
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
            let vol = if bank.muted { 0.0 } else { bank.music_volume };
            for (_, mut sink) in music_sinks.iter_mut() {
                sink.set_volume(Volume::Linear(vol));
            }
            return;
        }

        for (entity, _) in music_sinks.iter() {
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
                settings.volume = Volume::Linear(if bank.muted { 0.0 } else { bank.music_volume });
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
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (
            commands,
            bank,
            vfs,
            audio_assets,
            wav,
            vol_scale,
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
            let mut settings = PlaybackSettings::DESPAWN;
            settings.volume = Volume::Linear((bank.sfx_volume * vol_scale).clamp(0.0, 1.0));
            commands.spawn((AudioPlayer::new(handle), settings));
        }
    }
}

/// Keep the browser and native mixers on the same distance and direction
/// curve. Non-positional cues (UI and radio) bypass both effects.
pub fn event_stereo_mix(
    source: Option<Vec3>,
    listener_pos: Vec3,
    listener_right: Vec3,
) -> (f32, f32) {
    let Some(source) = source else {
        return (1.0, 0.0);
    };
    let delta = source - listener_pos;
    let distance = delta.length();
    let pan = if distance > 2.5 {
        let direction = delta.with_y(0.0).normalize_or_zero();
        (direction.dot(listener_right) * (distance / 12.0).min(1.0)).clamp(-0.92, 0.92)
    } else {
        0.0
    };
    (event_distance_gain(distance), pan)
}

// Bevy's spatial sink applies its own inverse-square attenuation. Stream the
// cached mono WAV with Web Audio's equal-power gains instead, so the existing
// 140 m falloff is applied exactly once. No per-shot PCM buffer is needed.
#[cfg(not(target_arch = "wasm32"))]
mod stereo {
    use super::*;
    use bevy::audio::{AddAudioSource, ChannelCount, Decodable, SampleRate, Source};

    pub fn register_stereo_audio(app: &mut App) {
        app.add_audio_source::<StereoShot>();
    }

    #[derive(Asset, TypePath)]
    pub(super) struct StereoShot {
        pub source: AudioSource,
        pub pan: f32,
    }

    impl Decodable for StereoShot {
        type Decoder = StereoDecoder;

        fn decoder(&self) -> StereoDecoder {
            let (right, left) = ((self.pan + 1.0) * std::f32::consts::FRAC_PI_4).sin_cos();
            StereoDecoder {
                input: self.source.decoder(),
                left,
                right,
                pending: None,
            }
        }
    }

    pub(super) struct StereoDecoder {
        input: <AudioSource as Decodable>::Decoder,
        left: f32,
        right: f32,
        pending: Option<f32>,
    }

    impl Iterator for StereoDecoder {
        type Item = f32;

        fn next(&mut self) -> Option<f32> {
            if let Some(right) = self.pending.take() {
                return Some(right);
            }
            let channels = self.input.channels().get();
            let mut mono = self.input.next()?;
            for _ in 1..channels {
                mono += self.input.next()?;
            }
            mono /= f32::from(channels);
            self.pending = Some(mono * self.right);
            Some(mono * self.left)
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
            self.input.total_duration()
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use stereo::register_stereo_audio;

/// Both mixers discard quiet, distant cues before they consume a WAV's cooldown.
pub fn event_distance_gain(distance: f32) -> f32 {
    let gain = (1.0 - distance / 140.0).clamp(0.0, 1.0);
    if gain >= 0.04 { gain } else { 0.0 }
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
                event_audio_cue_with_pos_opts(ev, lost_audio)
            {
                let (gain, pan) = event_stereo_mix(source, listener_pos, listener_right);
                if gain == 0.0 || !bank.allow_one_shot(&wav, now_secs, min_int) {
                    continue;
                }
                let Some(handle) = bank.load_or_get(&wav, vfs, audio_assets) else {
                    continue;
                };
                let volume = (bank.sfx_volume * (vol_scale * gain)).clamp(0.0, 1.0);
                let settings = PlaybackSettings::DESPAWN.with_volume(Volume::Linear(volume));
                // Match the browser's center deadband. This also leaves UI
                // and other non-positional clips in their original channels.
                if pan.abs() > 0.02
                    && let Some(source) = audio_assets.get(&handle).cloned()
                {
                    let shot = stereo::StereoShot { source, pan };
                    commands.queue(move |world: &mut World| {
                        let mut shots = world.resource_mut::<Assets<stereo::StereoShot>>();
                        let player = AudioPlayer(shots.add(shot));
                        world.spawn((player, settings));
                    });
                } else {
                    commands.spawn((AudioPlayer::new(handle), settings));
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
    fn combat_audio_falls_off_linearly_and_culls_quiet_sources() {
        assert_eq!(event_distance_gain(0.0), 1.0);
        assert_eq!(event_distance_gain(70.0), 0.5);
        assert!(event_distance_gain(134.0) > 0.04);
        assert_eq!(event_distance_gain(135.0), 0.0);
        assert_eq!(event_distance_gain(140.0), 0.0);
        assert_eq!(event_distance_gain(200.0), 0.0);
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
        };
        play_sim_events_audio(
            &mut world.commands(),
            &mut bank,
            &i82_vfs::MemoryOverlayProvider::new(),
            &mut Assets::default(),
            &[
                explosion(listener + Vec3::X * 150.0),
                explosion(listener + Vec3::Y * 70.0),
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
        assert_eq!(volumes, [bank.sfx_volume * 0.425, bank.sfx_volume * 0.58]);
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
        assert_eq!(
            mode_announcement_wav("Blue team has won!"),
            Some("bcheerup.wav")
        );
        assert_eq!(
            mode_announcement_wav("VICTORY - Taurus wins!"),
            Some("bcheerup.wav")
        );
        assert_eq!(
            mode_announcement_wav("Taurus has scored with Red team's trout!"),
            Some("bcheerup.wav")
        );
        assert_eq!(
            mode_announcement_wav("Taurus has saved Blue team's trout"),
            Some("magping.wav")
        );
        assert_eq!(
            mode_announcement_wav("Taurus has taken Red team's trout!"),
            Some("sirenon.wav")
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
            "Blue team has won!",
            "Taurus has scored with Red team's trout!",
            "Taurus has saved Blue team's trout",
            "Taurus has taken Red team's trout!",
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
            target_id: 1,
            attacker_id: 2,
            damage: 50.0,
            position: Vec3::ZERO,
            weapon_class: WeaponClass::Slug,
        })
        .expect("vehicle hit should produce audio cue");
        assert_eq!(cue.0, "wmgr1.wav");
    }

    #[test]
    fn transcodes_retail_ima_adpcm_vo_wav_to_pcm16() {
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
        assert_eq!(level_ambient_wav("m02"), Some("acountry.wav"));
        assert_eq!(level_ambient_wav("m05"), Some("avegtraf.wav"));
        assert_eq!(level_ambient_wav("m08"), Some("a49under.wav"));
        assert_eq!(level_ambient_wav("m03"), None);
    }

    #[test]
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
    fn wave10b_combat_and_world_wav_helpers_exist_in_vfs() {
        let expected = [
            (
                "empty_weapon_click_wav",
                empty_weapon_click_wav(),
                "wpnclick.wav",
            ),
            ("shield_deflect_wav", shield_deflect_wav(), "alrmshld.wav"),
            ("radar_warning_wav", radar_warning_wav(), "ckradar0.wav"),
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
    fn mode_announcer_vo_clips_exist_and_decode_from_ima_adpcm() {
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
        assert_eq!(
            ped_footstep_wav_opt(Some("Concrete"), false),
            Some("pconwalk.wav")
        );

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
}
