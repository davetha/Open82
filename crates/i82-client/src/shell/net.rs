use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use i82_sim::catalog::{ArenaInfo, GarageCatalog};
use i82_sim::modes::GameMode;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomSummaryDto {
    #[serde(alias = "room")]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub arena: String,
    pub mode: String,
    pub players: usize,
    pub max_players: usize,
    #[serde(default)]
    pub ai_bots: u8,
    #[serde(default)]
    pub sync_launch: bool,
    #[serde(default)]
    pub launched: bool,
    #[serde(default)]
    pub persistent: bool,
    #[serde(default)]
    pub has_password: bool,
    #[serde(default)]
    pub max_value: u32,
    #[serde(default)]
    pub max_weight_class: String,
    #[serde(default)]
    pub restrict_flags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LobbyPeerInfo {
    pub peer_id: u32,
    pub name: String,
    pub team: i32,
    pub vehicle: String,
    /// Chassis file of a car built in the garage, whose own file name says nothing.
    pub chassis: Option<String>,
    pub ready: bool,
    pub ping_ms: u32,
}

#[derive(Debug, Clone)]
pub enum NetEvent {
    RoomsLoaded(Vec<RoomSummaryDto>),
    RoomsError(String),
    RoomCreated { room_id: String, name: String },
    RoomCreateError(String),
    CatalogLoaded(Box<GarageCatalog>),
    CatalogError(String),
    ArenasLoaded(Vec<ArenaInfo>),
    WsOpened,
    WsMessage(String),
    WsClosed(String),
}

/// A lost connection that we are trying to get back.
pub struct Rejoin {
    packet: String,
    tries: u32,
    /// App time of the next try, or `None` while one is running.
    at: Option<f64>,
}

const REJOIN_TRIES: u32 = 6;

#[derive(Resource)]
pub struct ShellNetClient {
    pub server_base_url: String,
    events: Arc<Mutex<VecDeque<NetEvent>>>,
    /// Only the current connection writes here, so an old one cannot close a new room.
    ws_events: Arc<Mutex<VecDeque<NetEvent>>>,
    ws_handle: Option<PlatformWs>,
    /// Why the server refused us. The connection closes right after, with a vaguer reason.
    pub refused: Option<String>,
    /// The packet that got us into the current room.
    joined_with: Option<String>,
    /// Proves to the server that we are the player it just lost.
    pub resume_token: Option<String>,
    pub rejoin: Option<Rejoin>,
    /// Arena and mode the host has picked but not launched.
    pub next_match: Option<(String, String)>,
    /// Our car as the lost connection left it, for the reloaded match.
    pub wounds: Option<i82_sim::vehicle::CarWounds>,
    pub ws_connected: bool,
    pub rooms: Vec<RoomSummaryDto>,
    pub rooms_loading: bool,
    pub last_error: Option<String>,
    pub local_peer_id: Option<u32>,
    pub host_peer_id: Option<u32>,
    pub current_room_id: Option<String>,
    pub current_room_name: String,
    pub current_arena: String,
    pub current_mode: String,
    pub room_ai_bots: u8,
    pub room_ai_difficulty: u8,
    pub room_time_limit_min: u32,
    pub room_condition_limit: u32,
    pub room_potato_timer_sec: u32,
    pub room_team_count: u8,
    pub room_auto_respawn: bool,
    pub room_restrict_flags: Vec<String>,
    /// The host's own rules, without those of the arena.
    pub room_host_flags: Vec<String>,
    pub room_max_players: usize,
    pub room_max_value: u32,
    pub room_max_weight_class: String,
    pub sync_launch: bool,
    pub local_ready: bool,
    /// Seconds since the host last sent its parked cars.
    pub parked_accum: f32,
    pub local_team: i32,
    pub peers: Vec<LobbyPeerInfo>,
    pub chat_log: Vec<String>,
    pub pending_broken_props: Vec<u32>,
    pub pending_hurt_props: Vec<(u32, f32)>,
    pub hurt_accum: f32,
    pub pending_hazards: Vec<(
        u32,
        i82_sim::weapons::HazardKind,
        Vec3,
        f32,
        f32,
        Option<f32>,
    )>,
    pub pending_remote_custom_vdfs: std::collections::HashMap<u32, String>,
    pub last_rtt_ms: u32,
    pub rtt_ping_accum: f32,
    pub state_send_accum: f32,
    /// The level of this room is loaded. Before that the running game is an older one.
    pub in_match: bool,
    pub ping_accum: f32,
    pub paints: super::paint::PaintShare,
    pub last_sent_custom_vdf: Option<String>,
    pub last_sent_vdf_peer_count: usize,
    pub vdf_keepalive_accum: f32,
}

/// `Request::post` already carries a text Content-Type, and `insert` would only add a second one.
fn create_room_request(url: String, body_json: String) -> ehttp::Request {
    let mut req = ehttp::Request::post(url, body_json.into_bytes());
    req.headers = ehttp::Headers::new(&[("Accept", "*/*"), ("Content-Type", "application/json")]);
    req
}

impl ShellNetClient {
    pub fn new(default_base_url: String) -> Self {
        Self {
            server_base_url: default_base_url,
            events: Arc::new(Mutex::new(VecDeque::new())),
            ws_events: Arc::new(Mutex::new(VecDeque::new())),
            ws_handle: None,
            refused: None,
            joined_with: None,
            resume_token: None,
            rejoin: None,
            next_match: None,
            wounds: None,
            ws_connected: false,
            rooms: Vec::new(),
            rooms_loading: false,
            last_error: None,
            local_peer_id: None,
            host_peer_id: None,
            current_room_id: None,
            paints: Default::default(),
            current_room_name: String::new(),
            current_arena: "m10".to_string(),
            current_mode: "ctt".to_string(),
            room_ai_bots: 0,
            room_ai_difficulty: 1,
            room_time_limit_min: 10,
            room_condition_limit: 0,
            room_potato_timer_sec: 45,
            room_team_count: 0,
            room_auto_respawn: false,
            room_restrict_flags: Vec::new(),
            room_host_flags: Vec::new(),
            room_max_players: 8,
            room_max_value: 0,
            room_max_weight_class: String::new(),
            sync_launch: false,
            local_ready: false,
            parked_accum: 0.0,
            local_team: 0,
            peers: Vec::new(),
            chat_log: Vec::new(),
            pending_broken_props: Vec::new(),
            pending_hurt_props: Vec::new(),
            hurt_accum: 0.0,
            pending_hazards: Vec::new(),
            pending_remote_custom_vdfs: std::collections::HashMap::new(),
            last_rtt_ms: 0,
            rtt_ping_accum: 0.0,
            state_send_accum: 0.0,
            in_match: false,
            ping_accum: 0.0,
            last_sent_custom_vdf: None,
            last_sent_vdf_peer_count: 0,
            vdf_keepalive_accum: 0.0,
        }
    }

    pub fn room_low_gravity(&self) -> bool {
        self.room_restrict_flags
            .iter()
            .any(|f| f == crate::shell::state::LOW_GRAVITY_FLAG)
    }

    pub fn room_weather(&self) -> i82_formats::ascii::WeatherKind {
        use crate::shell::state::{LOST_WEATHERS, lost_weather_index};
        LOST_WEATHERS[lost_weather_index(&self.room_restrict_flags)].0
    }

    pub fn is_host(&self) -> bool {
        self.local_peer_id.is_some() && self.local_peer_id == self.host_peer_id
    }

    /// Teams in the current game: two for the trout, the host's choice for Kill Fest and Scored, else none.
    pub fn team_count(&self) -> i32 {
        match GameMode::from_str_lossy(&self.current_mode) {
            GameMode::CaptureTheTrout => 2,
            GameMode::KillFest | GameMode::Scored if self.room_team_count >= 2 => {
                i32::from(self.room_team_count)
            }
            _ => 0,
        }
    }

    /// Shows a line in the lobby chat and on the HUD.
    pub fn announce(&mut self, sim: Option<&mut crate::ActiveSim>, line: String) {
        self.chat_log.push(line.clone());
        if self.chat_log.len() > 64 {
            self.chat_log.remove(0);
        }
        if let Some(sim) = sim {
            sim.session.push_feed(line);
        }
    }

    pub fn ws_url(&self) -> String {
        let base = self.server_base_url.trim().trim_end_matches('/');
        if let Some(rest) = base.strip_prefix("https://") {
            format!("wss://{rest}/ws")
        } else if let Some(rest) = base.strip_prefix("http://") {
            format!("ws://{rest}/ws")
        } else if base.starts_with("ws://") || base.starts_with("wss://") {
            if base.ends_with("/ws") {
                base.to_string()
            } else {
                format!("{base}/ws")
            }
        } else {
            format!("ws://{base}/ws")
        }
    }

    pub fn http_url(&self, path: &str) -> String {
        let base = self.server_base_url.trim().trim_end_matches('/');
        let base = if base.starts_with("http://") || base.starts_with("https://") {
            base.to_string()
        } else {
            format!("http://{base}")
        };
        format!("{base}{path}")
    }

    /// Where the room keeps the files of its players.
    pub fn room_files_url(&self) -> Option<String> {
        let room = self.current_room_id.as_deref()?;
        let mut part = String::new();
        for b in room.bytes() {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                part.push(char::from(b));
            } else {
                part.push_str(&format!("%{b:02X}"));
            }
        }
        Some(self.http_url(&format!("/api/rooms/{part}/mods")))
    }

    pub fn fetch_rooms(&mut self) {
        self.rooms_loading = true;
        self.last_error = None;
        let events = self.events.clone();
        let req = ehttp::Request::get(self.http_url("/api/rooms"));
        ehttp::fetch(req, move |res| {
            let mut q = events.lock().unwrap();
            match res {
                Ok(resp) if resp.ok => {
                    match serde_json::from_slice::<Vec<RoomSummaryDto>>(&resp.bytes) {
                        Ok(list) => q.push_back(NetEvent::RoomsLoaded(list)),
                        Err(err) => q.push_back(NetEvent::RoomsError(format!("rooms json: {err}"))),
                    }
                }
                Ok(resp) => q.push_back(NetEvent::RoomsError(format!(
                    "HTTP {}: {}",
                    resp.status, resp.status_text
                ))),
                Err(err) => q.push_back(NetEvent::RoomsError(err)),
            }
        });
    }

    pub fn fetch_remote_catalog(&mut self) {
        let events = self.events.clone();
        let req = ehttp::Request::get(self.http_url("/api/garage"));
        ehttp::fetch(req, move |res| {
            let mut q = events.lock().unwrap();
            match res {
                Ok(resp) if resp.ok => match serde_json::from_slice::<GarageCatalog>(&resp.bytes) {
                    Ok(cat) => q.push_back(NetEvent::CatalogLoaded(Box::new(cat))),
                    Err(e) => q.push_back(NetEvent::CatalogError(format!(
                        "Garage catalog parse error: {e}"
                    ))),
                },
                Ok(resp) => q.push_back(NetEvent::CatalogError(format!(
                    "Garage catalog HTTP {}",
                    resp.status
                ))),
                Err(e) => q.push_back(NetEvent::CatalogError(format!(
                    "Garage catalog fetch failed: {e}"
                ))),
            }
        });
        let events2 = self.events.clone();
        let req2 = ehttp::Request::get(self.http_url("/api/arenas"));
        ehttp::fetch(req2, move |res| {
            let mut q = events2.lock().unwrap();
            match res {
                Ok(resp) if resp.ok => {
                    match serde_json::from_slice::<Vec<ArenaInfo>>(&resp.bytes) {
                        Ok(arenas) => q.push_back(NetEvent::ArenasLoaded(arenas)),
                        Err(e) => q.push_back(NetEvent::CatalogError(format!(
                            "Arenas list parse error: {e}"
                        ))),
                    }
                }
                Ok(resp) => q.push_back(NetEvent::CatalogError(format!(
                    "Arenas list HTTP {}",
                    resp.status
                ))),
                Err(e) => q.push_back(NetEvent::CatalogError(format!(
                    "Arenas list fetch failed: {e}"
                ))),
            }
        });
    }

    pub fn create_room(&mut self, body_json: String) {
        self.last_error = None;
        let events = self.events.clone();
        let req = create_room_request(self.http_url("/api/rooms"), body_json);
        ehttp::fetch(req, move |res| {
            let mut q = events.lock().unwrap();
            match res {
                Ok(resp) if resp.ok => {
                    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&resp.bytes) {
                        let room_id = v
                            .get("room")
                            .or_else(|| v.get("id"))
                            .and_then(|s| s.as_str())
                            .unwrap_or("room")
                            .to_string();
                        let name = v
                            .get("name")
                            .and_then(|s| s.as_str())
                            .unwrap_or(&room_id)
                            .to_string();
                        q.push_back(NetEvent::RoomCreated { room_id, name });
                    } else {
                        q.push_back(NetEvent::RoomCreateError("invalid room response".into()));
                    }
                }
                Ok(resp) => {
                    let body = String::from_utf8_lossy(&resp.bytes);
                    q.push_back(NetEvent::RoomCreateError(format!(
                        "HTTP {}: {}",
                        resp.status,
                        body.trim()
                    )));
                }
                Err(err) => q.push_back(NetEvent::RoomCreateError(err)),
            }
        });
    }

    pub fn connect_ws(&mut self, join_packet_json: String) {
        self.disconnect_ws();
        self.joined_with = Some(join_packet_json.clone());
        let url = self.ws_url();
        let events = self.ws_events.clone();
        match PlatformWs::connect(&url, join_packet_json, events) {
            Ok(ws) => {
                self.ws_handle = Some(ws);
                self.last_error = None;
            }
            Err(err) => {
                self.last_error = Some(err);
            }
        }
    }

    /// Call before `disconnect_ws` clears the room. `None` if there is no point in trying again.
    pub fn plan_rejoin(&mut self, now: f64) -> Option<Rejoin> {
        let tries = match self.rejoin.take() {
            _ if self.refused.is_some() => return None,
            Some(old) => old.tries,
            None if self.local_peer_id.is_some() => 0,
            None => return None,
        };
        let mut packet = self.joined_with.clone()?;
        if let Some(token) = &self.resume_token
            && let Ok(mut join) = serde_json::from_str::<serde_json::Value>(&packet)
        {
            join["resume"] = token.as_str().into();
            packet = join.to_string();
        }
        (tries < REJOIN_TRIES).then_some(Rejoin {
            packet,
            tries: tries + 1,
            at: Some(now + f64::from(tries + 1) * 1.5),
        })
    }

    pub fn rejoin_when_due(&mut self, now: f64) {
        let Some(mut rejoin) = self.rejoin.take_if(|r| r.at.is_some_and(|at| now >= at)) else {
            return;
        };
        self.connect_ws(rejoin.packet.clone());
        if self.ws_handle.is_none() {
            // A failure that is known at once sends no event.
            rejoin.tries += 1;
            rejoin.at = Some(now + 5.0);
        } else {
            rejoin.at = None;
        }
        self.rejoin = Some(rejoin).filter(|r| r.tries <= REJOIN_TRIES);
    }

    pub fn disconnect_ws(&mut self) {
        if let Some(ws) = self.ws_handle.take() {
            ws.close();
        }
        self.ws_events = Arc::new(Mutex::new(VecDeque::new()));
        self.refused = None;
        self.joined_with = None;
        self.resume_token = None;
        self.rejoin = None;
        self.next_match = None;
        self.ws_connected = false;
        self.last_sent_custom_vdf = None;
        self.last_sent_vdf_peer_count = 0;
        self.vdf_keepalive_accum = 0.0;
        self.local_peer_id = None;
        self.host_peer_id = None;
        self.current_room_id = None;
        self.peers.clear();
        self.pending_broken_props.clear();
        self.pending_hurt_props.clear();
        self.pending_hazards.clear();
        self.pending_remote_custom_vdfs.clear();
        self.room_ai_bots = 0;
        self.room_ai_difficulty = 1;
        self.last_rtt_ms = 0;
        self.local_ready = false;
    }

    pub fn chosen_match(&self) -> (String, String) {
        self.next_match
            .clone()
            .unwrap_or_else(|| (self.current_arena.clone(), self.current_mode.clone()))
    }

    /// In a room that starts together the others see the choice at once. Any other room would
    /// drive off, so there it waits for "Launch Match".
    pub fn choose_match(&mut self, arena: String, mode: String) {
        if !self.is_host() {
        } else if self.sync_launch {
            self.send_match(&arena, &mode);
        } else {
            self.next_match = Some((arena, mode));
        }
    }

    pub fn send_match(&self, arena: &str, mode: &str) {
        self.send_ws_json(
            serde_json::json!({
                "type": "set_match",
                "arena": arena,
                "mode": mode,
                "ai_bots": self.room_ai_bots,
                "ai_difficulty": self.room_ai_difficulty,
                "sync_launch": self.sync_launch,
            })
            .to_string(),
        );
    }

    /// Oil, fire or a mine for a level that is not running yet.
    pub fn keep_hazard(&mut self, h: &serde_json::Value, life: Option<f32>) {
        use i82_sim::weapons::HazardKind;
        let number = |key: &str| h.get(key).and_then(|x| x.as_f64()).map(|n| n as f32);
        let kind = match h.get("kind").and_then(|s| s.as_str()) {
            Some("fire") => HazardKind::FirePatch,
            Some("mine") => HazardKind::ProximityMine,
            _ => HazardKind::OilSlick,
        };
        self.pending_hazards.push((
            h.get("peer_id").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
            kind,
            super::json_vec3(h.get("pos")),
            number("radius").unwrap_or(3.0),
            number("damage").unwrap_or(0.0),
            life,
        ));
    }

    /// The setup part of a welcome or a changed match. True if it differs from before.
    pub fn take_setup(&mut self, v: &serde_json::Value) -> bool {
        let old = (
            self.room_max_players,
            self.room_time_limit_min,
            self.room_condition_limit,
            self.room_potato_timer_sec,
            self.room_max_value,
            self.room_max_weight_class.clone(),
            self.room_host_flags.clone(),
            self.room_auto_respawn,
        );
        let number = |key: &str| v.get(key).and_then(|x| x.as_u64()).map(|n| n as u32);
        self.room_max_players = number("max_players").map_or(old.0, |n| n as usize);
        self.room_time_limit_min = number("time_limit_min").unwrap_or(old.1);
        self.room_condition_limit = number("condition_limit").unwrap_or(old.2);
        self.room_potato_timer_sec = number("potato_timer_sec").unwrap_or(old.3);
        self.room_max_value = number("max_value").unwrap_or(old.4);
        if let Some(class) = v.get("max_weight_class").and_then(|s| s.as_str()) {
            self.room_max_weight_class = class.to_string();
        }
        if let Some(flags) = v.get("host_flags").and_then(|a| a.as_array()) {
            self.room_host_flags = flags
                .iter()
                .filter_map(|f| f.as_str().map(str::to_string))
                .collect();
        }
        if let Some(on) = v.get("auto_respawn").and_then(|b| b.as_bool()) {
            self.room_auto_respawn = on;
        }
        old != (
            self.room_max_players,
            self.room_time_limit_min,
            self.room_condition_limit,
            self.room_potato_timer_sec,
            self.room_max_value,
            self.room_max_weight_class.clone(),
            self.room_host_flags.clone(),
            self.room_auto_respawn,
        )
    }

    pub fn send_ws_json(&self, text: String) {
        if let Some(ws) = &self.ws_handle {
            ws.send(text);
        }
    }

    pub fn drain_events(&self) -> Vec<NetEvent> {
        let mut all: Vec<_> = self.events.lock().unwrap().drain(..).collect();
        all.extend(self.ws_events.lock().unwrap().drain(..));
        all
    }

    /// 0 for whoever joined first. The same on every machine.
    pub fn place_in_room(&self) -> usize {
        let Some(own) = self.local_peer_id else {
            return 0;
        };
        self.peers.iter().filter(|p| p.peer_id < own).count()
    }

    /// The same among the players of one's own team.
    pub fn place_in_team(&self) -> usize {
        let Some(own) = self.local_peer_id else {
            return 0;
        };
        let mates = self.peers.iter().filter(|p| p.team == self.local_team);
        mates.filter(|p| p.peer_id < own).count()
    }

    /// Earlier packets are still waiting to leave, so a newer position can take their place.
    pub fn upload_is_behind(&self) -> bool {
        self.ws_handle.as_ref().is_some_and(PlatformWs::is_behind)
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct PlatformWs {
    outbound: std::sync::mpsc::Sender<String>,
    waiting: Arc<std::sync::atomic::AtomicUsize>,
    closed: Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(not(target_arch = "wasm32"))]
impl PlatformWs {
    fn connect(
        url: &str,
        first_message: String,
        events: Arc<Mutex<VecDeque<NetEvent>>>,
    ) -> Result<Self, String> {
        use std::io::ErrorKind;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::Duration;

        let url_owned = url.to_string();
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        let closed = Arc::new(AtomicBool::new(false));
        let closed_bg = closed.clone();

        let _ = tx.send(first_message);
        let waiting = Arc::new(std::sync::atomic::AtomicUsize::new(1));
        let waiting_bg = waiting.clone();

        std::thread::Builder::new()
            .name("open82-ws".to_string())
            .spawn(move || {
                let host_port = parse_ws_host_port(&url_owned);
                let stream = match host_port
                    .and_then(|hp| connect_soon(&hp).map_err(|e| format!("TCP connect {hp}: {e}")))
                {
                    Ok(s) => s,
                    Err(err) => {
                        events.lock().unwrap().push_back(NetEvent::WsClosed(err));
                        return;
                    }
                };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
                let (mut socket, _) = match tungstenite::client_tls(url_owned.as_str(), stream) {
                    Ok(pair) => pair,
                    Err(err) => {
                        events
                            .lock()
                            .unwrap()
                            .push_back(NetEvent::WsClosed(format!("WS handshake: {err}")));
                        return;
                    }
                };
                match socket.get_ref() {
                    tungstenite::stream::MaybeTlsStream::Plain(s) => {
                        let _ = s.set_read_timeout(Some(Duration::from_millis(25)));
                        let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
                    }
                    tungstenite::stream::MaybeTlsStream::Rustls(tls) => {
                        let _ = tls
                            .get_ref()
                            .set_read_timeout(Some(Duration::from_millis(25)));
                        let _ = tls
                            .get_ref()
                            .set_write_timeout(Some(Duration::from_secs(5)));
                    }
                    _ => {}
                }
                events.lock().unwrap().push_back(NetEvent::WsOpened);

                while !closed_bg.load(Ordering::Relaxed) {
                    while let Ok(msg) = rx.try_recv() {
                        if let Err(err) = socket.send(tungstenite::Message::Text(msg.into())) {
                            events
                                .lock()
                                .unwrap()
                                .push_back(NetEvent::WsClosed(format!("WS send: {err}")));
                            return;
                        }
                        waiting_bg.fetch_sub(1, Ordering::Relaxed);
                    }
                    match socket.read() {
                        Ok(tungstenite::Message::Text(txt)) => {
                            events
                                .lock()
                                .unwrap()
                                .push_back(NetEvent::WsMessage(txt.to_string()));
                        }
                        Ok(tungstenite::Message::Close(frame)) => {
                            let reason = frame
                                .map(|f| f.reason.to_string())
                                .filter(|r| !r.is_empty())
                                .unwrap_or_else(|| "Disconnected by server".into());
                            events.lock().unwrap().push_back(NetEvent::WsClosed(reason));
                            return;
                        }
                        Ok(_) => {}
                        Err(tungstenite::Error::Io(ref io_err))
                            if matches!(
                                io_err.kind(),
                                ErrorKind::WouldBlock | ErrorKind::TimedOut
                            ) => {}
                        Err(err) => {
                            events
                                .lock()
                                .unwrap()
                                .push_back(NetEvent::WsClosed(format!("WS read: {err}")));
                            return;
                        }
                    }
                }
                let _ = socket.close(None);
            })
            .map_err(|e| format!("spawn ws thread: {e}"))?;

        Ok(Self {
            outbound: tx,
            waiting,
            closed,
        })
    }

    fn send(&self, text: String) {
        self.waiting
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let _ = self.outbound.send(text);
    }

    fn is_behind(&self) -> bool {
        self.waiting.load(std::sync::atomic::Ordering::Relaxed) > 8
    }

    fn close(self) {
        self.closed
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

// The system's own limit is minutes for a server that never answers.
#[cfg(not(target_arch = "wasm32"))]
fn connect_soon(host_port: &str) -> std::io::Result<std::net::TcpStream> {
    use std::net::{TcpStream, ToSocketAddrs};
    let mut last = std::io::Error::other("no address found");
    for address in host_port.to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, std::time::Duration::from_secs(8)) {
            Ok(stream) => return Ok(stream),
            Err(err) => last = err,
        }
    }
    Err(last)
}

#[cfg(not(target_arch = "wasm32"))]
fn parse_ws_host_port(url: &str) -> Result<String, String> {
    let (rest, default_port) = if let Some(r) = url
        .strip_prefix("wss://")
        .or_else(|| url.strip_prefix("https://"))
    {
        (r, 443u16)
    } else if let Some(r) = url
        .strip_prefix("ws://")
        .or_else(|| url.strip_prefix("http://"))
    {
        (r, 80u16)
    } else {
        return Err("Unsupported WebSocket URL scheme (expected ws:// or wss://)".to_string());
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() {
        return Err("Empty server host".to_string());
    }
    if authority.contains(':') {
        Ok(authority.to_string())
    } else {
        Ok(format!("{authority}:{default_port}"))
    }
}

#[cfg(target_arch = "wasm32")]
struct PlatformWs {
    ws: web_sys::WebSocket,
    pending: Arc<Mutex<Vec<String>>>,
    _on_open: wasm_bindgen::closure::Closure<dyn FnMut()>,
    _on_msg: wasm_bindgen::closure::Closure<dyn FnMut(web_sys::MessageEvent)>,
    _on_close: wasm_bindgen::closure::Closure<dyn FnMut(web_sys::CloseEvent)>,
}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for PlatformWs {}
#[cfg(target_arch = "wasm32")]
unsafe impl Sync for PlatformWs {}

#[cfg(target_arch = "wasm32")]
impl PlatformWs {
    fn connect(
        url: &str,
        first_message: String,
        events: Arc<Mutex<VecDeque<NetEvent>>>,
    ) -> Result<Self, String> {
        use wasm_bindgen::JsCast;
        use wasm_bindgen::closure::Closure;

        let ws = web_sys::WebSocket::new(url).map_err(|e| format!("{e:?}"))?;
        let pending = Arc::new(Mutex::new(vec![first_message]));

        let ws_open = ws.clone();
        let pending_open = pending.clone();
        let ev_open = events.clone();
        let on_open = Closure::wrap(Box::new(move || {
            let queued: Vec<String> = pending_open.lock().unwrap().drain(..).collect();
            for m in queued {
                let _ = ws_open.send_with_str(&m);
            }
            ev_open.lock().unwrap().push_back(NetEvent::WsOpened);
        }) as Box<dyn FnMut()>);
        ws.set_onopen(Some(on_open.as_ref().unchecked_ref()));

        let ev_msg = events.clone();
        let on_msg = Closure::wrap(Box::new(move |e: web_sys::MessageEvent| {
            if let Some(txt) = e.data().as_string() {
                ev_msg.lock().unwrap().push_back(NetEvent::WsMessage(txt));
            }
        }) as Box<dyn FnMut(web_sys::MessageEvent)>);
        ws.set_onmessage(Some(on_msg.as_ref().unchecked_ref()));

        let ev_close = events.clone();
        let on_close = Closure::wrap(Box::new(move |e: web_sys::CloseEvent| {
            let reason = if e.reason().is_empty() {
                format!("Closed ({})", e.code())
            } else {
                e.reason()
            };
            ev_close
                .lock()
                .unwrap()
                .push_back(NetEvent::WsClosed(reason));
        }) as Box<dyn FnMut(web_sys::CloseEvent)>);
        ws.set_onclose(Some(on_close.as_ref().unchecked_ref()));

        // An error is always followed by a close event, which knows more.
        Ok(Self {
            ws,
            pending,
            _on_open: on_open,
            _on_msg: on_msg,
            _on_close: on_close,
        })
    }

    fn send(&self, text: String) {
        if self.ws.ready_state() == web_sys::WebSocket::OPEN {
            let _ = self.ws.send_with_str(&text);
        } else {
            self.pending.lock().unwrap().push(text);
        }
    }

    fn is_behind(&self) -> bool {
        self.ws.buffered_amount() > 8192
    }

    fn close(self) {
        self.ws.set_onopen(None);
        self.ws.set_onmessage(None);
        self.ws.set_onclose(None);
        let _ = self.ws.close();
    }
}

pub fn default_server_base_url() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(win) = web_sys::window()
            && let Ok(origin) = win.location().origin()
            && !origin.is_empty()
            && origin != "null"
        {
            return origin;
        }
        "http://127.0.0.1:8080".to_string()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::env::var("OPEN82_SERVER_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".to_string())
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn launch_local_server_binary(game_dir: Option<&std::path::PathBuf>) -> String {
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    if std::net::TcpStream::connect("127.0.0.1:8080").is_ok() {
        return "Local Open82 server is already running on 127.0.0.1:8080".to_string();
    }
    let exe_name = if cfg!(target_os = "windows") {
        "open82-server.exe"
    } else {
        "open82-server"
    };
    let dev_name = if cfg!(target_os = "windows") {
        "i82-server.exe"
    } else {
        "i82-server"
    };
    let mut candidates: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    if let Ok(cur) = std::env::current_exe()
        && let Some(dir) = cur.parent()
    {
        let web_dir = dir.join("web");
        let wd = web_dir.is_dir().then_some(web_dir);
        for name in [exe_name, dev_name] {
            let p = dir.join(name);
            if p.is_file() {
                candidates.push((p, wd.clone()));
            }
        }
    }
    candidates.push((PathBuf::from(exe_name), None));
    for (bin, web_dir) in candidates {
        let mut cmd = Command::new(&bin);
        cmd.arg("--no-open");
        if let Some(gd) = game_dir {
            cmd.arg("--game-dir").arg(gd);
        }
        if let Some(wd) = web_dir {
            cmd.arg("--web-dir").arg(wd);
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if cmd.spawn().is_ok() {
            return format!(
                "Started local server ({}) on http://127.0.0.1:8080",
                bin.display()
            );
        }
    }
    "Could not locate open82-server beside open82.".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_match_is_rejoined_but_not_forever_and_not_after_a_kick() {
        let lost = || {
            let mut net = ShellNetClient::new("http://127.0.0.1:1".to_string());
            net.joined_with = Some("{}".to_string());
            net.local_peer_id = Some(7);
            net
        };
        let mut net = lost();
        net.resume_token = Some("t1".to_string());
        let first = net.plan_rejoin(10.).expect("a first try");
        assert_eq!(first.packet, r#"{"resume":"t1"}"#);
        let mut net = lost();
        let mut tries = 0;
        while let Some(next) = net.plan_rejoin(10.) {
            assert!(next.at > Some(10.));
            net.local_peer_id = None;
            net.rejoin = Some(next);
            tries += 1;
        }
        assert_eq!(tries, REJOIN_TRIES);
        let mut kicked = lost();
        kicked.refused = Some("kicked".to_string());
        assert!(kicked.plan_rejoin(10.).is_none());
        let mut never_in = lost();
        never_in.local_peer_id = None;
        assert!(never_in.plan_rejoin(10.).is_none());
    }

    #[test]
    fn create_room_sends_one_content_type() {
        let req = create_room_request("http://host/api/rooms".into(), "{}".into());
        let types: Vec<_> = req
            .headers
            .headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case("content-type"))
            .map(|(_, v)| v.as_str())
            .collect();
        assert_eq!(types, ["application/json"]);
    }

    #[test]
    fn wave162_net_ws_url_normalization() {
        let c1 = ShellNetClient::new("http://127.0.0.1:8080".into());
        assert_eq!(c1.ws_url(), "ws://127.0.0.1:8080/ws");
        let c2 = ShellNetClient::new("https://open82.example.com/".into());
        assert_eq!(c2.ws_url(), "wss://open82.example.com/ws");
        let c3 = ShellNetClient::new("192.168.1.50:8080".into());
        assert_eq!(c3.ws_url(), "ws://192.168.1.50:8080/ws");
        assert_eq!(
            c3.http_url("/api/rooms"),
            "http://192.168.1.50:8080/api/rooms"
        );
    }
}
