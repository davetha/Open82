use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use i82_audio::I82AudioBank;
use i82_render::{I82RenderConfig, RealismOptions};
use i82_sim::catalog::{LOST_VEHICLES, TRAINING_MISSIONS, TRIP_MISSIONS};
use i82_sim::modes::GameMode;
use i82_ui::{HudDisplayOptions, LensFlareOverlayState, UiScaleOverride};

use crate::pad_map::{JOBS, button_name};
use crate::shell::art::ShellArtCache;
use crate::shell::drag::BayCell;
use crate::shell::garage::{
    cell_occupant_map, cell_usable, find_weapon, grid_for_vehicle, grid_plate_rim_for_state,
    part_allowed_in_space, part_banned_by_room, room_rule_violations, weapons_with_lost,
};
use crate::shell::net::ShellNetClient;
use crate::shell::state::{
    ALL_GAME_MODES, DropdownId, GraphicsPreset, HOST_BUDGETS, HOST_POTATO_TIMES, HOST_TIMES,
    KEYBIND_LABELS, LOST_AUDIO_PER_PAGE, LOST_WEATHERS, LOW_GRAVITY_FLAG, ONLINE_GAME_MODES,
    RETAIL_RESTRICT_FLAGS, SCORE_LIMITS, ShellCatalogRes, ShellScreen, ShellState, TextFieldId,
    WEIGHT_CLASS_LIMITS, get_keybind, level_title, lost_weather_index,
};
use crate::shell::{room_team_name, team_color_name};
use crate::{ActiveVfs, RearViewMirrorEnabled};

#[derive(Resource, Default)]
pub struct PendingShellActions {
    pub actions: Vec<ShellAction>,
    pub last_hovered_key: Option<String>,
    pub hover_entered: bool,
    /// The pause menu was open in the last frame.
    pub was_paused: bool,
    /// The file window that is open beside the game, if any.
    #[cfg(not(target_arch = "wasm32"))]
    pub dialog: Option<std::sync::Mutex<std::sync::mpsc::Receiver<Option<ShellAction>>>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl PendingShellActions {
    /// Opens a file window beside the game; the pick comes back as `FilePicked`.
    pub fn ask(
        &mut self,
        what: PickedFor,
        dialog: impl FnOnce() -> Option<std::path::PathBuf> + Send + 'static,
    ) {
        if self.dialog.is_none() {
            let answer = crate::native_dialog::open(move || {
                dialog().map(|path| ShellAction::FilePicked(what, path))
            });
            self.dialog = Some(std::sync::Mutex::new(answer));
        }
    }
}

#[derive(Component, Clone)]
pub struct ShellSpriteButton {
    pub normal: Handle<Image>,
    pub hover: Handle<Image>,
    pub pressed: Handle<Image>,
}

#[derive(Clone)]
struct ShellChromeSprites {
    push_normal: Handle<Image>,
    push_hover: Handle<Image>,
    push_pressed: Handle<Image>,
    small_normal: Handle<Image>,
    small_hover: Handle<Image>,
    small_pressed: Handle<Image>,
    key_red_normal: Handle<Image>,
    key_red_hover: Handle<Image>,
    key_red_pressed: Handle<Image>,
    key_orange_normal: Handle<Image>,
    key_orange_hover: Handle<Image>,
    key_orange_pressed: Handle<Image>,
    key_blue_normal: Handle<Image>,
    key_blue_hover: Handle<Image>,
    key_blue_pressed: Handle<Image>,
    key_green_normal: Handle<Image>,
    key_green_hover: Handle<Image>,
    key_green_pressed: Handle<Image>,
    /// The row of ten red lamps beside each volume, none to all lit.
    lamps: Vec<Handle<Image>>,
}

impl ShellChromeSprites {
    fn resolve(
        art: &mut ShellArtCache,
        vfs: &dyn i82_vfs::VfsProvider,
        images: &mut Assets<Image>,
    ) -> Self {
        let lamps = (0..=10)
            .filter_map(|n| art.ensure(&format!("sopled{n:02}.rim"), vfs, images))
            .collect();
        let mut triple = |norm: &str, hov: &str, prs: &str| {
            let n = art.ensure(norm, vfs, images).unwrap_or_default();
            let h = art.ensure(hov, vfs, images).unwrap_or_else(|| n.clone());
            let p = art.ensure(prs, vfs, images).unwrap_or_else(|| h.clone());
            (n, h, p)
        };
        let (push_normal, push_hover, push_pressed) =
            triple("smannn11.rim", "smannn12.rim", "smannn13.rim");
        let (small_normal, small_hover, small_pressed) =
            triple("ssbnm11.rim", "ssbnm12.rim", "ssbnm13.rim");
        let (key_red_normal, key_red_hover, key_red_pressed) =
            triple("sgbnrd11.rim", "sgbnrd12.rim", "sgbnrd13.rim");
        let (key_orange_normal, key_orange_hover, key_orange_pressed) =
            triple("sgbnor11.rim", "sgbnor12.rim", "sgbnor13.rim");
        let (key_blue_normal, key_blue_hover, key_blue_pressed) =
            triple("sgbnbl11.rim", "sgbnbl12.rim", "sgbnbl13.rim");
        let (key_green_normal, key_green_hover, key_green_pressed) =
            triple("sgbngr11.rim", "sgbngr12.rim", "sgbngr13.rim");
        Self {
            push_normal,
            push_hover,
            push_pressed,
            small_normal,
            small_hover,
            small_pressed,
            key_red_normal,
            key_red_hover,
            key_red_pressed,
            key_orange_normal,
            key_orange_hover,
            key_orange_pressed,
            key_blue_normal,
            key_blue_hover,
            key_blue_pressed,
            key_green_normal,
            key_green_hover,
            key_green_pressed,
            lamps,
        }
    }
}

#[derive(Clone, Copy)]
enum KeyColor {
    Red,
    Orange,
    Blue,
    Green,
}

#[derive(Component, Clone, Copy)]
pub struct ShellModalLayer;

#[derive(Component, Clone, Copy)]
pub struct ShellHoverBg {
    pub normal: Color,
    pub hover: Color,
    pub border_normal: Color,
    pub border_hover: Color,
}

#[derive(Component)]
pub struct ShellUiRoot;

#[derive(Component)]
pub struct ShellConsoleRoot;

#[derive(Component)]
pub struct ShellUiContent;

#[derive(Component)]
pub struct LoadingScreenRoot;

#[derive(Component)]
pub struct LoadingScreenContent;

#[derive(Component)]
pub struct ShellChatBarRoot;

/// What a desktop file window was opened for.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug)]
pub enum PickedFor {
    SaveVdf { filename: String, text: String },
    LoadVdf,
    Paint,
    SavePaint(Vec<u8>),
    GameFolder,
    CustomMap,
}

#[derive(Component, Clone, Debug)]
pub enum ShellAction {
    Nav(ShellScreen),
    ResumeOrQuickDrive,
    RestartCurrent,
    SaveMoment,
    LoadMoment,
    ExitToMainMenu,
    /// Starts the campaign over at the first mission.
    NewTrip,
    LaunchTrip(&'static str),
    TripSaveToSlot(usize),
    TripLoadFromSlot(usize),
    TripDeleteSlot(usize),
    ExportSave,
    ImportSave,
    LaunchTraining(&'static str),
    LaunchInstantPreset(usize),
    LaunchInstantAction,
    CycleIaArena(i32),
    CycleIaMode(i32),
    CycleIaVehicle(i32),
    CycleIaBots(i32),
    CycleIaSkill(i32),
    CycleIaTime(i32),
    CycleIaCondition(i32),
    ToggleIaCustomRoster,
    ToggleIaLowGravity,
    ToggleIaLandMines,
    CycleIaWeather,
    HostCycleWeather,
    CycleCustomBotLevel(usize, i32),
    CycleCustomBotVehicle(usize),
    CycleCustomBotTeam(usize),
    FocusField(TextFieldId),
    ToggleDropdown(DropdownId),
    CloseDropdown,
    DropdownPage(usize),
    SelectDropdownOption(DropdownId, usize),
    MpRefreshRooms,
    MpRoomPageDelta(i32),
    MpJoinRoom {
        room_id: String,
        arena: String,
        mode: String,
    },
    MpLeaveRoom,
    MpToggleReady,
    MpCycleTeam,
    MpLaunchMatch,
    MpCycleChatChannel,
    MpSendChat,
    MpKickPeer(u32),
    MpHostCycleArena(i32),
    MpHostCycleMode(i32),
    MpStartLocalServer,
    HostCycleArena(i32),
    HostCycleMode(i32),
    HostCycleMaxPlayers(i32),
    HostCycleBots(i32),
    HostCycleTeams,
    HostCycleSkill(i32),
    HostCycleWeightClass(i32),
    HostCycleMaxValue(i32),
    HostToggleRestrict(&'static str),
    HostToggleSyncLaunch,
    HostToggleAutoRespawn,
    HostCreateAndJoin,
    /// The host's form again, for the room that is open.
    MpChangeSetup,
    GarageSelectSpace(usize),
    GarageSetPartFilter(u8),
    GarageSelectPart(usize),
    GaragePartPage(i32),
    GarageCycleVariant(i32),
    GarageKeepOwn,
    GarageDeleteOwn,
    GarageClickCell(u32, u32),
    GarageClickBayCell(usize, u32, u32),
    GarageDropPart {
        part: usize,
        from: Option<BayCell>,
        /// Where its top left corner may go, the best place first.
        corners: Vec<BayCell>,
        under: Option<BayCell>,
        off_car: bool,
    },
    GarageAutoPlaceSelected,
    GarageClearSpace,
    GarageRestoreStock,
    GarageTogglePartInfo,
    GarageToggleCarInfo,
    IaSaveGame,
    IaLoadGame(usize),
    IaDeleteGame(usize),
    GarageRevert,
    GarageSaveVdf,
    GarageLoadVdf,
    #[cfg(not(target_arch = "wasm32"))]
    FilePicked(PickedFor, std::path::PathBuf),
    GarageCycleUpgrade(u8, i32),
    GarageEquipAndDrive,
    /// Opens the garage on the trip's car.
    TripCustomize,
    /// Leaves it again: `true` buys the changes.
    TripGarageLeave(bool),
    ChassisSetClassFilter(usize),
    ChassisPage(i32),
    ChassisSelectVehicle(String),
    RepaintSelect(String),
    RepaintImport,
    RepaintExport,
    LostToggleMaster,
    LostToggleThoughts,
    LostToggleNightShine,
    LostToggleCredit,
    LostLaunchVehicle(&'static str),
    LostLaunchOrphanVault,
    LostPlayAudioClip(String),
    LostAudioPage(i32),
    /// Leafs through the menu pictures nobody uses.
    LostArtPage(i32),
    /// Opens the soundtrack list.
    SoundtrackOpen,
    /// Plays this track in the menu, or stops it if it is playing.
    SoundtrackPlay(u32),
    CreditsPage(i32),
    OptionsSetTab(u8),
    OptionsCyclePreset,
    OptionsToggleRealism(u32),
    OptionsToggleFog,
    OptionsToggleLongView,
    OptionsToggleMirror,
    OptionsToggleCarShine,
    OptionsToggleWaterReflections,
    OptionsToggleLensFlares,
    OptionsToggleHudHelpers,
    OptionsToggleMute,
    OptionsCycleSfxVol(i32),
    OptionsCycleMusicVol(i32),
    OptionsCycleSpeechVol(i32),
    OptionsCycleTripSkill(i32),
    OptionsToggleProfanityVo,
    OptionsToggleSubtitles,
    OptionsToggleBailOutDive,
    OptionsToggleMouseSteering,
    OptionsCycleParticleDetail,
    OptionsToggleDebugOverlay,
    OptionsTestPoetry,
    OptionsStartRebind(&'static str),
    OptionsStartPadRebind(u8),
    /// The controller button that was pressed while a job waits for one.
    OptionsAssignPad(u8),
    OptionsResetPad,
    OptionsResetKeybinds,
    OptionsRetailKeybinds,
    OptionsKeybindPage(i32),
    OptionsApplyCheat,
    PickLocalFolder,
    PickCustomMap,
    ResultNextMission,
    ResultRematch,
    QuitApp,
}

const C_AMBER: Color = Color::srgb(0.98, 0.78, 0.30);
const C_MINT: Color = Color::srgb(0.50, 0.96, 0.56);
const C_PHOSPHOR: Color = Color::srgb(0.90, 0.89, 0.78);
const C_DIM: Color = Color::srgb(0.68, 0.72, 0.66);
const C_RED: Color = Color::srgb(0.96, 0.44, 0.36);
const C_CRT_BG: Color = Color::srgba(0.03, 0.05, 0.07, 0.88);
const C_CRT_BORDER: Color = Color::srgba(0.28, 0.44, 0.56, 0.78);

const C_RETAIL_LABEL: Color = Color::srgb(0.75, 0.75, 0.75);
const C_RETAIL_GREEN: Color = Color::srgb(0.06, 1.0, 0.13);
const LDL_SCALE: f32 = 1.2;

#[inline]
fn lx(v: f32) -> Val {
    Val::Px(v * LDL_SCALE)
}

#[derive(Clone, Copy)]
struct ViewportLayout {
    mobile: bool,
    portrait: bool,
    width: f32,
    height: f32,
}

impl ViewportLayout {
    fn from_window(win: &Window) -> Self {
        let width = win.width().max(320.0);
        let height = win.height().max(240.0);
        let mobile = width < 760.0 || height < 540.0;
        let portrait = height > width;
        Self {
            mobile,
            portrait,
            width,
            height,
        }
    }
}

/// The part of a menu page that scrolls under its title bar.
#[derive(Component)]
pub struct ShellScrollBody;

/// The bar beside a long page, and the handle on it.
#[derive(Component)]
pub struct ShellScrollTrack;
#[derive(Component)]
pub struct ShellScrollHandle;

/// How far the open menu is scrolled. Rebuilding the screen must not lose the place.
#[derive(Resource, Default)]
pub struct ShellScroll {
    screen: Option<ShellScreen>,
    y: f32,
    resets: u32,
    /// A finger that went down on a menu that can scroll; it presses on release, unless it moved.
    finger: Option<u64>,
    /// The mouse holds the scroll bar.
    dragging: bool,
}

/// What a controller does in the menus: it walks a pointer from button to button.
#[derive(Resource, Default)]
pub struct PadMenu {
    pub step: Option<Vec2>,
    pub press: bool,
    /// Window position in physical pixels, until the mouse moves again.
    at: Option<Vec2>,
    mouse: Option<Vec2>,
    screen: Option<ShellScreen>,
    /// Centre and size of a picture button it stands on, in layout pixels.
    framed: Option<(Vec2, Vec2)>,
}

/// The frame around a picture button. Its own highlight is only a brighter lamp, and with a
/// controller there is no pointer.
#[derive(Component)]
pub struct PadFrame;

pub fn pad_frame_system(
    mut commands: Commands,
    pad: Res<PadMenu>,
    mut frame: Query<(Entity, &mut Node), With<PadFrame>>,
) {
    let Some((at, size)) = pad.framed else {
        for (entity, _) in &frame {
            commands.entity(entity).despawn();
        }
        return;
    };
    let corner = at - size * 0.5;
    let node = Node {
        position_type: PositionType::Absolute,
        left: Val::Px(corner.x),
        top: Val::Px(corner.y),
        width: Val::Px(size.x),
        height: Val::Px(size.y),
        border: UiRect::all(Val::Px(2.0)),
        ..default()
    };
    if let Ok((_, mut now)) = frame.single_mut() {
        now.set_if_neq(node);
    } else {
        commands.spawn((
            PadFrame,
            node,
            BorderColor::all(C_AMBER),
            GlobalZIndex(i32::MAX),
            Pickable::IGNORE,
        ));
    }
}

/// The nearest button in that direction; distance off the line counts four times.
fn next_button(from: Vec2, step: Vec2, buttons: impl Iterator<Item = Vec2>) -> Option<Vec2> {
    let cost = |to: &Vec2| {
        let d = *to - from;
        let ahead = d.dot(step);
        (ahead > 4.0).then(|| ahead + 4.0 * d.perp_dot(step).abs())
    };
    buttons
        .filter_map(|to| cost(&to).map(|c| (c, to)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, to)| to)
}

/// Further than this is a drag, not a tap.
pub(crate) const TAP_SLOP: f32 = 10.;

pub fn shell_scroll_system(
    shell: Option<Res<ShellState>>,
    touches: Res<Touches>,
    wheel: Option<Res<bevy::input::mouse::AccumulatedMouseScroll>>,
    mut scroll: ResMut<ShellScroll>,
    mouse: Res<ButtonInput<MouseButton>>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut body: Query<(&ComputedNode, &mut ScrollPosition), With<ShellScrollBody>>,
    track: Query<(&ComputedNode, &UiGlobalTransform), With<ShellScrollTrack>>,
    mut handle: Query<(&mut Node, &mut Visibility), With<ShellScrollHandle>>,
) {
    let Some(shell) = shell.filter(|s| s.open) else {
        scroll.dragging = false;
        return;
    };
    let held = mouse.pressed(MouseButton::Left) && shell.open_dropdown.is_none();
    // How far down the bar the pointer is.
    let on_track = window
        .single()
        .ok()
        .and_then(Window::physical_cursor_position);
    let on_track = on_track.zip(track.single().ok()).map(|(at, (node, tf))| {
        let size = node.size();
        let from_top = at - (tf.translation - size * 0.5);
        // The bar is thin, so a near miss counts.
        let hit = (from_top.x - size.x * 0.5).abs() <= size.x
            && node.contains_point(*tf, Vec2::new(tf.translation.x, at.y));
        (hit, from_top.y / size.y.max(1.))
    });
    scroll.dragging = held
        && (scroll.dragging
            || mouse.just_pressed(MouseButton::Left) && on_track.is_some_and(|(hit, _)| hit));
    if scroll.screen != Some(shell.screen) || scroll.resets != shell.scroll_resets {
        scroll.screen = Some(shell.screen);
        scroll.resets = shell.scroll_resets;
        scroll.y = 0.;
    }
    for (node, mut position) in &mut body {
        if shell.open_dropdown.is_none() {
            if let Some(touch) = scroll.finger.and_then(|id| touches.get_pressed(id))
                && touch.distance().length() > TAP_SLOP
            {
                scroll.y -= touch.delta().y;
            }
            if let Some(wheel) = &wheel {
                let step = match wheel.unit {
                    bevy::input::mouse::MouseScrollUnit::Line => 40.,
                    bevy::input::mouse::MouseScrollUnit::Pixel => 1.,
                };
                scroll.y -= wheel.delta.y * step;
            }
        }
        // A screen that was just rebuilt has no size yet.
        if node.size().y > 0. {
            let range = scroll_range(node);
            let shown = (node.size().y / node.content_size().y.max(1.)).clamp(0.05, 1.);
            if let Some((_, down)) = on_track.filter(|_| scroll.dragging && shown < 1.) {
                scroll.y = (down - shown * 0.5) / (1. - shown) * range;
            }
            scroll.y = scroll.y.clamp(0., range);
            for (mut bar, mut seen) in &mut handle {
                bar.height = Val::Percent(shown * 100.);
                bar.top = Val::Percent(scroll.y / range.max(1.) * (1. - shown) * 100.);
                *seen = if range > 1. {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
            }
        }
        if position.y != scroll.y {
            position.y = scroll.y;
        }
    }
}

fn scroll_range(node: &ComputedNode) -> f32 {
    (node.content_size().y - node.size().y).max(0.) * node.inverse_scale_factor()
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn shell_pointer_hit_test_system(
    shell: Option<Res<ShellState>>,
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    mut pending: ResMut<PendingShellActions>,
    mut scroll: ResMut<ShellScroll>,
    mut pad: ResMut<PadMenu>,
    scroll_body: Query<&ComputedNode, With<ShellScrollBody>>,
    mut buttons: Query<(
        &ComputedNode,
        &UiGlobalTransform,
        &ShellAction,
        Option<&ShellModalLayer>,
        Option<&ShellSpriteButton>,
        Option<&mut ImageNode>,
        Option<&ShellHoverBg>,
        Option<&mut BackgroundColor>,
        Option<&mut BorderColor>,
        Option<&CalculatedClip>,
    )>,
) {
    let Some(shell) = shell.as_deref() else {
        return;
    };
    let (step, pad_press) = (pad.step.take(), std::mem::take(&mut pad.press));
    pad.framed = None;
    if !shell.open {
        pad.at = None;
        return;
    }
    if pad.screen != Some(shell.screen) {
        pad.screen = Some(shell.screen);
        pad.at = None;
    }
    let modal_active = shell.open_dropdown.is_some();
    let Ok(win) = window_q.single() else {
        return;
    };
    let scrolls = !modal_active && scroll_body.iter().any(|node| scroll_range(node) > 1.);
    let mut tap = None;
    if let Some(touch) = touches.iter_just_pressed().next() {
        scroll.finger = scrolls.then(|| touch.id());
        tap = (!scrolls).then(|| touch.position());
    } else if let Some(id) = scroll.finger
        && touches.get_pressed(id).is_none()
    {
        scroll.finger = None;
        tap = touches
            .get_released(id)
            .filter(|t| t.distance().length() <= TAP_SLOP)
            .map(|t| t.position());
    }
    let touch_pos = tap.map(|at| at * win.scale_factor());
    let cursor = win.physical_cursor_position();
    if cursor != pad.mouse || touch_pos.is_some() {
        pad.mouse = cursor;
        pad.at = None;
    }
    if let Some(step) = step {
        let centres = || {
            buttons
                .iter()
                .filter(|(node, tf, action, modal, .., clip)| {
                    (!modal_active || modal.is_some())
                        && !matches!(action, ShellAction::CloseDropdown)
                        && node.size().min_element() > 1.0
                        && clip.is_none_or(|c| c.contains_point(tf.translation))
                })
                .map(|(_, tf, ..)| tf.translation)
        };
        let next = match pad.at {
            Some(from) => next_button(from, step, centres()),
            None => centres().min_by(|a, b| (a.y + a.x * 0.1).total_cmp(&(b.y + b.x * 0.1))),
        };
        if next.is_some() {
            pad.at = next;
        } else if !modal_active {
            scroll.y += step.y * 80.0;
        }
    }
    let pad_press = pad_press && pad.at.is_some();
    let phys_pos = touch_pos.or(pad.at).or(cursor);
    let clicked = mouse.just_pressed(MouseButton::Left) || touch_pos.is_some() || pad_press;
    let held = mouse.pressed(MouseButton::Left);

    let mut fired_action: Option<ShellAction> = None;
    let mut fired_is_backdrop = false;
    let mut now_hovered_key: Option<String> = None;
    for (
        computed,
        transform,
        action,
        modal,
        sprite_btn,
        maybe_img,
        hover_bg,
        maybe_bg,
        maybe_border,
        clip,
    ) in &mut buttons
    {
        let eligible = !modal_active || modal.is_some();
        // A button that is scrolled out of view lies under the bottom keys.
        let inside = eligible
            && phys_pos.is_some_and(|pt| {
                computed.contains_point(*transform, pt) && clip.is_none_or(|c| c.contains_point(pt))
            });
        let is_backdrop = matches!(action, ShellAction::CloseDropdown);
        if inside && !is_backdrop && now_hovered_key.is_none() {
            now_hovered_key = Some(format!("{action:?}"));
        }
        if inside && pad.at.is_some() && sprite_btn.is_some() {
            let scale = computed.inverse_scale_factor();
            pad.framed = Some((transform.translation * scale, computed.size() * scale));
        }
        if let (Some(sb), Some(mut img)) = (sprite_btn, maybe_img) {
            let want = if inside && held {
                &sb.pressed
            } else if inside {
                &sb.hover
            } else {
                &sb.normal
            };
            if img.image != *want {
                img.image = want.clone();
            }
        }
        if let Some(hb) = hover_bg {
            if let Some(mut bg) = maybe_bg {
                bg.0 = if inside { hb.hover } else { hb.normal };
            }
            if let Some(mut bd) = maybe_border {
                *bd = BorderColor::all(if inside {
                    hb.border_hover
                } else {
                    hb.border_normal
                });
            }
        }
        // The garage waits for the release there, in case the part is dragged.
        let waits = !pad_press
            && scroll_body.is_empty()
            && matches!(action, ShellAction::GarageClickBayCell(..));
        if clicked
            && inside
            && !waits
            && (fired_action.is_none() || (fired_is_backdrop && !is_backdrop))
        {
            fired_action = Some(action.clone());
            fired_is_backdrop = is_backdrop;
        }
    }
    if let Some(act) = fired_action {
        pending.actions.push(act);
    } else if clicked && shell.focused_field.is_some() {
        pending.actions.push(ShellAction::CloseDropdown);
    }
    if now_hovered_key.is_some() && now_hovered_key != pending.last_hovered_key {
        pending.hover_entered = true;
    }
    pending.last_hovered_key = now_hovered_key;
}

pub fn spawn_shell_root(commands: &mut Commands, start_open: bool, bg_img: Handle<Image>) {
    let root = commands
        .spawn((
            ShellUiRoot,
            GlobalZIndex(220),
            BackgroundColor(Color::BLACK),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                top: Val::Px(0.0),
                bottom: Val::Px(0.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                display: if start_open {
                    Display::Flex
                } else {
                    Display::None
                },
                ..default()
            },
        ))
        .id();

    let console = commands
        .spawn((
            ChildOf(root),
            ShellConsoleRoot,
            ImageNode {
                image: bg_img,
                color: Color::WHITE,
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            BackgroundColor(Color::BLACK),
            Node {
                position_type: PositionType::Relative,
                width: Val::Px(960.0),
                height: Val::Px(720.0),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();

    commands.spawn((
        ChildOf(console),
        ShellUiContent,
        Node {
            position_type: PositionType::Relative,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            overflow: Overflow::clip(),
            ..default()
        },
    ));

    let load_root = commands
        .spawn((
            LoadingScreenRoot,
            GlobalZIndex(230),
            BackgroundColor(Color::BLACK),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                top: Val::Px(0.0),
                bottom: Val::Px(0.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                display: Display::None,
                ..default()
            },
        ))
        .id();

    commands.spawn((
        ChildOf(load_root),
        LoadingScreenContent,
        Node {
            position_type: PositionType::Relative,
            width: Val::Px(960.0),
            height: Val::Px(720.0),
            overflow: Overflow::clip(),
            ..default()
        },
    ));

    commands.spawn((
        ShellChatBarRoot,
        GlobalZIndex(215),
        BackgroundColor(Color::srgba(0.02, 0.05, 0.08, 0.90)),
        BorderColor::all(C_AMBER),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(20.0),
            right: Val::Percent(20.0),
            bottom: Val::Px(130.0),
            padding: UiRect::axes(Val::Px(12.0), Val::Px(7.0)),
            border: UiRect::all(Val::Px(1.5)),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            display: Display::None,
            ..default()
        },
    ));
}

#[derive(SystemParam)]
#[allow(clippy::type_complexity)]
pub struct ShellUiQueries<'w, 's> {
    window_q: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    root_q: Query<
        'w,
        's,
        &'static mut Node,
        (
            With<ShellUiRoot>,
            Without<ShellConsoleRoot>,
            Without<LoadingScreenRoot>,
            Without<LoadingScreenContent>,
            Without<ShellChatBarRoot>,
        ),
    >,
    console_q: Query<
        'w,
        's,
        (&'static mut Node, &'static mut ImageNode),
        (
            With<ShellConsoleRoot>,
            Without<ShellUiRoot>,
            Without<LoadingScreenRoot>,
            Without<LoadingScreenContent>,
            Without<ShellChatBarRoot>,
        ),
    >,
    load_root_q: Query<
        'w,
        's,
        &'static mut Node,
        (
            With<LoadingScreenRoot>,
            Without<ShellUiRoot>,
            Without<ShellConsoleRoot>,
            Without<LoadingScreenContent>,
            Without<ShellChatBarRoot>,
        ),
    >,
    load_content_q: Query<
        'w,
        's,
        (Entity, &'static mut Node, Option<&'static Children>),
        (
            With<LoadingScreenContent>,
            Without<ShellUiRoot>,
            Without<ShellConsoleRoot>,
            Without<LoadingScreenRoot>,
            Without<ShellChatBarRoot>,
        ),
    >,
    chat_q: Query<
        'w,
        's,
        (Entity, &'static mut Node, Option<&'static Children>),
        (
            With<ShellChatBarRoot>,
            Without<ShellUiRoot>,
            Without<ShellConsoleRoot>,
            Without<LoadingScreenRoot>,
            Without<LoadingScreenContent>,
        ),
    >,
    content_q: Query<
        'w,
        's,
        (Entity, Option<&'static Children>),
        (
            With<ShellUiContent>,
            Without<ShellChatBarRoot>,
            Without<LoadingScreenContent>,
        ),
    >,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn rebuild_shell_ui_system(
    mut commands: Commands,
    mut shell: Option<ResMut<ShellState>>,
    catalog: Res<ShellCatalogRes>,
    mut art: ResMut<ShellArtCache>,
    vfs: Res<ActiveVfs>,
    mut images: ResMut<Assets<Image>>,
    net: Res<ShellNetClient>,
    render_cfg: Res<I82RenderConfig>,
    hud_opts: Option<Res<HudDisplayOptions>>,
    mirror: Option<Res<RearViewMirrorEnabled>>,
    lens_flare: Option<Res<LensFlareOverlayState>>,
    audio_bank: Option<Res<I82AudioBank>>,
    mut scale_override: Option<ResMut<UiScaleOverride>>,
    mut ui_q: ShellUiQueries,
) {
    let Some(shell) = shell.as_deref_mut() else {
        return;
    };
    let vp = ui_q
        .window_q
        .single()
        .map(ViewportLayout::from_window)
        .unwrap_or(ViewportLayout {
            mobile: false,
            portrait: false,
            width: 1280.0,
            height: 720.0,
        });
    let layout_key = (vp.mobile, vp.portrait);
    if shell.last_viewport_layout != Some(layout_key) {
        shell.last_viewport_layout = Some(layout_key);
        shell.dirty = true;
    }

    if let Some(ov) = scale_override.as_deref_mut() {
        let want = if (shell.open || shell.loading_level.is_some()) && vp.mobile {
            Some(1.0)
        } else {
            None
        };
        if ov.0 != want {
            ov.0 = want;
        }
    }

    if art.loaded_any_new {
        art.loaded_any_new = false;
        shell.dirty = true;
    }
    if !shell.dirty {
        return;
    }
    shell.dirty = false;

    if let Ok((chat_ent, mut chat_node, maybe_chat_children)) = ui_q.chat_q.single_mut() {
        if let Some(children) = maybe_chat_children {
            for c in children.iter() {
                commands.entity(c).despawn();
            }
        }
        let show_chat = !shell.open && shell.loading_level.is_none() && shell.ingame_chat_open;
        chat_node.display = if show_chat {
            Display::Flex
        } else {
            Display::None
        };
        let slim = (ui_q.window_q.single()).is_ok_and(|w| w.width() < 520.0);
        let side = Val::Percent(if slim { 4.0 } else { 20.0 });
        (chat_node.left, chat_node.right) = (side, side);
        // Above the lamps and gauges of an upright phone.
        chat_node.bottom = Val::Px(if slim { 220.0 } else { 130.0 });
        if show_chat {
            let chan_lbl = match shell.mp_chat_channel {
                1 => "[TEAM]".to_string(),
                2 => {
                    let others: Vec<_> = net
                        .peers
                        .iter()
                        .filter(|p| Some(p.peer_id) != net.local_peer_id)
                        .collect();
                    if let Some(t) = others.get(shell.mp_whisper_peer_idx % others.len().max(1)) {
                        format!("[WHISPER {}]", t.name)
                    } else {
                        "[WHISPER]".to_string()
                    }
                }
                _ => "[ALL]".to_string(),
            };
            commands.spawn((
                ChildOf(chat_ent),
                Text::new(if slim {
                    format!("{chan_lbl}:")
                } else {
                    format!("{chan_lbl} (Tab=Channel):")
                }),
                TextFont {
                    font_size: FontSize::Px(12.5),
                    ..default()
                },
                TextColor(C_AMBER),
            ));
            commands.spawn((
                ChildOf(chat_ent),
                Text::new(format!("{}_", shell.chat_input)),
                TextFont {
                    font_size: FontSize::Px(13.0),
                    ..default()
                },
                TextColor(C_MINT),
            ));
        }
    }

    let is_loading = shell.loading_level.is_some();

    if let Ok(mut load_root) = ui_q.load_root_q.single_mut() {
        load_root.display = if is_loading {
            Display::Flex
        } else {
            Display::None
        };
    }
    if let Ok((load_content_ent, mut load_content_node, maybe_children)) =
        ui_q.load_content_q.single_mut()
    {
        if let Some(children) = maybe_children {
            for child in children.iter() {
                commands.entity(child).despawn();
            }
        }
        if is_loading {
            let (stage_w, stage_h, s640) = if vp.mobile {
                let s = (vp.width / 640.0).min(vp.height / 480.0).clamp(0.48, 1.5);
                (640.0 * s, 480.0 * s, s)
            } else {
                (960.0, 720.0, 1.5)
            };
            load_content_node.width = Val::Px(stage_w);
            load_content_node.height = Val::Px(stage_h);

            // Lost Features: an earlier loading screen that was left in the game's files unused.
            let old = shell
                .lost_features
                .then(|| {
                    let mut get = |name| art.ensure(name, vfs.provider.as_ref(), &mut images);
                    get("ldscrn.bmp").zip(get("loadbar.bmp"))
                })
                .flatten();
            let p = shell.loading_progress.clamp(0.06, 1.0);
            if let Some((picture, bar)) = &old {
                for (image, left, top, width, height) in [
                    (picture, 150.0, 20.0, 340.0, 340.0),
                    (bar, 150.0, 366.0, 340.0 * p, 10.0),
                ] {
                    commands.spawn((
                        ChildOf(load_content_ent),
                        ImageNode {
                            image: image.clone(),
                            image_mode: NodeImageMode::Stretch,
                            ..default()
                        },
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(left * s640),
                            top: Val::Px(top * s640),
                            width: Val::Px(width * s640),
                            height: Val::Px(height * s640),
                            ..default()
                        },
                    ));
                }
            }
            let mut ensure = |name| {
                if old.is_some() {
                    return None;
                }
                art.ensure(name, vfs.provider.as_ref(), &mut images)
            };
            let load1 = ensure("logload1.bmp");
            let load2 = ensure("logload2.bmp");
            let redbar = ensure("redbar.tga");
            let glow = ensure("lfhhead.tga");

            // Retail i82sim.dll (0x100eee6d..0x100efd80) on 640x480 pure black canvas:
            // logload1.bmp: x 60..315, y 112..367; logload2.bmp: x 315..570, y 112..367
            if let Some(l1) = load1 {
                commands.spawn((
                    ChildOf(load_content_ent),
                    ImageNode {
                        image: l1,
                        color: Color::WHITE,
                        image_mode: NodeImageMode::Stretch,
                        ..default()
                    },
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(60.0 * s640),
                        top: Val::Px(112.0 * s640),
                        width: Val::Px(256.0 * s640),
                        height: Val::Px(256.0 * s640),
                        ..default()
                    },
                ));
            }
            if let Some(l2) = load2 {
                commands.spawn((
                    ChildOf(load_content_ent),
                    ImageNode {
                        image: l2,
                        color: Color::WHITE,
                        image_mode: NodeImageMode::Stretch,
                        ..default()
                    },
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(315.0 * s640),
                        top: Val::Px(112.0 * s640),
                        width: Val::Px(256.0 * s640),
                        height: Val::Px(256.0 * s640),
                        ..default()
                    },
                ));
            }

            // Retail redbar.tga: x 147 .. 147 + 347*p, y 214..219 tinted 0xff2380ff (electric blue)
            let bar_w = 347.0 * p * s640;
            let bar_x = 147.0 * s640;
            let bar_y = 214.0 * s640;
            let bar_h = (5.0 * s640).max(4.0);
            const RETAIL_BAR_TINT: Color = Color::srgb(35.0 / 255.0, 128.0 / 255.0, 1.0);
            const RETAIL_GLOW_TINT: Color = Color::srgba(35.0 / 255.0, 1.0, 128.0 / 255.0, 0.72);
            if let Some(rb) = redbar {
                commands.spawn((
                    ChildOf(load_content_ent),
                    ImageNode {
                        image: rb,
                        color: RETAIL_BAR_TINT,
                        image_mode: NodeImageMode::Stretch,
                        ..default()
                    },
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(bar_x),
                        top: Val::Px(bar_y),
                        width: Val::Px(bar_w),
                        height: Val::Px(bar_h),
                        ..default()
                    },
                ));
            }
            if let Some(note) = &shell.loading_note {
                commands.spawn((
                    ChildOf(load_content_ent),
                    Text::new(note.clone()),
                    TextFont {
                        font_size: FontSize::Px(12.0 * s640),
                        ..default()
                    },
                    TextColor(C_MINT),
                    TextLayout::justify(Justify::Center),
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(60.0 * s640),
                        top: Val::Px(385.0 * s640),
                        width: Val::Px(511.0 * s640),
                        ..default()
                    },
                ));
            }
            if let Some(gl) = glow {
                let tip_x = bar_x + bar_w;
                let tip_y = 216.5 * s640;
                for (sz, alpha) in [(64.0, 0.35), (32.0, 0.55), (16.0, 0.85)] {
                    let dim = sz * s640;
                    let mut col = RETAIL_GLOW_TINT;
                    col.set_alpha(alpha);
                    commands.spawn((
                        ChildOf(load_content_ent),
                        ImageNode {
                            image: gl.clone(),
                            color: col,
                            image_mode: NodeImageMode::Stretch,
                            ..default()
                        },
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(tip_x - dim * 0.5),
                            top: Val::Px(tip_y - dim * 0.5),
                            width: Val::Px(dim),
                            height: Val::Px(dim),
                            ..default()
                        },
                    ));
                }
            }
        }
    }

    if let Ok(mut root_node) = ui_q.root_q.single_mut() {
        root_node.display = if shell.open && !is_loading {
            Display::Flex
        } else {
            Display::None
        };
    }
    if let Ok((mut console_node, mut console_img)) = ui_q.console_q.single_mut() {
        if vp.mobile {
            console_node.width = Val::Percent(100.0);
            console_node.height = Val::Percent(100.0);
        } else {
            console_node.width = Val::Px(960.0);
            console_node.height = Val::Px(720.0);
        }
        if let Some(bg) = art.ensure("smannbg.rim", vfs.provider.as_ref(), &mut images) {
            console_img.image = bg;
        }
    }

    let Ok((content_entity, maybe_children)) = ui_q.content_q.single() else {
        return;
    };
    if let Some(children) = maybe_children {
        for child in children.iter() {
            commands.entity(child).despawn();
        }
    }
    if !shell.open || is_loading {
        return;
    }

    let chrome = ShellChromeSprites::resolve(&mut art, vfs.provider.as_ref(), &mut images);

    if vp.mobile {
        render_mobile_shell(
            &mut commands,
            content_entity,
            vp,
            shell,
            &catalog,
            &mut art,
            vfs.provider.as_ref(),
            &mut images,
            &render_cfg,
            hud_opts.as_deref(),
            mirror.as_deref(),
            lens_flare.as_deref(),
            audio_bank.as_deref(),
            &net,
            &chrome,
        );
        return;
    }

    // Desktop / tablet: exact 800x600 * 1.2 = 960x720 DynaDyne 8200 retail layout.
    match shell.screen {
        ShellScreen::Main => {
            render_main_screen(
                &mut commands,
                content_entity,
                shell,
                &catalog,
                &mut art,
                vfs.provider.as_ref(),
                &mut images,
                &render_cfg,
                &net,
                &chrome,
            );
        }
        ShellScreen::Garage => {
            render_garage_screen(
                &mut commands,
                content_entity,
                shell,
                &catalog,
                &net,
                &mut art,
                vfs.provider.as_ref(),
                &mut images,
                &chrome,
            );
        }
        _ => {
            let bay_top = if shows_pause_strip(shell) { 54.0 } else { 18.0 };
            // Notes come and go in a room and after a garage visit, so their place stays free.
            let bay_bottom = if shell.loading_error.is_some()
                || shell.status_message.is_some()
                || shell.screen == ShellScreen::MatchResult
                || (shell.screen == ShellScreen::Multiplayer && net.current_room_id.is_some())
            {
                142.0
            } else {
                112.0
            };
            let upper_bay = if shell.screen == ShellScreen::Credits {
                let rim = art
                    .ensure("socredit.rim", vfs.provider.as_ref(), &mut images)
                    .unwrap_or_default();
                commands
                    .spawn((
                        ChildOf(content_entity),
                        ImageNode {
                            image: rim,
                            color: Color::WHITE,
                            image_mode: NodeImageMode::Stretch,
                            visual_box: VisualBox::BorderBox,
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.03, 0.05, 0.08, 0.96)),
                        BorderColor::all(Color::srgb(0.20, 0.34, 0.46)),
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(28.0),
                            right: Val::Px(28.0),
                            top: Val::Px(bay_top),
                            bottom: Val::Px(bay_bottom),
                            border: UiRect::all(Val::Px(2.0)),
                            padding: UiRect::all(Val::Px(14.0)),
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(8.0),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                    ))
                    .id()
            } else {
                commands
                    .spawn((
                        ChildOf(content_entity),
                        BackgroundColor(Color::srgba(0.03, 0.055, 0.085, 0.95)),
                        BorderColor::all(Color::srgb(0.22, 0.38, 0.52)),
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(28.0),
                            right: Val::Px(28.0),
                            top: Val::Px(bay_top),
                            bottom: Val::Px(bay_bottom),
                            border: UiRect::all(Val::Px(2.0)),
                            padding: UiRect::all(Val::Px(14.0)),
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(10.0),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                    ))
                    .id()
            };

            render_header(&mut commands, upper_bay, shell);
            let upper_bay = spawn_scrolling_body(&mut commands, upper_bay, 7.0);

            match shell.screen {
                ShellScreen::Trip => render_trip_screen(&mut commands, upper_bay, shell, &chrome),
                ShellScreen::Training => render_training_screen(&mut commands, upper_bay, &chrome),
                ShellScreen::InstantAction => {
                    render_instant_action_screen(
                        &mut commands,
                        upper_bay,
                        shell,
                        &catalog,
                        &mut art,
                        vfs.provider.as_ref(),
                        &mut images,
                        &chrome,
                    );
                }
                ShellScreen::Multiplayer => {
                    render_multiplayer_screen(
                        &mut commands,
                        upper_bay,
                        shell,
                        &catalog,
                        &net,
                        &chrome,
                    );
                }
                ShellScreen::HostMp => {
                    render_host_mp_screen(&mut commands, upper_bay, shell, &catalog, &chrome);
                }
                ShellScreen::Chassis => render_chassis_screen(
                    &mut commands,
                    upper_bay,
                    shell,
                    &catalog,
                    &mut art,
                    vfs.provider.as_ref(),
                    &mut images,
                    &chrome,
                ),
                ShellScreen::Repaint => {
                    render_repaint_screen(
                        &mut commands,
                        upper_bay,
                        shell,
                        &catalog,
                        &mut art,
                        vfs.provider.as_ref(),
                        &mut images,
                        false,
                        &chrome,
                    );
                }
                ShellScreen::LostFeatures => {
                    render_lost_features_screen(
                        &mut commands,
                        upper_bay,
                        shell,
                        &catalog,
                        &mut art,
                        vfs.provider.as_ref(),
                        &mut images,
                        &chrome,
                    );
                }
                ShellScreen::Open82Extras => {
                    render_open82_extras_screen(
                        &mut commands,
                        upper_bay,
                        shell,
                        &catalog,
                        &mut art,
                        vfs.provider.as_ref(),
                        &mut images,
                        &render_cfg,
                        &chrome,
                    );
                }
                ShellScreen::Options => render_options_screen(
                    &mut commands,
                    upper_bay,
                    shell,
                    &render_cfg,
                    hud_opts.as_deref(),
                    mirror.as_deref(),
                    lens_flare.as_deref(),
                    audio_bank.as_deref(),
                    &chrome,
                ),
                ShellScreen::Credits => {
                    render_credits_screen(&mut commands, upper_bay, shell, &catalog, &chrome);
                }
                ShellScreen::MatchResult => {
                    render_match_result_screen(&mut commands, upper_bay, shell, &net, &chrome, 4);
                }
                ShellScreen::Standings => render_standings_screen(
                    &mut commands,
                    upper_bay,
                    shell,
                    &mut art,
                    vfs.provider.as_ref(),
                    &mut images,
                    1.0,
                ),
                ShellScreen::Main | ShellScreen::Garage => {}
            }
        }
    }

    if shows_pause_strip(shell) {
        render_pause_strip(&mut commands, content_entity, shell, &net, &chrome);
    }

    if let Some(err) = &shell.loading_error {
        commands.spawn((
            ChildOf(content_entity),
            BackgroundColor(Color::srgba(0.18, 0.02, 0.02, 0.95)),
            BorderColor::all(C_RED),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(28.0),
                right: Val::Px(28.0),
                bottom: Val::Px(112.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.5)),
                ..default()
            },
            children![(
                Text::new(format!("Load error: {err}")),
                TextFont {
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(C_RED),
            )],
        ));
    } else if let Some(msg) = &shell.status_message {
        commands.spawn((
            ChildOf(content_entity),
            BackgroundColor(Color::srgba(0.02, 0.08, 0.04, 0.94)),
            BorderColor::all(C_MINT),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(28.0),
                right: Val::Px(28.0),
                bottom: Val::Px(112.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            children![(
                Text::new(msg.clone()),
                TextFont {
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(C_MINT),
            )],
        ));
    }

    render_bottom_hardware_keys(&mut commands, content_entity, shell, &net, &chrome);

    if let Some(dd) = shell.open_dropdown {
        render_dropdown_overlay(&mut commands, content_entity, dd, shell, &catalog, None);
    }
}

/// The mission the trip has reached.
fn next_trip_mission(shell: &ShellState) -> &'static str {
    let place = shell.trip_place();
    TRIP_MISSIONS
        .iter()
        .find(|m| m.0.eq_ignore_ascii_case(place.trim_end_matches(".msa")))
        .map_or("t01", |m| m.0)
}

/// The bar of the last match only stands in the way while the next one is set up.
fn shows_pause_strip(shell: &ShellState) -> bool {
    let next_match = matches!(shell.screen, ShellScreen::Multiplayer | ShellScreen::HostMp);
    shell.has_launched_game && !(next_match && shell.game_over())
}

/// In a room the four keys are the room's own; a phone shows its menu button at the top.
fn room_key_slots(
    shell: &ShellState,
    net: &ShellNetClient,
    mobile: bool,
) -> [(&'static str, ShellAction); 4] {
    let leave = ("LEAVE ROOM", ShellAction::MpLeaveRoom);
    let ready = if net.local_ready { "UNREADY" } else { "READY" };
    let ready = (ready, ShellAction::MpToggleReady);
    let (third, last) = if shell.has_launched_game && !shell.game_over() {
        (ready, ("RESUME", ShellAction::ResumeOrQuickDrive))
    } else if net.is_host() {
        (ready, ("LAUNCH MATCH", ShellAction::MpLaunchMatch))
    } else if mobile {
        (("TEAM", ShellAction::MpCycleTeam), ready)
    } else {
        (leave.clone(), ready)
    };
    let first = if mobile {
        leave
    } else {
        ("MAIN MENU", ShellAction::Nav(ShellScreen::Main))
    };
    let garage = ("GARAGE", ShellAction::Nav(ShellScreen::Garage));
    [first, garage, third, last]
}

fn bottom_key_slots(
    shell: &ShellState,
    net: &ShellNetClient,
    mobile: bool,
) -> [(&'static str, ShellAction); 4] {
    let mut keys = page_key_slots(shell, net, mobile);
    // A solo drive would throw a waiting player out of the room.
    if net.ws_connected && !shell.has_launched_game {
        for key in &mut keys {
            if matches!(key.1, ShellAction::ResumeOrQuickDrive) {
                *key = if shell.screen == ShellScreen::Chassis {
                    ("BACK TO ROOM", ShellAction::GarageEquipAndDrive)
                } else {
                    ("BACK TO ROOM", ShellAction::Nav(ShellScreen::Multiplayer))
                };
            }
        }
    }
    keys
}

fn page_key_slots(
    shell: &ShellState,
    net: &ShellNetClient,
    mobile: bool,
) -> [(&'static str, ShellAction); 4] {
    if shell.trip_garage.is_some() {
        let other = if shell.screen == ShellScreen::Repaint {
            ("GARAGE", ShellAction::Nav(ShellScreen::Garage))
        } else {
            ("PAINT SHOP", ShellAction::Nav(ShellScreen::Repaint))
        };
        return [
            ("CANCEL", ShellAction::TripGarageLeave(false)),
            other,
            ("REVERT", ShellAction::GarageRevert),
            ("ACCEPT", ShellAction::TripGarageLeave(true)),
        ];
    }
    match shell.screen {
        ShellScreen::Multiplayer if net.ws_connected => room_key_slots(shell, net, mobile),
        ShellScreen::Main => [
            (
                if shell.game_over() {
                    "RESULTS"
                } else if shell.has_launched_game {
                    "RESUME"
                } else {
                    "QUICK DRIVE"
                },
                ShellAction::ResumeOrQuickDrive,
            ),
            ("GARAGE", ShellAction::Nav(ShellScreen::Garage)),
            ("MULTIPLAYER", ShellAction::Nav(ShellScreen::Multiplayer)),
            ("OPEN82 / LOST", ShellAction::Nav(ShellScreen::Open82Extras)),
        ],
        ShellScreen::Trip if !shell.has_launched_game || shell.game_over() => [
            ("MAIN MENU", ShellAction::Nav(ShellScreen::Main)),
            ("GARAGE", ShellAction::Nav(ShellScreen::Garage)),
            ("OPTIONS", ShellAction::Nav(ShellScreen::Options)),
            (
                "DRIVE NOW",
                ShellAction::LaunchTrip(next_trip_mission(shell)),
            ),
        ],
        ShellScreen::InstantAction => [
            ("MAIN MENU", ShellAction::Nav(ShellScreen::Main)),
            ("GARAGE", ShellAction::Nav(ShellScreen::Garage)),
            ("CHASSIS", ShellAction::Nav(ShellScreen::Chassis)),
            ("LAUNCH!", ShellAction::LaunchInstantAction),
        ],
        ShellScreen::Multiplayer => [
            ("MAIN MENU", ShellAction::Nav(ShellScreen::Main)),
            ("HOST GAME", ShellAction::Nav(ShellScreen::HostMp)),
            ("REFRESH", ShellAction::MpRefreshRooms),
            ("QUICK DRIVE", ShellAction::ResumeOrQuickDrive),
        ],
        ShellScreen::HostMp => [
            ("BACK", ShellAction::Nav(ShellScreen::Multiplayer)),
            ("MAIN MENU", ShellAction::Nav(ShellScreen::Main)),
            ("GARAGE", ShellAction::Nav(ShellScreen::Garage)),
            (
                if shell.changing_setup {
                    "APPLY SETUP"
                } else {
                    "CREATE ROOM"
                },
                ShellAction::HostCreateAndJoin,
            ),
        ],
        ShellScreen::Garage => [
            ("MAIN MENU", ShellAction::Nav(ShellScreen::Main)),
            ("PAINT SHOP", ShellAction::Nav(ShellScreen::Repaint)),
            ("CHASSIS", ShellAction::Nav(ShellScreen::Chassis)),
            ("EQUIP & DRIVE", ShellAction::GarageEquipAndDrive),
        ],
        ShellScreen::Repaint => [
            ("MAIN MENU", ShellAction::Nav(ShellScreen::Main)),
            ("GARAGE", ShellAction::Nav(ShellScreen::Garage)),
            ("CHASSIS", ShellAction::Nav(ShellScreen::Chassis)),
            ("EQUIP & DRIVE", ShellAction::GarageEquipAndDrive),
        ],
        ShellScreen::Open82Extras | ShellScreen::Standings => [
            ("MAIN MENU", ShellAction::Nav(ShellScreen::Main)),
            ("GARAGE", ShellAction::Nav(ShellScreen::Garage)),
            ("LOST VAULT", ShellAction::Nav(ShellScreen::LostFeatures)),
            (
                if shell.game_over() {
                    "RESULTS"
                } else if shell.has_launched_game {
                    "RESUME"
                } else {
                    "QUICK DRIVE"
                },
                ShellAction::ResumeOrQuickDrive,
            ),
        ],
        ShellScreen::MatchResult if shell.game_over() => [
            ("MAIN MENU", ShellAction::Nav(ShellScreen::Main)),
            ("GARAGE", ShellAction::Nav(ShellScreen::Garage)),
            ("OPTIONS", ShellAction::Nav(ShellScreen::Options)),
            if shell.online_game_over() {
                ("MULTIPLAYER", ShellAction::Nav(ShellScreen::Multiplayer))
            } else {
                ("PLAY AGAIN", ShellAction::RestartCurrent)
            },
        ],
        _ => [
            ("MAIN MENU", ShellAction::Nav(ShellScreen::Main)),
            ("GARAGE", ShellAction::Nav(ShellScreen::Garage)),
            ("OPTIONS", ShellAction::Nav(ShellScreen::Options)),
            (
                if shell.game_over() {
                    "RESULTS"
                } else if shell.has_launched_game {
                    "RESUME"
                } else {
                    "DRIVE NOW"
                },
                ShellAction::ResumeOrQuickDrive,
            ),
        ],
    }
}

/// Retail i82.ldl bottom hardware keys (104x67 at y=527; 112x16 metal-slot labels at y=512).
fn render_bottom_hardware_keys(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    net: &ShellNetClient,
    chrome: &ShellChromeSprites,
) {
    let [k1, k2, k3, k4] = bottom_key_slots(shell, net, false);
    let specs: [(&str, ShellAction, KeyColor, f32, f32); 4] = [
        (k1.0, k1.1, KeyColor::Red, 214.0, 217.0),
        (k2.0, k2.1, KeyColor::Orange, 334.0, 336.0),
        (k3.0, k3.1, KeyColor::Blue, 452.0, 454.0),
        (k4.0, k4.1, KeyColor::Green, 572.0, 573.0),
    ];

    for (label, action, color, key_x, lbl_x) in specs {
        commands.spawn((
            ChildOf(parent),
            Node {
                position_type: PositionType::Absolute,
                left: lx(lbl_x - 4.0),
                top: lx(510.0),
                width: lx(112.0),
                height: lx(16.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            children![(
                Text::new(label.to_string()),
                TextFont {
                    font_size: FontSize::Px(11.0),
                    ..default()
                },
                TextColor(C_RETAIL_LABEL),
            )],
        ));
        let (normal, hover, pressed) = match color {
            KeyColor::Red => (
                chrome.key_red_normal.clone(),
                chrome.key_red_hover.clone(),
                chrome.key_red_pressed.clone(),
            ),
            KeyColor::Orange => (
                chrome.key_orange_normal.clone(),
                chrome.key_orange_hover.clone(),
                chrome.key_orange_pressed.clone(),
            ),
            KeyColor::Blue => (
                chrome.key_blue_normal.clone(),
                chrome.key_blue_hover.clone(),
                chrome.key_blue_pressed.clone(),
            ),
            KeyColor::Green => (
                chrome.key_green_normal.clone(),
                chrome.key_green_hover.clone(),
                chrome.key_green_pressed.clone(),
            ),
        };
        commands.spawn((
            ChildOf(parent),
            action,
            ShellSpriteButton {
                normal: normal.clone(),
                hover,
                pressed,
            },
            ImageNode {
                image: normal,
                color: Color::WHITE,
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            Node {
                position_type: PositionType::Absolute,
                left: lx(key_x),
                top: lx(527.0),
                width: lx(104.0),
                height: lx(67.0),
                ..default()
            },
        ));
    }
}

/// Saving and loading in the middle of a game played alone.
fn moment_keys(shell: &ShellState, net: &ShellNetClient) -> Vec<(&'static str, ShellAction)> {
    let mut keys = Vec::new();
    if shell.lost_features && !net.ws_connected && !shell.game_over() {
        keys.push(("Save Here", ShellAction::SaveMoment));
    }
    if !net.ws_connected && shell.usable_moment().is_some() {
        keys.push(("Load", ShellAction::LoadMoment));
    }
    keys
}

fn pause_title(shell: &ShellState) -> String {
    let name = level_title(&shell.active_level);
    let state = if shell.match_result.is_some() {
        "FINISHED"
    } else {
        "PAUSED"
    };
    let story = TRIP_MISSIONS
        .iter()
        .chain(TRAINING_MISSIONS)
        .any(|m| m.0.eq_ignore_ascii_case(&shell.active_level));
    if story {
        format!("{state}  |  {name}")
    } else {
        format!("{state}  |  {name} ({})", shell.active_mode.label())
    }
}

fn render_pause_strip(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    net: &ShellNetClient,
    chrome: &ShellChromeSprites,
) {
    let bar = commands
        .spawn((
            ChildOf(parent),
            BackgroundColor(Color::srgba(0.035, 0.065, 0.105, 0.96)),
            BorderColor::all(C_AMBER),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(28.0),
                right: Val::Px(28.0),
                top: Val::Px(10.0),
                height: Val::Px(36.0),
                flex_shrink: 0.0,
                padding: UiRect::axes(Val::Px(12.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.5)),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(bar),
        Text::new(pause_title(shell)),
        TextFont {
            font_size: FontSize::Px(11.5),
            ..default()
        },
        TextColor(C_AMBER),
    ));
    let btns = commands
        .spawn((
            ChildOf(bar),
            Node {
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .id();
    if !shell.game_over() {
        spawn_small_btn(
            commands,
            btns,
            "Return",
            ShellAction::ResumeOrQuickDrive,
            C_MINT,
            chrome,
        );
    }
    if !shell.online_game_over() {
        spawn_small_btn(
            commands,
            btns,
            "Restart",
            ShellAction::RestartCurrent,
            C_AMBER,
            chrome,
        );
    }
    for (label, action) in moment_keys(shell, net) {
        spawn_small_btn(commands, btns, label, action, C_MINT, chrome);
    }
    spawn_small_btn(
        commands,
        btns,
        "Options",
        ShellAction::Nav(ShellScreen::Options),
        C_PHOSPHOR,
        chrome,
    );
    spawn_small_btn(
        commands,
        btns,
        exit_label(shell),
        ShellAction::ExitToMainMenu,
        C_RED,
        chrome,
    );
}

/// The place below the title bar. A page that is too long for it scrolls, with a bar at its side.
fn spawn_scrolling_body(commands: &mut Commands, parent: Entity, bar: f32) -> Entity {
    let fill = Node {
        width: Val::Percent(100.0),
        flex_grow: 1.0,
        flex_basis: Val::Px(0.0),
        min_height: Val::Px(0.0),
        flex_direction: FlexDirection::Column,
        ..default()
    };
    let frame = commands.spawn((ChildOf(parent), fill.clone())).id();
    commands.spawn((
        ChildOf(frame),
        ShellScrollTrack,
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(-bar * 1.5),
            top: Val::Px(0.0),
            bottom: Val::Px(0.0),
            width: Val::Px(bar),
            ..default()
        },
        children![(
            ShellScrollHandle,
            BackgroundColor(C_AMBER),
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                ..default()
            },
        )],
    ));
    commands
        .spawn((
            ChildOf(frame),
            ShellScrollBody,
            ScrollPosition::default(),
            Node {
                row_gap: Val::Px(10.0),
                overflow: Overflow::scroll_y(),
                ..fill
            },
        ))
        .id()
}

fn render_header(commands: &mut Commands, parent: Entity, shell: &ShellState) {
    let header = commands
        .spawn((
            ChildOf(parent),
            BackgroundColor(Color::srgba(0.02, 0.04, 0.07, 0.88)),
            BorderColor::all(C_CRT_BORDER),
            Node {
                width: Val::Percent(100.0),
                padding: UiRect::axes(Val::Px(12.0), Val::Px(5.0)),
                border: UiRect::all(Val::Px(1.0)),
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    let title = match shell.screen {
        ShellScreen::Main => "DYNADYNE 8200  -  INTERSTATE '82",
        ShellScreen::Trip => "TRIP CAMPAIGN  -  17 MISSIONS",
        ShellScreen::Training => "TRAINING  -  TAPE 1 & TAPE 2",
        ShellScreen::InstantAction => "INSTANT ACTION  -  ARENA & MODE SETUP",
        ShellScreen::Multiplayer => "MULTIPLAYER  -  V-NET ROOMS",
        ShellScreen::HostMp if shell.changing_setup => "CHANGE SETUP",
        ShellScreen::HostMp => "HOST MULTIPLAYER GAME",
        ShellScreen::Garage => "VEHICLE CUSTOMIZATION",
        ShellScreen::Chassis => "PURCHASE CHASSIS SHOWROOM",
        ShellScreen::Repaint => "VEHICLE PAINT SHOP",
        ShellScreen::LostFeatures => "LOST FEATURES VAULT",
        ShellScreen::Open82Extras => "OPEN82 EXTRAS  -  GARAGE / MODS / LOST VAULT",
        ShellScreen::Options => "OPTIONS",
        ShellScreen::Credits => "INTERSTATE '82  -  CREDITS",
        ShellScreen::MatchResult => "DEBRIEFING  -  MISSION & MATCH RESULTS",
        ShellScreen::Standings => "STANDINGS",
    };
    commands.spawn((
        ChildOf(header),
        Text::new(title),
        TextFont {
            font_size: FontSize::Px(13.5),
            ..default()
        },
        TextColor(C_AMBER),
    ));
    let hint = if shell.rebinding_key.is_some() {
        "PRESS A KEY OR THE RIGHT OR MIDDLE MOUSE BUTTON (ESC CANCELS)"
    } else if shell.rebinding_pad.is_some() {
        "PRESS A CONTROLLER BUTTON (ESC CANCELS)"
    } else if shell.focused_field.is_some() {
        "TYPING TEXT - ENTER OR ESC"
    } else if shell.in_pause_menu() {
        "ESC: RETURN TO GAME"
    } else if shell.has_launched_game && !shell.game_over() {
        "ESC: PAUSE PAGE"
    } else {
        "DYNADYNE 8200"
    };
    commands.spawn((
        ChildOf(header),
        Text::new(hint),
        TextFont {
            font_size: FontSize::Px(10.5),
            ..default()
        },
        TextColor(C_MINT),
    ));
}

/// Retail 1999 Main Menu (`i82.ldl` 800x600 * 1.2):
/// - `smanstu2.rim` right gauge panel at (436, 0) 302x485, unobstructed
/// - `smannwn.rim` left button bay at (108, 55) 250x437
/// - 8x `smannn11/12/13.rim` buttons (161x42) at x=150, y=106 + 43*i
#[allow(clippy::too_many_arguments)]
fn render_main_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    _catalog: &ShellCatalogRes,
    art: &mut ShellArtCache,
    vfs: &dyn i82_vfs::VfsProvider,
    images: &mut Assets<Image>,
    _render_cfg: &I82RenderConfig,
    _net: &ShellNetClient,
    chrome: &ShellChromeSprites,
) {
    if let Some(dash) = art.ensure("smanstu2.rim", vfs, images) {
        commands.spawn((
            ChildOf(parent),
            ImageNode {
                image: dash,
                color: Color::WHITE,
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            Node {
                position_type: PositionType::Absolute,
                left: lx(436.0),
                top: lx(0.0),
                width: lx(302.0),
                height: lx(485.0),
                ..default()
            },
        ));
    }

    if let Some(bay) = art.ensure("smannwn.rim", vfs, images) {
        commands.spawn((
            ChildOf(parent),
            ImageNode {
                image: bay,
                color: Color::WHITE,
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            Node {
                position_type: PositionType::Absolute,
                left: lx(108.0),
                top: lx(55.0),
                width: lx(250.0),
                height: lx(437.0),
                ..default()
            },
        ));
    }

    let exit_action = if cfg!(target_arch = "wasm32") || shell.has_launched_game {
        ShellAction::ResumeOrQuickDrive
    } else {
        ShellAction::QuitApp
    };
    let exit_label = if shell.game_over() {
        "RESULTS"
    } else if shell.has_launched_game {
        "RETURN"
    } else if cfg!(target_arch = "wasm32") {
        "DRIVE"
    } else {
        "EXIT"
    };

    let buttons: [(&str, ShellAction); 8] = [
        ("NEW TRIP", ShellAction::NewTrip),
        ("LOAD TRIP", ShellAction::Nav(ShellScreen::Trip)),
        ("TRAINING", ShellAction::Nav(ShellScreen::Training)),
        (
            "INSTANT ACTION",
            ShellAction::Nav(ShellScreen::InstantAction),
        ),
        ("MULTIPLAYER", ShellAction::Nav(ShellScreen::Multiplayer)),
        ("OPTIONS", ShellAction::Nav(ShellScreen::Options)),
        ("CREDITS", ShellAction::Nav(ShellScreen::Credits)),
        (exit_label, exit_action),
    ];

    for (i, (label, action)) in buttons.into_iter().enumerate() {
        let y = 106.0 + (i as f32) * 43.0;
        let btn = commands
            .spawn((
                ChildOf(parent),
                action,
                ShellSpriteButton {
                    normal: chrome.push_normal.clone(),
                    hover: chrome.push_hover.clone(),
                    pressed: chrome.push_pressed.clone(),
                },
                ImageNode {
                    image: chrome.push_normal.clone(),
                    color: Color::WHITE,
                    image_mode: NodeImageMode::Stretch,
                    visual_box: VisualBox::BorderBox,
                    ..default()
                },
                Node {
                    position_type: PositionType::Absolute,
                    left: lx(150.0),
                    top: lx(y),
                    width: lx(161.0),
                    height: lx(42.0),
                    padding: UiRect {
                        left: lx(32.0),
                        right: lx(8.0),
                        top: Val::Px(0.0),
                        bottom: Val::Px(0.0),
                    },
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(btn),
            Text::new(label.to_string()),
            TextFont {
                font_size: FontSize::Px(12.2),
                ..default()
            },
            TextColor(C_RETAIL_LABEL),
        ));
    }
}

fn render_trip_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    chrome: &ShellChromeSprites,
) {
    // P1-20: 6 persistent Trip Campaign Save/Load slots above the 17-mission grid
    let slots_bar = commands
        .spawn((
            ChildOf(parent),
            BackgroundColor(Color::srgba(0.025, 0.05, 0.08, 0.92)),
            BorderColor::all(C_CRT_BORDER),
            Node {
                width: Val::Percent(100.0),
                padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                margin: UiRect::bottom(Val::Px(6.0)),
                border: UiRect::all(Val::Px(1.0)),
                display: Display::Grid,
                // As many columns as fit: three, or one on an upright phone.
                grid_template_columns: vec![RepeatedGridTrack::minmax(
                    GridTrackRepetition::AutoFit,
                    MinTrackSizingFunction::Px(190.0),
                    MaxTrackSizingFunction::Fraction(1.0),
                )],
                row_gap: Val::Px(4.0),
                column_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .id();
    for (idx, slot) in shell.trip_save_slots.iter().enumerate() {
        let row = commands
            .spawn((
                ChildOf(slots_bar),
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    column_gap: Val::Px(4.0),
                    ..default()
                },
            ))
            .id();
        let label = match slot {
            Some(s) => format!(
                "S{}: {} ({}/17)",
                idx + 1,
                s.mission.to_ascii_uppercase(),
                crate::shell::state::trip_cleared(&s.completed)
            ),
            None => format!("S{}: EMPTY", idx + 1),
        };
        commands.spawn((
            ChildOf(row),
            Text::new(label),
            TextFont {
                font_size: FontSize::Px(10.0),
                ..default()
            },
            TextColor(if slot.is_some() {
                C_RETAIL_GREEN
            } else {
                C_DIM
            }),
        ));
        let btns = commands
            .spawn((
                ChildOf(row),
                Node {
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(3.0),
                    ..default()
                },
            ))
            .id();
        spawn_small_btn(
            commands,
            btns,
            "SAVE",
            ShellAction::TripSaveToSlot(idx),
            C_AMBER,
            chrome,
        );
        if slot.is_some() {
            spawn_small_btn(
                commands,
                btns,
                "LOAD",
                ShellAction::TripLoadFromSlot(idx),
                C_MINT,
                chrome,
            );
            spawn_small_btn(
                commands,
                btns,
                "DEL",
                ShellAction::TripDeleteSlot(idx),
                C_AMBER,
                chrome,
            );
        }
    }
    if shell.trip_launch_car(&shell.trip_place()).is_some() {
        spawn_small_btn(
            commands,
            slots_bar,
            &format!("CUSTOMIZE CAR  (${})", shell.trip_cash),
            ShellAction::TripCustomize,
            C_AMBER,
            chrome,
        );
    }
    // Browser progress lives in the browser alone; the desktop game keeps an ordinary file.
    if cfg!(target_arch = "wasm32") {
        for (label, action) in [
            ("EXPORT SAVE FILE", ShellAction::ExportSave),
            ("IMPORT SAVE FILE", ShellAction::ImportSave),
        ] {
            spawn_small_btn(commands, slots_bar, label, action, C_MINT, chrome);
        }
    }

    let grid = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                // The page scrolls on a phone, so the list keeps its full height.
                flex_shrink: 0.0,
                display: Display::Grid,
                grid_template_columns: vec![GridTrack::flex(1.0), GridTrack::flex(1.0)],
                row_gap: Val::Px(5.0),
                column_gap: Val::Px(8.0),
                ..default()
            },
        ))
        .id();
    for &(code, label, desc) in TRIP_MISSIONS {
        let cleared = shell
            .completed_missions
            .iter()
            .any(|m| m.eq_ignore_ascii_case(code));
        let normal_bg = if cleared {
            Color::srgba(0.04, 0.16, 0.08, 0.94)
        } else {
            Color::srgba(0.045, 0.085, 0.13, 0.94)
        };
        let hover_bg = Color::srgba(0.09, 0.17, 0.24, 0.98);
        let next = code == next_trip_mission(shell);
        let normal_bd = if next {
            C_AMBER
        } else if cleared {
            C_RETAIL_GREEN
        } else {
            Color::srgba(0.22, 0.38, 0.52, 0.72)
        };
        let card = commands
            .spawn((
                ChildOf(grid),
                ShellAction::LaunchTrip(code),
                ShellHoverBg {
                    normal: normal_bg,
                    hover: hover_bg,
                    border_normal: normal_bd,
                    border_hover: C_AMBER,
                },
                BackgroundColor(normal_bg),
                BorderColor::all(normal_bd),
                Node {
                    width: Val::Percent(100.0),
                    padding: UiRect::axes(Val::Px(9.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(8.0),
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id();
        let meta = commands
            .spawn((
                ChildOf(card),
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(1.0),
                    flex_grow: 1.0,
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(meta),
            Text::new(label),
            TextFont {
                font_size: FontSize::Px(11.5),
                ..default()
            },
            TextColor(if cleared { C_RETAIL_GREEN } else { C_PHOSPHOR }),
        ));
        commands.spawn((
            ChildOf(meta),
            Text::new(match shell.trip_checkpoint(code) {
                Some(then) => format!("{desc} (replay: your car of then, ${})", then.cash),
                None => desc.to_string(),
            }),
            TextFont {
                font_size: FontSize::Px(9.0),
                ..default()
            },
            TextColor(C_DIM),
        ));
        commands.spawn((
            ChildOf(card),
            BackgroundColor(Color::srgba(0.02, 0.05, 0.08, 0.88)),
            BorderColor::all(if cleared {
                C_RETAIL_GREEN
            } else {
                Color::srgba(0.32, 0.48, 0.62, 0.65)
            }),
            Node {
                padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_shrink: 0.0,
                ..default()
            },
            children![(
                Text::new(if next {
                    format!("{} NEXT", code.to_ascii_uppercase())
                } else if cleared {
                    format!("{} OK", code.to_ascii_uppercase())
                } else {
                    code.to_ascii_uppercase()
                }),
                TextFont {
                    font_size: FontSize::Px(9.5),
                    ..default()
                },
                TextColor(if cleared { C_RETAIL_GREEN } else { C_AMBER }),
            )],
        ));
    }
}

fn render_training_screen(commands: &mut Commands, parent: Entity, _chrome: &ShellChromeSprites) {
    let col = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(14.0),
                ..default()
            },
        ))
        .id();
    for &(code, label, desc) in TRAINING_MISSIONS {
        let normal_bg = Color::srgba(0.045, 0.085, 0.13, 0.94);
        let hover_bg = Color::srgba(0.09, 0.17, 0.24, 0.98);
        let normal_bd = Color::srgba(0.24, 0.42, 0.56, 0.78);
        let card = commands
            .spawn((
                ChildOf(col),
                ShellAction::LaunchTraining(code),
                ShellHoverBg {
                    normal: normal_bg,
                    hover: hover_bg,
                    border_normal: normal_bd,
                    border_hover: C_AMBER,
                },
                BackgroundColor(normal_bg),
                BorderColor::all(normal_bd),
                Node {
                    width: Val::Percent(100.0),
                    padding: UiRect::all(Val::Px(14.0)),
                    border: UiRect::all(Val::Px(1.5)),
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(14.0),
                    ..default()
                },
            ))
            .id();
        let meta = commands
            .spawn((
                ChildOf(card),
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(5.0),
                    flex_grow: 1.0,
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(meta),
            Text::new(label),
            TextFont {
                font_size: FontSize::Px(14.0),
                ..default()
            },
            TextColor(C_AMBER),
        ));
        commands.spawn((
            ChildOf(meta),
            Text::new(desc),
            TextFont {
                font_size: FontSize::Px(11.5),
                ..default()
            },
            TextColor(C_PHOSPHOR),
        ));
        commands.spawn((
            ChildOf(card),
            BackgroundColor(Color::srgba(0.05, 0.22, 0.10, 0.92)),
            BorderColor::all(C_RETAIL_GREEN),
            Node {
                padding: UiRect::axes(Val::Px(12.0), Val::Px(6.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_shrink: 0.0,
                ..default()
            },
            children![(
                Text::new("PLAY"),
                TextFont {
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(C_RETAIL_GREEN),
            )],
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn render_instant_action_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    art: &mut ShellArtCache,
    vfs: &dyn i82_vfs::VfsProvider,
    images: &mut Assets<Image>,
    chrome: &ShellChromeSprites,
) {
    let arenas = shell.available_arenas(catalog);
    let vehicles = shell.available_vehicles(catalog);
    let arena_lbl = arenas
        .get(shell.ia_arena_idx % arenas.len().max(1))
        .map(|a| a.1.as_str())
        .unwrap_or("m10");
    let mode_lbl = ALL_GAME_MODES[shell.ia_mode_idx % ALL_GAME_MODES.len()].label();
    let car = vehicles
        .get(shell.ia_vehicle_idx % vehicles.len().max(1))
        .cloned()
        .unwrap_or_else(|| shell.current_vehicle(catalog));
    let totals = shell
        .garage
        .compute_totals(&car, &catalog.garage, shell.lost_features);
    let skill_lbl = match shell.ia_skill {
        0 => "Easy",
        2 => "Hard",
        _ => "Medium",
    };

    let split = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                flex_direction: FlexDirection::Row,
                // An upright phone has no room for two columns; there they go one below the other.
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(12.0),
                row_gap: Val::Px(8.0),
                ..default()
            },
        ))
        .id();

    let left = commands
        .spawn((
            ChildOf(split),
            BackgroundColor(Color::srgba(0.04, 0.075, 0.11, 0.92)),
            BorderColor::all(Color::srgba(0.24, 0.42, 0.56, 0.72)),
            Node {
                width: Val::Percent(54.0),
                min_width: Val::Px(290.0),
                flex_grow: 1.0,
                padding: UiRect::all(Val::Px(10.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(7.0),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();

    commands.spawn((
        ChildOf(left),
        Text::new("MATCH SETUP"),
        TextFont {
            font_size: FontSize::Px(10.5),
            ..default()
        },
        TextColor(C_DIM),
    ));

    spawn_dropdown_row(
        commands,
        left,
        "ARENA",
        arena_lbl,
        DropdownId::IaArena,
        shell.open_dropdown == Some(DropdownId::IaArena),
    );
    spawn_dropdown_row(
        commands,
        left,
        "GAME MODE",
        mode_lbl,
        DropdownId::IaMode,
        shell.open_dropdown == Some(DropdownId::IaMode),
    );
    spawn_dropdown_row(
        commands,
        left,
        "VEHICLE",
        &car.name,
        DropdownId::IaVehicle,
        shell.open_dropdown == Some(DropdownId::IaVehicle),
    );

    let bot_row = commands
        .spawn((
            ChildOf(left),
            Node {
                width: Val::Percent(100.0),
                display: Display::Grid,
                grid_template_columns: vec![GridTrack::flex(1.0), GridTrack::flex(1.0)],
                column_gap: Val::Px(7.0),
                ..default()
            },
        ))
        .id();
    spawn_dropdown_row(
        commands,
        bot_row,
        "AI BOTS",
        &format!("{} Drivers", shell.ia_bots),
        DropdownId::IaBots,
        shell.open_dropdown == Some(DropdownId::IaBots),
    );
    spawn_dropdown_row(
        commands,
        bot_row,
        "AI SKILL",
        skill_lbl,
        DropdownId::IaSkill,
        shell.open_dropdown == Some(DropdownId::IaSkill),
    );

    let lim_row = commands
        .spawn((
            ChildOf(left),
            Node {
                width: Val::Percent(100.0),
                display: Display::Grid,
                grid_template_columns: vec![GridTrack::flex(1.0), GridTrack::flex(1.0)],
                column_gap: Val::Px(7.0),
                ..default()
            },
        ))
        .id();
    spawn_dropdown_row(
        commands,
        lim_row,
        "TIME LIMIT",
        &if shell.ia_time_limit_min == 0 {
            "Unlimited".into()
        } else {
            format!("{} min", shell.ia_time_limit_min)
        },
        DropdownId::IaTime,
        shell.open_dropdown == Some(DropdownId::IaTime),
    );
    spawn_dropdown_row(
        commands,
        lim_row,
        "SCORE LIMIT",
        &if shell.ia_condition_limit == 0 {
            "Unlimited".into()
        } else {
            score_limit_label(
                ALL_GAME_MODES[shell.ia_mode_idx % ALL_GAME_MODES.len()],
                shell.ia_condition_limit,
            )
        },
        DropdownId::IaCondition,
        shell.open_dropdown == Some(DropdownId::IaCondition),
    );

    if shell.lost_features {
        spawn_push_btn(
            commands,
            left,
            "Low Gravity [LOST]",
            if shell.ia_low_gravity { "ON" } else { "OFF" },
            ShellAction::ToggleIaLowGravity,
            chrome,
        );
        spawn_push_btn(
            commands,
            left,
            "Land Mines [LOST]",
            on_off(shell.ia_land_mines),
            ShellAction::ToggleIaLandMines,
            chrome,
        );
        spawn_push_btn(
            commands,
            left,
            "Weather [LOST]",
            LOST_WEATHERS[shell.ia_weather % LOST_WEATHERS.len()].2,
            ShellAction::CycleIaWeather,
            chrome,
        );
    }
    spawn_push_btn(
        commands,
        left,
        "5-Level Custom AI Roster",
        if shell.ia_use_custom_roster {
            "CUSTOM ON"
        } else {
            "AUTO BOTS"
        },
        ShellAction::ToggleIaCustomRoster,
        chrome,
    );
    if shell.ia_use_custom_roster {
        let teams = shell.custom_bot_teams();
        for (idx, bot) in shell
            .ia_custom_roster
            .iter()
            .take(shell.ia_bots)
            .enumerate()
        {
            let row = commands
                .spawn((
                    ChildOf(left),
                    Node {
                        width: Val::Percent(100.0),
                        flex_direction: FlexDirection::Row,
                        // On an upright phone the car and team go below the name.
                        flex_wrap: FlexWrap::Wrap,
                        column_gap: Val::Px(4.0),
                        row_gap: Val::Px(3.0),
                        align_items: AlignItems::Center,
                        ..default()
                    },
                ))
                .id();
            let skill_wrap = commands
                .spawn((
                    ChildOf(row),
                    Node {
                        flex_grow: 1.0,
                        ..default()
                    },
                ))
                .id();
            spawn_setting_row(
                commands,
                skill_wrap,
                &format!("B{} {}", idx + 1, bot.name),
                &format!("L{}", bot.aggression + 1),
                None,
                20.0,
                [-1, 1].map(|d| ShellAction::CycleCustomBotLevel(idx, d)),
                chrome,
            );
            // Both go to the next line together.
            let pair = commands
                .spawn((
                    ChildOf(row),
                    Node {
                        column_gap: Val::Px(4.0),
                        ..default()
                    },
                ))
                .id();
            let car_short = (vehicles.iter())
                .find(|v| v.vdf.eq_ignore_ascii_case(&bot.vdf_file))
                .map_or(bot.vdf_file.as_str(), |v| v.name.as_str());
            spawn_small_btn(
                commands,
                pair,
                car_short,
                ShellAction::CycleCustomBotVehicle(idx),
                C_MINT,
                chrome,
            );
            // Hot Potato has no teams.
            let team = match teams.get(idx) {
                _ if shell.last_custom_bot_team() == 0 => continue,
                Some(&team) if team > 0 => format!("T{team}"),
                _ => "T-".into(),
            };
            spawn_small_btn(
                commands,
                pair,
                &team,
                ShellAction::CycleCustomBotTeam(idx),
                C_AMBER,
                chrome,
            );
        }
    } else {
        let info = commands
            .spawn((
                ChildOf(left),
                BackgroundColor(Color::srgba(0.02, 0.045, 0.07, 0.85)),
                BorderColor::all(Color::srgba(0.20, 0.36, 0.48, 0.55)),
                Node {
                    width: Val::Percent(100.0),
                    margin: UiRect::top(Val::Auto),
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(3.0),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(info),
            Text::new(format!("Ready: {arena_lbl}  |  {mode_lbl}")),
            TextFont {
                font_size: FontSize::Px(11.5),
                ..default()
            },
            TextColor(C_RETAIL_GREEN),
        ));
        commands.spawn((
            ChildOf(info),
            Text::new("Press green LAUNCH! key below to drop directly into combat."),
            TextFont {
                font_size: FontSize::Px(10.5),
                ..default()
            },
            TextColor(C_DIM),
        ));
    }

    let right = commands
        .spawn((
            ChildOf(split),
            Node {
                width: Val::Percent(42.0),
                min_width: Val::Px(290.0),
                flex_grow: 1.0,
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(8.0),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();

    // Live selected vehicle Polaroid + specs card
    let veh_card = commands
        .spawn((
            ChildOf(right),
            BackgroundColor(Color::srgba(0.04, 0.075, 0.11, 0.92)),
            BorderColor::all(Color::srgba(0.24, 0.42, 0.56, 0.72)),
            Node {
                width: Val::Percent(100.0),
                padding: UiRect::all(Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(10.0),
                ..default()
            },
        ))
        .id();
    {
        let snap = art.car_photo(&car.snap_file, vfs, images);
        commands.spawn((
            ChildOf(veh_card),
            ImageNode {
                image: snap,
                color: Color::WHITE,
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            Node {
                width: Val::Px(104.0),
                height: Val::Px(84.0),
                flex_shrink: 0.0,
                ..default()
            },
        ));
    }
    let vmeta = commands
        .spawn((
            ChildOf(veh_card),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(3.0),
                flex_grow: 1.0,
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(vmeta),
        Text::new(car.name.clone()),
        TextFont {
            font_size: FontSize::Px(12.5),
            ..default()
        },
        TextColor(C_AMBER),
    ));
    commands.spawn((
        ChildOf(vmeta),
        Text::new(format!(
            "{} | {} HP | {} pts Armor",
            car.class,
            totals.hp,
            totals.armor / 100
        )),
        TextFont {
            font_size: FontSize::Px(10.5),
            ..default()
        },
        TextColor(C_RETAIL_GREEN),
    ));
    commands.spawn((
        ChildOf(vmeta),
        Text::new(format!(
            "{} | ${} | {} parts",
            shell.garage.variant_name,
            totals.cost,
            shell.garage.placements.len()
        )),
        TextFont {
            font_size: FontSize::Px(10.5),
            ..default()
        },
        TextColor(C_PHOSPHOR),
    ));

    let presets_box = commands
        .spawn((
            ChildOf(right),
            BackgroundColor(Color::srgba(0.04, 0.075, 0.11, 0.92)),
            BorderColor::all(Color::srgba(0.24, 0.42, 0.56, 0.72)),
            Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                padding: UiRect::all(Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(5.0),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(presets_box),
        Text::new("QUICK GAMES"),
        TextFont {
            font_size: FontSize::Px(10.5),
            ..default()
        },
        TextColor(C_AMBER),
    ));
    for (i, p) in catalog.garage.instant_presets.iter().take(7).enumerate() {
        spawn_push_btn(
            commands,
            presets_box,
            &p.name,
            &format!("{}  -  {}", level_title(&p.arena), mode_name(&p.mode)),
            ShellAction::LaunchInstantPreset(i),
            chrome,
        );
    }
    let save_row = spawn_ia_row(commands, presets_box);
    spawn_text_field(
        commands,
        save_row,
        "NAME",
        &shell.saved_game_name,
        TextFieldId::GameName,
        shell.focused_field == Some(TextFieldId::GameName),
    );
    spawn_small_btn(
        commands,
        save_row,
        "Save this setup",
        ShellAction::IaSaveGame,
        C_MINT,
        chrome,
    );
    for (i, game) in shell.saved_games.iter().enumerate() {
        let row = spawn_ia_row(commands, presets_box);
        spawn_push_btn(
            commands,
            row,
            &game.name,
            &format!("{}  -  {}", level_title(&game.level), game.mode),
            ShellAction::IaLoadGame(i),
            chrome,
        );
        spawn_small_btn(
            commands,
            row,
            "Del",
            ShellAction::IaDeleteGame(i),
            C_RED,
            chrome,
        );
    }
}

fn spawn_ia_row(commands: &mut Commands, parent: Entity) -> Entity {
    commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                flex_shrink: 0.0,
                column_gap: Val::Px(5.0),
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id()
}

/// Players see the mode's name, not its code ("ctt").
pub(super) fn mode_name(code: &str) -> String {
    i82_sim::modes::GameMode::parse(code)
        .map_or_else(|| code.to_string(), |m| m.label().to_string())
}

/// "IntSpace1" is the file's word for a bay.
fn bay_name(space: &str) -> String {
    let low = space.to_ascii_lowercase();
    match low.strip_prefix("intspace") {
        Some(n) => format!("Inside {n}"),
        None => match low.split_once("space") {
            Some((_, n)) if !n.is_empty() => format!("{} {n}", &space[..space.len() - 5 - n.len()]),
            _ => space.trim_end_matches("Space").to_string(),
        },
    }
}

fn render_multiplayer_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    net: &ShellNetClient,
    chrome: &ShellChromeSprites,
) {
    let top = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                row_gap: Val::Px(6.0),
                column_gap: Val::Px(6.0),
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    spawn_text_field(
        commands,
        top,
        "DRIVER",
        &shell.player_name,
        TextFieldId::PlayerName,
        shell.focused_field == Some(TextFieldId::PlayerName),
    );
    spawn_text_field(
        commands,
        top,
        "SERVER",
        &net.server_base_url,
        TextFieldId::ServerUrl,
        shell.focused_field == Some(TextFieldId::ServerUrl),
    );
    spawn_text_field(
        commands,
        top,
        "PASS",
        &shell.join_password,
        TextFieldId::JoinPassword,
        shell.focused_field == Some(TextFieldId::JoinPassword),
    );
    #[cfg(not(target_arch = "wasm32"))]
    spawn_small_btn(
        commands,
        top,
        "Start Local Server",
        ShellAction::MpStartLocalServer,
        C_MINT,
        chrome,
    );

    if net.ws_connected {
        let lobby = commands
            .spawn((
                ChildOf(parent),
                Node {
                    width: Val::Percent(100.0),
                    flex_grow: 1.0,
                    flex_direction: FlexDirection::Row,
                    // Side by side where both fit, else the chat goes below.
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: Val::Px(10.0),
                    row_gap: Val::Px(8.0),
                    ..default()
                },
            ))
            .id();
        let left = commands
            .spawn((
                ChildOf(lobby),
                BackgroundColor(C_CRT_BG),
                BorderColor::all(C_MINT),
                Node {
                    flex_basis: Val::Percent(50.0),
                    flex_grow: 1.0,
                    min_width: Val::Px(250.0),
                    padding: UiRect::all(Val::Px(8.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(5.0),
                    ..default()
                },
            ))
            .id();
        let (arena, mode) = net.chosen_match();
        commands.spawn((
            ChildOf(left),
            Text::new(format!(
                "ROOM: {} | {} ({}){}{}",
                net.current_room_name,
                level_title(&arena),
                mode_name(&mode),
                if net.sync_launch { " [SYNC]" } else { "" },
                if net.next_match.is_some() {
                    " [NEXT]"
                } else {
                    ""
                }
            )),
            TextFont {
                font_size: FontSize::Px(12.5),
                ..default()
            },
            TextColor(C_RETAIL_GREEN),
        ));
        let skill_str = match net.room_ai_difficulty {
            0 => "Easy",
            2 => "Hard",
            _ => "Med",
        };
        let budget_str = if net.room_max_value == 0 {
            "Unlimited".to_string()
        } else {
            format!("${}", net.room_max_value)
        };
        let rules_str = if net.room_restrict_flags.is_empty() {
            "Open".to_string()
        } else {
            let name = |flag: &String| {
                let known = RETAIL_RESTRICT_FLAGS.iter().find(|f| f.0 == flag);
                known.map_or(flag.replace('_', " "), |f| f.1.to_string())
            };
            let names: Vec<String> = net.room_restrict_flags.iter().map(name).collect();
            names.join(", ")
        };
        commands.spawn((
            ChildOf(left),
            BackgroundColor(Color::srgba(0.03, 0.06, 0.095, 0.90)),
            BorderColor::all(Color::srgba(0.22, 0.38, 0.52, 0.65)),
            Node {
                width: Val::Percent(100.0),
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                ..default()
            },
            children![
                (
                    Text::new(format!(
                        "Bots: {} ({skill_str}) | Time: {}m | Budget: {budget_str} | Auto-Respawn: {}",
                        net.room_ai_bots,
                        net.room_time_limit_min,
                        if net.room_auto_respawn { "ON" } else { "OFF" }
                    )),
                    TextFont {
                        font_size: FontSize::Px(10.0),
                        ..default()
                    },
                    TextColor(C_AMBER),
                ),
                (
                    Text::new(format!("Restrictions: {rules_str}")),
                    TextFont {
                        font_size: FontSize::Px(9.8),
                        ..default()
                    },
                    TextColor(C_DIM),
                ),
            ],
        ));

        // Always render local player at top of roster so solo host & guests see their own Ready/Team/Ping card.
        let local_role = if net.is_host() { "[HOST] " } else { "" };
        let local_row = commands
            .spawn((
                ChildOf(left),
                BackgroundColor(if net.local_ready {
                    Color::srgba(0.05, 0.22, 0.11, 0.92)
                } else {
                    Color::srgba(0.045, 0.09, 0.14, 0.92)
                }),
                BorderColor::all(if net.local_ready {
                    C_RETAIL_GREEN
                } else {
                    C_AMBER
                }),
                Node {
                    width: Val::Percent(100.0),
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(6.0),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(local_row),
            Text::new(format!(
                "{local_role}{} (YOU) | {} | {} | {}ms",
                shell.player_name,
                catalog.car_name(&shell.garage.vehicle_vdf),
                room_team_name(net.local_team as i32),
                net.last_rtt_ms
            )),
            TextFont {
                font_size: FontSize::Px(11.0),
                ..default()
            },
            TextColor(C_PHOSPHOR),
        ));
        commands.spawn((
            ChildOf(local_row),
            Text::new(if net.local_ready { "READY" } else { "WAIT" }),
            TextFont {
                font_size: FontSize::Px(10.5),
                ..default()
            },
            TextColor(if net.local_ready {
                C_RETAIL_GREEN
            } else {
                C_AMBER
            }),
        ));

        for peer in &net.peers {
            if Some(peer.peer_id) == net.local_peer_id {
                continue;
            }
            let role = if Some(peer.peer_id) == net.host_peer_id {
                "[HOST] "
            } else {
                ""
            };
            let prow = commands
                .spawn((
                    ChildOf(left),
                    BackgroundColor(Color::srgba(0.04, 0.075, 0.115, 0.90)),
                    BorderColor::all(if peer.ready {
                        C_RETAIL_GREEN
                    } else {
                        Color::srgba(0.22, 0.38, 0.52, 0.65)
                    }),
                    Node {
                        width: Val::Percent(100.0),
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        flex_direction: FlexDirection::Row,
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(6.0),
                        ..default()
                    },
                ))
                .id();
            commands.spawn((
                ChildOf(prow),
                Text::new(format!(
                    "{role}{} | {} | {} | {}{}",
                    peer.name,
                    catalog.car_name_or_chassis(&peer.vehicle, peer.chassis.as_deref()),
                    room_team_name(peer.team as i32),
                    if peer.ready { "READY" } else { "WAIT" },
                    // Others report theirs only once they drive.
                    if peer.ping_ms > 0 {
                        format!(" | {}ms", peer.ping_ms)
                    } else {
                        String::new()
                    }
                )),
                TextFont {
                    font_size: FontSize::Px(11.0),
                    ..default()
                },
                TextColor(if peer.ready {
                    C_RETAIL_GREEN
                } else {
                    C_PHOSPHOR
                }),
            ));
            if net.is_host() {
                spawn_small_btn(
                    commands,
                    prow,
                    "Kick",
                    ShellAction::MpKickPeer(peer.peer_id),
                    C_RED,
                    chrome,
                );
            }
        }
        if net.is_host() {
            let host_ctrl = commands
                .spawn((
                    ChildOf(left),
                    Node {
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::Wrap,
                        row_gap: Val::Px(5.0),
                        column_gap: Val::Px(5.0),
                        ..default()
                    },
                ))
                .id();
            spawn_small_btn(
                commands,
                host_ctrl,
                "Next Arena >",
                ShellAction::MpHostCycleArena(1),
                C_AMBER,
                chrome,
            );
            spawn_small_btn(
                commands,
                host_ctrl,
                "Next Mode >",
                ShellAction::MpHostCycleMode(1),
                C_AMBER,
                chrome,
            );
        }
        let btns = commands
            .spawn((
                ChildOf(left),
                Node {
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    row_gap: Val::Px(6.0),
                    column_gap: Val::Px(6.0),
                    margin: UiRect::top(Val::Auto),
                    ..default()
                },
            ))
            .id();
        spawn_small_btn(
            commands,
            btns,
            if net.local_ready { "Unready" } else { "Ready" },
            ShellAction::MpToggleReady,
            C_MINT,
            chrome,
        );
        spawn_small_btn(
            commands,
            btns,
            &if net.local_team == 0 {
                "No Team".to_string()
            } else {
                format!("Team {}", team_color_name(net.local_team as i32))
            },
            ShellAction::MpCycleTeam,
            C_AMBER,
            chrome,
        );
        if net.is_host() {
            spawn_small_btn(
                commands,
                btns,
                "Change Setup",
                ShellAction::MpChangeSetup,
                C_AMBER,
                chrome,
            );
            spawn_small_btn(
                commands,
                btns,
                "Launch Match",
                ShellAction::MpLaunchMatch,
                C_MINT,
                chrome,
            );
        }
        spawn_small_btn(
            commands,
            btns,
            "Leave",
            ShellAction::MpLeaveRoom,
            C_RED,
            chrome,
        );

        let right = commands
            .spawn((
                ChildOf(lobby),
                BackgroundColor(C_CRT_BG),
                BorderColor::all(C_CRT_BORDER),
                Node {
                    flex_basis: Val::Percent(40.0),
                    flex_grow: 1.0,
                    min_width: Val::Px(250.0),
                    padding: UiRect::all(Val::Px(8.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(4.0),
                    ..default()
                },
            ))
            .id();
        render_room_chat(commands, right, shell, net, chrome, 10);
    } else {
        let list = commands
            .spawn((
                ChildOf(parent),
                BackgroundColor(C_CRT_BG),
                BorderColor::all(C_CRT_BORDER),
                Node {
                    width: Val::Percent(100.0),
                    flex_grow: 1.0,
                    padding: UiRect::all(Val::Px(8.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(5.0),
                    ..default()
                },
            ))
            .id();
        if let Some(err) = &net.last_error {
            commands.spawn((
                ChildOf(list),
                Text::new(format!("Notice: {err}")),
                TextFont {
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(C_RED),
            ));
        }
        if net.rooms_loading {
            commands.spawn((
                ChildOf(list),
                Text::new("Scanning V-Net rooms..."),
                TextFont {
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextColor(C_AMBER),
            ));
        } else if net.rooms.is_empty() {
            commands.spawn((
                ChildOf(list),
                Text::new("No open rooms yet. Click Refresh or Host Game below."),
                TextFont {
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextColor(C_DIM),
            ));
        } else {
            let tbl_hdr = commands
                .spawn((
                    ChildOf(list),
                    BackgroundColor(Color::srgba(0.06, 0.11, 0.16, 0.95)),
                    BorderColor::all(Color::srgba(0.26, 0.44, 0.58, 0.72)),
                    Node {
                        width: Val::Percent(100.0),
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(8.0),
                        ..default()
                    },
                ))
                .id();
            for (lbl, pct) in [
                ("ROOM NAME", 37.0),
                ("ARENA", 21.0),
                ("MODE", 18.0),
                ("PLAYERS", 12.0),
                ("ACTION", 12.0),
            ] {
                commands.spawn((
                    ChildOf(tbl_hdr),
                    Text::new(lbl),
                    TextFont {
                        font_size: FontSize::Px(10.0),
                        ..default()
                    },
                    TextColor(C_AMBER),
                    Node {
                        width: Val::Percent(pct),
                        ..default()
                    },
                ));
            }
            let per_page = 8usize;
            let total_pages = net.rooms.len().div_ceil(per_page).max(1);
            let cur_page = shell.mp_room_page.min(total_pages - 1);
            for r in net.rooms.iter().skip(cur_page * per_page).take(per_page) {
                let sync = match (r.launched, r.sync_launch) {
                    (true, _) => " [STARTED]",
                    (_, true) => " [SYNC]",
                    _ => "",
                };
                let lock = if r.has_password { "[LOCK] " } else { "" };
                let normal_bg = Color::srgba(0.045, 0.085, 0.13, 0.94);
                let hover_bg = Color::srgba(0.09, 0.17, 0.24, 0.98);
                let normal_bd = Color::srgba(0.22, 0.38, 0.52, 0.70);
                let row = commands
                    .spawn((
                        ChildOf(list),
                        ShellAction::MpJoinRoom {
                            room_id: r.id.clone(),
                            arena: r.arena.clone(),
                            mode: r.mode.clone(),
                        },
                        ShellHoverBg {
                            normal: normal_bg,
                            hover: hover_bg,
                            border_normal: normal_bd,
                            border_hover: C_AMBER,
                        },
                        BackgroundColor(normal_bg),
                        BorderColor::all(normal_bd),
                        Node {
                            width: Val::Percent(100.0),
                            min_height: Val::Px(38.0),
                            padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                            border: UiRect::all(Val::Px(1.0)),
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(8.0),
                            ..default()
                        },
                    ))
                    .id();
                let name_col = commands
                    .spawn((
                        ChildOf(row),
                        Node {
                            width: Val::Percent(37.0),
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(1.0),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                    ))
                    .id();
                commands.spawn((
                    ChildOf(name_col),
                    Text::new(format!("{lock}{}{sync}", r.name)),
                    TextFont {
                        font_size: FontSize::Px(12.0),
                        ..default()
                    },
                    TextColor(C_PHOSPHOR),
                ));
                if !r.description.trim().is_empty() {
                    commands.spawn((
                        ChildOf(name_col),
                        Text::new(r.description.trim().to_string()),
                        TextFont {
                            font_size: FontSize::Px(9.5),
                            ..default()
                        },
                        TextColor(C_DIM),
                    ));
                }
                commands.spawn((
                    ChildOf(row),
                    Text::new(level_title(&r.arena)),
                    TextFont {
                        font_size: FontSize::Px(11.5),
                        ..default()
                    },
                    TextColor(C_AMBER),
                    Node {
                        width: Val::Percent(21.0),
                        ..default()
                    },
                ));
                commands.spawn((
                    ChildOf(row),
                    Text::new(mode_name(&r.mode)),
                    TextFont {
                        font_size: FontSize::Px(11.0),
                        ..default()
                    },
                    TextColor(C_PHOSPHOR),
                    Node {
                        width: Val::Percent(18.0),
                        ..default()
                    },
                ));
                commands.spawn((
                    ChildOf(row),
                    // Computer drivers take a place too.
                    Text::new(format!(
                        "{}/{}",
                        r.players + usize::from(r.ai_bots),
                        r.max_players
                    )),
                    TextFont {
                        font_size: FontSize::Px(11.5),
                        ..default()
                    },
                    TextColor(C_RETAIL_GREEN),
                    Node {
                        width: Val::Percent(12.0),
                        ..default()
                    },
                ));
                commands.spawn((
                    ChildOf(row),
                    BackgroundColor(Color::srgba(0.05, 0.22, 0.10, 0.92)),
                    BorderColor::all(C_RETAIL_GREEN),
                    Node {
                        width: Val::Percent(12.0),
                        padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    children![(
                        Text::new("JOIN"),
                        TextFont {
                            font_size: FontSize::Px(10.5),
                            ..default()
                        },
                        TextColor(C_RETAIL_GREEN),
                    )],
                ));
            }
            if total_pages > 1 {
                let pager = commands
                    .spawn((
                        ChildOf(list),
                        Node {
                            width: Val::Percent(100.0),
                            margin: UiRect::top(Val::Px(4.0)),
                            flex_direction: FlexDirection::Row,
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                    ))
                    .id();
                spawn_small_btn(
                    commands,
                    pager,
                    "< PREV",
                    ShellAction::MpRoomPageDelta(-1),
                    C_AMBER,
                    chrome,
                );
                commands.spawn((
                    ChildOf(pager),
                    Text::new(format!(
                        "ROOMS {}-{} OF {} (PAGE {}/{})",
                        cur_page * per_page + 1,
                        ((cur_page + 1) * per_page).min(net.rooms.len()),
                        net.rooms.len(),
                        cur_page + 1,
                        total_pages
                    )),
                    TextFont {
                        font_size: FontSize::Px(10.5),
                        ..default()
                    },
                    TextColor(C_RETAIL_LABEL),
                ));
                spawn_small_btn(
                    commands,
                    pager,
                    "NEXT >",
                    ShellAction::MpRoomPageDelta(1),
                    C_AMBER,
                    chrome,
                );
            }
        }
    }
}

fn render_host_mp_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    chrome: &ShellChromeSprites,
) {
    let arenas = shell.available_arenas(catalog);
    let arena_lbl = arenas
        .get(shell.host_arena_idx % arenas.len().max(1))
        .map(|a| a.1.as_str())
        .unwrap_or("m10");
    let mode_lbl = ONLINE_GAME_MODES[shell.host_mode_idx % ONLINE_GAME_MODES.len()].label();
    let skill_lbl = match shell.host_ai_skill {
        0 => "Easy",
        2 => "Hard",
        _ => "Medium",
    };

    let form = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .id();
    // Name and password stay with the room.
    if !shell.changing_setup {
        let name_row = commands
            .spawn((
                ChildOf(form),
                Node {
                    width: Val::Percent(100.0),
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(6.0),
                    ..default()
                },
            ))
            .id();
        spawn_text_field(
            commands,
            name_row,
            "ROOM NAME",
            &shell.host_room_name,
            TextFieldId::HostRoomName,
            shell.focused_field == Some(TextFieldId::HostRoomName),
        );
        spawn_text_field(
            commands,
            name_row,
            "PASSWORD (OPT)",
            &shell.host_password,
            TextFieldId::HostPassword,
            shell.focused_field == Some(TextFieldId::HostPassword),
        );
        let desc_row = commands
            .spawn((
                ChildOf(form),
                Node {
                    width: Val::Percent(100.0),
                    flex_direction: FlexDirection::Row,
                    ..default()
                },
            ))
            .id();
        spawn_text_field(
            commands,
            desc_row,
            "DESCRIPTION",
            &shell.host_room_desc,
            TextFieldId::HostRoomDesc,
            shell.focused_field == Some(TextFieldId::HostRoomDesc),
        );
    }
    let cols = commands
        .spawn((
            ChildOf(form),
            Node {
                width: Val::Percent(100.0),
                display: Display::Grid,
                grid_template_columns: vec![GridTrack::flex(1.0), GridTrack::flex(1.0)],
                row_gap: Val::Px(5.0),
                column_gap: Val::Px(8.0),
                ..default()
            },
        ))
        .id();
    spawn_dropdown_row(
        commands,
        cols,
        "ARENA",
        arena_lbl,
        DropdownId::HostArena,
        shell.open_dropdown == Some(DropdownId::HostArena),
    );
    spawn_dropdown_row(
        commands,
        cols,
        "MODE",
        mode_lbl,
        DropdownId::HostMode,
        shell.open_dropdown == Some(DropdownId::HostMode),
    );
    spawn_dropdown_row(
        commands,
        cols,
        "MAX PLAYERS",
        &format!("{} Players", shell.host_max_players),
        DropdownId::HostMaxPlayers,
        shell.open_dropdown == Some(DropdownId::HostMaxPlayers),
    );
    spawn_dropdown_row(
        commands,
        cols,
        "AI BOTS",
        &format!("{} Bots", shell.host_ai_bots),
        DropdownId::HostBots,
        shell.open_dropdown == Some(DropdownId::HostBots),
    );
    spawn_dropdown_row(
        commands,
        cols,
        "AI SKILL",
        skill_lbl,
        DropdownId::HostSkill,
        shell.open_dropdown == Some(DropdownId::HostSkill),
    );
    let weight_lbl = WEIGHT_CLASS_LIMITS[shell.host_max_weight_idx % WEIGHT_CLASS_LIMITS.len()].1;
    spawn_dropdown_row(
        commands,
        cols,
        "MAX WEIGHT",
        weight_lbl,
        DropdownId::HostWeight,
        shell.open_dropdown == Some(DropdownId::HostWeight),
    );
    let budget_lbl = if shell.host_max_value == 0 {
        "Unlimited".to_string()
    } else {
        format!("${}", shell.host_max_value)
    };
    spawn_dropdown_row(
        commands,
        cols,
        "MAX BUDGET",
        &budget_lbl,
        DropdownId::HostBudget,
        shell.open_dropdown == Some(DropdownId::HostBudget),
    );
    let time_lbl = if shell.host_time_limit_min == 0 {
        "Unlimited".to_string()
    } else {
        format!("{} min", shell.host_time_limit_min)
    };
    spawn_dropdown_row(
        commands,
        cols,
        "TIME LIMIT",
        &time_lbl,
        DropdownId::HostTime,
        shell.open_dropdown == Some(DropdownId::HostTime),
    );
    let cond_lbl = if shell.host_condition_limit == 0 {
        "Unlimited".to_string()
    } else {
        score_limit_label(
            ONLINE_GAME_MODES[shell.host_mode_idx % ONLINE_GAME_MODES.len()],
            shell.host_condition_limit,
        )
    };
    spawn_dropdown_row(
        commands,
        cols,
        "SCORE / LAP LIMIT",
        &cond_lbl,
        DropdownId::HostCondition,
        shell.open_dropdown == Some(DropdownId::HostCondition),
    );
    let mode = ONLINE_GAME_MODES[shell.host_mode_idx % ONLINE_GAME_MODES.len()];
    if mode == GameMode::HotPotato {
        spawn_dropdown_row(
            commands,
            cols,
            "POTATO TIMER",
            &format!("{} sec", shell.host_potato_timer_sec),
            DropdownId::HostPotato,
            shell.open_dropdown == Some(DropdownId::HostPotato),
        );
    }
    let flags_row = commands
        .spawn((
            ChildOf(form),
            Node {
                width: Val::Percent(100.0),
                display: Display::Grid,
                // Five columns on a desktop, as many as fit their text on a phone.
                grid_template_columns: vec![RepeatedGridTrack::minmax(
                    GridTrackRepetition::AutoFill,
                    MinTrackSizingFunction::Px(112.0),
                    MaxTrackSizingFunction::Fraction(1.0),
                )],
                column_gap: Val::Px(4.0),
                row_gap: Val::Px(4.0),
                ..default()
            },
        ))
        .id();
    for &(flag, lbl) in RETAIL_RESTRICT_FLAGS {
        let on = shell.host_restrict_flags.iter().any(|f| f == flag);
        let btn = spawn_small_btn(
            commands,
            flags_row,
            &format!("{lbl}: {}", if on { "ON" } else { "OFF" }),
            ShellAction::HostToggleRestrict(flag),
            if on { C_RED } else { C_PHOSPHOR },
            chrome,
        );
        commands.entity(btn).entry::<Node>().and_modify(|mut node| {
            // Long names take two lines on a phone.
            (node.height, node.min_height) = (Val::Auto, Val::Px(26.0));
        });
    }
    if shell.lost_features {
        let on = shell
            .host_restrict_flags
            .iter()
            .any(|f| f == LOW_GRAVITY_FLAG);
        spawn_push_btn(
            commands,
            form,
            "Low Gravity [LOST]",
            if on { "ON" } else { "OFF" },
            ShellAction::HostToggleRestrict(LOW_GRAVITY_FLAG),
            chrome,
        );
        spawn_push_btn(
            commands,
            form,
            "Weather [LOST]",
            LOST_WEATHERS[lost_weather_index(&shell.host_restrict_flags)].2,
            ShellAction::HostCycleWeather,
            chrome,
        );
    }
    if matches!(
        ONLINE_GAME_MODES[shell.host_mode_idx % ONLINE_GAME_MODES.len()],
        GameMode::KillFest | GameMode::Scored
    ) {
        spawn_push_btn(
            commands,
            form,
            "Teams",
            match shell.host_team_count {
                2 => "2 TEAMS",
                3 => "3 TEAMS",
                4 => "4 TEAMS",
                _ => "OFF",
            },
            ShellAction::HostCycleTeams,
            chrome,
        );
    }
    spawn_push_btn(
        commands,
        form,
        "Synchronize Launch (Wait For All Players Ready)",
        if shell.host_sync_launch { "ON" } else { "OFF" },
        ShellAction::HostToggleSyncLaunch,
        chrome,
    );
    // Shell 0x100952a0: this mode never asks.
    let mode = ONLINE_GAME_MODES[shell.host_mode_idx % ONLINE_GAME_MODES.len()];
    let potato = mode == GameMode::HotPotato;
    spawn_push_btn(
        commands,
        form,
        "Room-Wide Auto-Respawn (4.5s Automatic)",
        if potato {
            "ON (HOT POTATO)"
        } else {
            on_off(shell.host_auto_respawn)
        },
        ShellAction::HostToggleAutoRespawn,
        chrome,
    );
}

/// One short line for the small panel; a stat the part does not have is left out.
fn selected_part_facts(part: &i82_sim::catalog::WeaponCatalogEntry) -> String {
    let mut facts = vec![format!("${}", part.cost)];
    if part.damage > 0 {
        facts.push(format!("DMG {}", part.damage));
    }
    if part.ammo > 0 {
        facts.push(format!("Ammo {}", part.ammo));
    }
    if part.armor_points >= 100 {
        facts.push(format!("+{} Armor", part.armor_points / 100));
    }
    facts.join(" | ")
}

/// A panel picture as its own node: on a padded node it would shrink into the padding.
fn spawn_panel_art(commands: &mut Commands, parent: Entity, image: Handle<Image>, rect: [f32; 4]) {
    commands.spawn((
        ChildOf(parent),
        ImageNode {
            image,
            color: Color::WHITE,
            image_mode: NodeImageMode::Stretch,
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            left: lx(rect[0]),
            top: lx(rect[1]),
            width: lx(rect[2]),
            height: lx(rect[3]),
            ..default()
        },
    ));
}

/// Retail 1999 Vehicle Customization (`svcwbg01.rim` + `svcwcr01/04.rim` + all bays + `svcwbg02/03.rim`).
#[allow(clippy::too_many_arguments)]
fn render_garage_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    net: &ShellNetClient,
    art: &mut ShellArtCache,
    vfs: &dyn i82_vfs::VfsProvider,
    images: &mut Assets<Image>,
    chrome: &ShellChromeSprites,
) {
    let car = shell.current_vehicle(catalog);
    let totals = shell
        .garage
        .compute_totals(&car, &catalog.garage, shell.lost_features);
    let grid = grid_for_vehicle(&catalog.garage, &car);
    let spaces = grid.as_ref().map(|g| g.spaces.clone()).unwrap_or_default();
    let all_weapons = weapons_with_lost(&catalog.garage, shell.lost_features);
    let room_violations = if net.ws_connected {
        room_rule_violations(
            &car,
            &totals,
            &shell.garage.placements,
            &all_weapons,
            net.room_max_value,
            &net.room_max_weight_class,
            &net.room_restrict_flags,
        )
    } else {
        Vec::new()
    };

    // 1) Main left/center panel (`svcwbg01.rim`: 0,0, 561x504)
    if let Some(bg1) = art.ensure("svcwbg01.rim", vfs, images) {
        commands.spawn((
            ChildOf(parent),
            ImageNode {
                image: bg1,
                color: Color::WHITE,
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            Node {
                position_type: PositionType::Absolute,
                left: lx(0.0),
                top: lx(0.0),
                width: lx(561.0),
                height: lx(504.0),
                ..default()
            },
        ));
    }

    // Retail title ("VEHICLE CUSTOMIZATION" at 190, 44)
    commands.spawn((
        ChildOf(parent),
        Node {
            position_type: PositionType::Absolute,
            left: lx(190.0),
            top: lx(41.0),
            width: lx(320.0),
            height: lx(22.0),
            align_items: AlignItems::Center,
            ..default()
        },
        children![(
            Text::new("VEHICLE CUSTOMIZATION"),
            TextFont {
                font_size: FontSize::Px(15.0),
                ..default()
            },
            TextColor(C_RETAIL_LABEL),
        )],
    ));

    // 2) Four vertical Parts Catalog tabs along left edge of list
    let tab_specs: [(u8, &str, f32); 4] = [
        (0, "Weapons", 100.0),
        (1, "Specials", 164.0),
        (2, "Shields", 228.0),
        (3, "Internal", 292.0),
    ];
    for (idx, lbl, y) in tab_specs {
        let active = shell.garage.part_filter == idx;
        let btn = commands
            .spawn((
                ChildOf(parent),
                ShellAction::GarageSetPartFilter(idx),
                ShellSpriteButton {
                    normal: if active {
                        chrome.small_hover.clone()
                    } else {
                        chrome.small_normal.clone()
                    },
                    hover: chrome.small_hover.clone(),
                    pressed: chrome.small_pressed.clone(),
                },
                ImageNode {
                    image: if active {
                        chrome.small_hover.clone()
                    } else {
                        chrome.small_normal.clone()
                    },
                    color: Color::WHITE,
                    image_mode: NodeImageMode::Stretch,
                    ..default()
                },
                Node {
                    position_type: PositionType::Absolute,
                    left: lx(56.0),
                    top: lx(y),
                    width: lx(88.0),
                    height: lx(54.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(btn),
            Text::new(lbl),
            TextFont {
                font_size: FontSize::Px(12.0),
                ..default()
            },
            TextColor(if active { Color::BLACK } else { C_RETAIL_LABEL }),
        ));
    }

    // 3) Parts list box (`svcwlb01.rim`: x=148, y=68, 210x409)
    let list_bg = art.ensure("svcwlb01.rim", vfs, images).unwrap_or_default();
    spawn_panel_art(commands, parent, list_bg, [148.0, 68.0, 212.0, 409.0]);
    let list_box = commands
        .spawn((
            ChildOf(parent),
            Node {
                position_type: PositionType::Absolute,
                left: lx(148.0),
                top: lx(68.0),
                width: lx(212.0),
                height: lx(409.0),
                padding: UiRect {
                    left: Val::Px(8.0),
                    right: Val::Px(14.0),
                    top: Val::Px(8.0),
                    bottom: Val::Px(8.0),
                },
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(5.0),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();

    if shell.garage.part_filter == 3 {
        fn tier_lbl(list: &[i82_sim::catalog::UpgradeTierInfo], idx: u32) -> String {
            list.get(idx as usize)
                .map(|t| format!("{} (${})", t.name, t.cost))
                .unwrap_or_else(|| "Stock".to_string())
        }
        commands.spawn((
            ChildOf(list_box),
            Text::new("INTERNAL COMPONENTS"),
            TextFont {
                font_size: FontSize::Px(12.0),
                ..default()
            },
            TextColor(C_AMBER),
        ));
        for (lbl, val, slot) in [
            (
                "ENGINE (max speed)",
                tier_lbl(&catalog.garage.engine_tiers, shell.garage.engine),
                0u8,
            ),
            (
                "TRANS (acceleration)",
                tier_lbl(
                    &catalog.garage.transmission_tiers,
                    shell.garage.transmission,
                ),
                1,
            ),
            (
                "SUSP (handling)",
                tier_lbl(&catalog.garage.suspension_tiers, shell.garage.suspension),
                2,
            ),
            (
                "BRAKES (stopping)",
                tier_lbl(&catalog.garage.brakes_tiers, shell.garage.brakes),
                3,
            ),
        ] {
            let row = commands
                .spawn((
                    ChildOf(list_box),
                    BackgroundColor(Color::srgba(0.02, 0.05, 0.07, 0.88)),
                    BorderColor::all(C_CRT_BORDER),
                    Node {
                        width: Val::Percent(100.0),
                        padding: UiRect::all(Val::Px(6.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(4.0),
                        ..default()
                    },
                ))
                .id();
            commands.spawn((
                ChildOf(row),
                Text::new(format!("{lbl}: {val}")),
                TextFont {
                    font_size: FontSize::Px(11.0),
                    ..default()
                },
                TextColor(C_RETAIL_GREEN),
            ));
            let ctrls = commands
                .spawn((
                    ChildOf(row),
                    Node {
                        flex_direction: FlexDirection::Row,
                        column_gap: Val::Px(6.0),
                        ..default()
                    },
                ))
                .id();
            spawn_small_btn(
                commands,
                ctrls,
                "< Downgrade",
                ShellAction::GarageCycleUpgrade(slot, -1),
                C_PHOSPHOR,
                chrome,
            );
            spawn_small_btn(
                commands,
                ctrls,
                "Upgrade >",
                ShellAction::GarageCycleUpgrade(slot, 1),
                C_AMBER,
                chrome,
            );
        }
    } else {
        let filtered: Vec<(usize, &i82_sim::catalog::WeaponCatalogEntry)> = all_weapons
            .iter()
            .enumerate()
            .filter(|(_, w)| {
                w.item_type == u32::from(shell.garage.part_filter) && shell.part_on_sale(w)
            })
            .collect();
        let balance = shell.trip_balance(catalog);
        let per_page = 6usize;
        let total_pages = filtered.len().div_ceil(per_page).max(1);
        let page = shell.garage.part_page.min(total_pages - 1);

        for (orig_idx, wp) in filtered.iter().skip(page * per_page).take(per_page) {
            let selected = shell.garage.selected_part_idx == *orig_idx;
            let banned = net.ws_connected && part_banned_by_room(wp, &net.room_restrict_flags);
            // Parts you can't yet afford are greyed out, as in the original.
            let too_dear = balance.is_some_and(|b| i64::from(wp.cost) > b)
                || shell.garage.capped(wp, &all_weapons);
            let row = commands
                .spawn((
                    ChildOf(list_box),
                    ShellAction::GarageSelectPart(*orig_idx),
                    BackgroundColor(if banned {
                        Color::srgba(0.18, 0.04, 0.04, 0.88)
                    } else if selected {
                        Color::srgba(0.06, 0.24, 0.12, 0.92)
                    } else {
                        Color::srgba(0.02, 0.04, 0.07, 0.82)
                    }),
                    BorderColor::all(if banned {
                        C_RED
                    } else if selected {
                        C_RETAIL_GREEN
                    } else {
                        Color::srgba(0.20, 0.34, 0.44, 0.55)
                    }),
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(64.0),
                        padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                        border: UiRect::all(Val::Px(if selected { 1.5 } else { 1.0 })),
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(6.0),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                ))
                .id();
            if let Some(icon) = art.ensure(&wp.sprite_file, vfs, images) {
                let iw = (wp.width as f32 * 16.0).clamp(24.0, 52.0);
                let ih = (wp.height as f32 * 16.0).clamp(24.0, 52.0);
                commands.spawn((
                    ChildOf(row),
                    ImageNode {
                        image: icon,
                        color: Color::WHITE,
                        image_mode: NodeImageMode::Stretch,
                        ..default()
                    },
                    Node {
                        width: Val::Px(iw),
                        height: Val::Px(ih),
                        flex_shrink: 0.0,
                        ..default()
                    },
                ));
            }
            let info = commands
                .spawn((
                    ChildOf(row),
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(2.0),
                        flex_grow: 1.0,
                        overflow: Overflow::clip(),
                        ..default()
                    },
                ))
                .id();
            commands.spawn((
                ChildOf(info),
                Text::new(if banned {
                    format!("[BANNED] {}", wp.name)
                } else {
                    wp.name.clone()
                }),
                TextFont {
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(if banned {
                    C_RED
                } else if too_dear {
                    C_DIM
                } else if selected {
                    C_RETAIL_GREEN
                } else {
                    C_PHOSPHOR
                }),
            ));
            commands.spawn((
                ChildOf(info),
                Text::new(format!(
                    "${}  |  {} lb  |  {}x{}",
                    wp.cost, wp.weight, wp.width, wp.height
                )),
                TextFont {
                    font_size: FontSize::Px(10.0),
                    ..default()
                },
                TextColor(C_AMBER),
            ));
            commands.spawn((
                ChildOf(info),
                Text::new(format!("Mount: {} | Ammo {}", wp.mount_point, wp.ammo)),
                TextFont {
                    font_size: FontSize::Px(9.5),
                    ..default()
                },
                TextColor(C_DIM),
            ));
        }

        let pager = commands
            .spawn((
                ChildOf(list_box),
                Node {
                    width: Val::Percent(100.0),
                    margin: UiRect::top(Val::Auto),
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(4.0),
                    ..default()
                },
            ))
            .id();
        if total_pages > 1 {
            spawn_small_btn(
                commands,
                pager,
                "< Prev",
                ShellAction::GaragePartPage(-1),
                C_PHOSPHOR,
                chrome,
            );
            commands.spawn((
                ChildOf(pager),
                Text::new(format!("{}/{total_pages}", page + 1)),
                TextFont {
                    font_size: FontSize::Px(10.5),
                    ..default()
                },
                TextColor(C_RETAIL_LABEL),
            ));
            spawn_small_btn(
                commands,
                pager,
                "Next >",
                ShellAction::GaragePartPage(1),
                C_PHOSPHOR,
                chrome,
            );
        }
    }

    // Utility strip at bottom of list_box (always accessible)
    let util_row = commands
        .spawn((
            ChildOf(list_box),
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(4.0),
                row_gap: Val::Px(3.0),
                ..default()
            },
        ))
        .id();
    spawn_small_btn(
        commands,
        util_row,
        "Auto-Fit",
        ShellAction::GarageAutoPlaceSelected,
        C_RETAIL_GREEN,
        chrome,
    );
    if shell.trip_garage.is_none() {
        spawn_small_btn(
            commands,
            util_row,
            "Stock",
            ShellAction::GarageRestoreStock,
            C_AMBER,
            chrome,
        );
    }
    if shell.garage_snapshot.is_some() {
        spawn_small_btn(
            commands,
            util_row,
            "Revert",
            ShellAction::GarageRevert,
            C_RED,
            chrome,
        );
    }
    if shell.trip_garage.is_none() {
        spawn_small_btn(
            commands,
            util_row,
            "Keep",
            ShellAction::GarageKeepOwn,
            C_MINT,
            chrome,
        );
    }
    spawn_small_btn(
        commands,
        util_row,
        "Save .VDF",
        ShellAction::GarageSaveVdf,
        C_PHOSPHOR,
        chrome,
    );
    if shell.trip_garage.is_none() {
        spawn_small_btn(
            commands,
            util_row,
            "Load .VDF",
            ShellAction::GarageLoadVdf,
            C_MINT,
            chrome,
        );
    }

    // 4) Car Blueprint Outline (`svcwcr01.rim` or `svcwcr04.rim` for Truck/Bus: x=366, y=68, 183x409)
    let blueprint_name = grid
        .as_ref()
        .map(|g| {
            let low = g.chassis_image.to_ascii_lowercase();
            if car.silhouette_file.eq_ignore_ascii_case("cftbik01.rim") {
                "cftbik01.rim"
            } else if low.contains("svcwcr04")
                || car
                    .silhouette_file
                    .to_ascii_lowercase()
                    .contains("svcwcr04")
            {
                "svcwcr04.rim"
            } else {
                "svcwcr01.rim"
            }
        })
        .unwrap_or("svcwcr01.rim");
    if let Some(bp_img) = art.ensure(blueprint_name, vfs, images) {
        commands.spawn((
            ChildOf(parent),
            ImageNode {
                image: bp_img,
                color: Color::WHITE,
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            Node {
                position_type: PositionType::Absolute,
                left: lx(366.0),
                top: lx(68.0),
                width: lx(183.0),
                height: lx(409.0),
                ..default()
            },
        ));
    }

    // 5) Render ALL bays simultaneously on top of the blueprint at exact retail .def coordinates!
    // Cell size is retail 22px * 1.2 = 26.4px square.
    let cell_px = 22.0 * LDL_SCALE;
    // The Internal tab has no part to pick, so none is described either.
    let selected_wp = (shell.garage.part_filter != 3)
        .then(|| all_weapons.get(shell.garage.selected_part_idx))
        .flatten();

    for (bay_idx, sp) in spaces.iter().enumerate() {
        let bx = sp.x as f32 * LDL_SCALE;
        let by = sp.y as f32 * LDL_SCALE;
        let bw = sp.width as f32 * cell_px;
        let bh = sp.height as f32 * cell_px;
        let plate_name = grid_plate_rim_for_state(&car, &spaces, sp, &shell.garage);
        let bay_accepts = selected_wp.is_some_and(|w| part_allowed_in_space(w, sp));

        if let Some(plate_img) = art.ensure(&plate_name, vfs, images) {
            commands.spawn((
                ChildOf(parent),
                ImageNode {
                    image: plate_img,
                    color: if bay_accepts {
                        Color::WHITE
                    } else {
                        Color::srgb(0.72, 0.76, 0.80)
                    },
                    image_mode: NodeImageMode::Stretch,
                    ..default()
                },
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(bx),
                    top: Val::Px(by),
                    width: Val::Px(bw),
                    height: Val::Px(bh),
                    ..default()
                },
            ));
        }

        let occ = cell_occupant_map(&shell.garage.placements, &sp.name, &all_weapons);
        for y in 0..sp.height.min(7) {
            for x in 0..sp.width.min(7) {
                if !cell_usable(sp, x, y) {
                    continue;
                }
                let locked = shell.garage.internal_cell_locked(&spaces, &sp.name, x, y);
                let occupied = occ.contains_key(&(x, y));
                let (bg, border) = if locked {
                    (
                        Color::srgba(0.18, 0.04, 0.04, 0.52),
                        Color::srgba(0.60, 0.22, 0.18, 0.55),
                    )
                } else if occupied {
                    (
                        Color::srgba(0.10, 0.25, 0.12, 0.16),
                        Color::srgba(0.45, 0.90, 0.50, 0.35),
                    )
                } else if bay_accepts {
                    (
                        Color::srgba(0.06, 0.30, 0.16, 0.18),
                        Color::srgba(0.25, 0.95, 0.45, 0.42),
                    )
                } else {
                    (
                        Color::srgba(0.0, 0.0, 0.0, 0.06),
                        Color::srgba(0.35, 0.48, 0.58, 0.22),
                    )
                };
                commands.spawn((
                    ChildOf(parent),
                    ShellAction::GarageClickBayCell(bay_idx, x, y),
                    BackgroundColor(bg),
                    BorderColor::all(border),
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(bx + x as f32 * cell_px),
                        top: Val::Px(by + y as f32 * cell_px),
                        width: Val::Px(cell_px),
                        height: Val::Px(cell_px),
                        border: UiRect::all(Val::Px(1.0)),
                        ..default()
                    },
                ));
            }
        }

        // Mounted weapon sprites over the bay (no ShellAction component so clicks pass through to cells!)
        for pl in &shell.garage.placements {
            if !pl.space_name.eq_ignore_ascii_case(&sp.name) {
                continue;
            }
            let Some(wp) = find_weapon(&all_weapons, &pl.part_id) else {
                continue;
            };
            // The part under the pointer has left its place.
            if shell.dragged_from.is_some_and(|(bay, x, y)| {
                bay == bay_idx
                    && (pl.x..pl.x + wp.width.max(1)).contains(&x)
                    && (pl.y..pl.y + wp.height.max(1)).contains(&y)
            }) {
                continue;
            }
            if let Some(icon) = art.ensure(&wp.sprite_file, vfs, images) {
                commands.spawn((
                    ChildOf(parent),
                    ImageNode {
                        image: icon,
                        color: Color::WHITE,
                        image_mode: NodeImageMode::Stretch,
                        ..default()
                    },
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(bx + pl.x as f32 * cell_px + 1.0),
                        top: Val::Px(by + pl.y as f32 * cell_px + 1.0),
                        width: Val::Px((wp.width as f32 * cell_px - 2.0).max(16.0)),
                        height: Val::Px((wp.height as f32 * cell_px - 2.0).max(16.0)),
                        ..default()
                    },
                ));
            }
        }
    }

    // 6) Right Column: Polaroid (558,32, 220x183), Vehicle Info (`svcwbg02.rim`: 558,215, 218x206),
    //    Cash Box (`svcwbg03.rim`: 558,421, 218x83)
    {
        let snap = art.car_photo(&car.snap_file, vfs, images);
        commands.spawn((
            ChildOf(parent),
            ImageNode {
                image: snap,
                color: Color::WHITE,
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            Node {
                position_type: PositionType::Absolute,
                left: lx(558.0),
                top: lx(32.0),
                width: lx(220.0),
                height: lx(183.0),
                ..default()
            },
        ));
    }

    let info_bg = art.ensure("svcwbg02.rim", vfs, images).unwrap_or_default();
    spawn_panel_art(commands, parent, info_bg, [558.0, 215.0, 218.0, 206.0]);
    let info_box = commands
        .spawn((
            ChildOf(parent),
            Node {
                position_type: PositionType::Absolute,
                left: lx(558.0),
                top: lx(215.0),
                width: lx(218.0),
                height: lx(206.0),
                padding: UiRect {
                    left: Val::Px(12.0),
                    right: Val::Px(44.0),
                    top: Val::Px(14.0),
                    bottom: Val::Px(4.0),
                },
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();

    if let Some(wp) = selected_wp.filter(|_| shell.part_info) {
        spawn_part_info(commands, info_box, wp, 9.5);
        spawn_small_btn(
            commands,
            info_box,
            "Back to car",
            ShellAction::GarageTogglePartInfo,
            C_PHOSPHOR,
            chrome,
        );
    } else if shell.car_info {
        for (text, size, color) in [
            (car.name.clone(), 11.5, C_AMBER),
            (plain_punctuation(car.description.trim()), 9.5, C_PHOSPHOR),
        ] {
            commands.spawn((
                ChildOf(info_box),
                Text::new(text),
                TextFont {
                    font_size: FontSize::Px(size),
                    ..default()
                },
                TextColor(color),
            ));
        }
        spawn_small_btn(
            commands,
            info_box,
            "Back to car",
            ShellAction::GarageToggleCarInfo,
            C_PHOSPHOR,
            chrome,
        );
    } else {
        commands.spawn((
            ChildOf(info_box),
            Text::new(car.name.clone()),
            TextFont {
                font_size: FontSize::Px(13.0),
                ..default()
            },
            TextColor(C_AMBER),
        ));
        commands.spawn((
            ChildOf(info_box),
            Text::new(format!("Class: {}  |  {} HP", car.class, totals.hp)),
            TextFont {
                font_size: FontSize::Px(11.0),
                ..default()
            },
            TextColor(C_RETAIL_GREEN),
        ));
        commands.spawn((
            ChildOf(info_box),
            Text::new(format!(
                "Armor: {} pts. | Wt: {} lb",
                totals.armor / 100,
                totals.weight
            )),
            TextFont {
                font_size: FontSize::Px(10.5),
                ..default()
            },
            TextColor(C_RETAIL_GREEN),
        ));
        commands.spawn((
            ChildOf(info_box),
            Text::new(format!(
                "{} part{} fitted. Drag parts onto the car, or off it.",
                shell.garage.placements.len(),
                if shell.garage.placements.len() == 1 {
                    ""
                } else {
                    "s"
                }
            )),
            TextFont {
                font_size: FontSize::Px(9.8),
                ..default()
            },
            TextColor(C_PHOSPHOR),
        ));
        let desc_trim = car.description.trim();
        if !desc_trim.is_empty() {
            let short_desc = shorten(desc_trim, 62);
            commands.spawn((
                ChildOf(info_box),
                Text::new(short_desc),
                TextFont {
                    font_size: FontSize::Px(9.5),
                    ..default()
                },
                TextColor(C_DIM),
            ));
        }

        if let Some(first_err) = room_violations.first() {
            commands.spawn((
                ChildOf(info_box),
                Text::new(format!("ROOM RULE: {first_err}")),
                TextFont {
                    font_size: FontSize::Px(10.0),
                    ..default()
                },
                TextColor(C_RED),
            ));
        }

        // A trip car keeps its model.
        if !car.variants.is_empty() && shell.trip_garage.is_none() {
            let vrow = commands
                .spawn((
                    ChildOf(info_box),
                    Node {
                        width: Val::Percent(100.0),
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::SpaceBetween,
                        column_gap: Val::Px(4.0),
                        margin: UiRect::top(Val::Px(3.0)),
                        ..default()
                    },
                ))
                .id();
            spawn_small_btn(
                commands,
                vrow,
                "<",
                ShellAction::GarageCycleVariant(-1),
                C_PHOSPHOR,
                chrome,
            );
            spawn_text_field(
                commands,
                vrow,
                &format!(
                    "{}/{}",
                    shell.garage.variant_idx + 1,
                    shell.variant_count(&car)
                ),
                &shell.garage.variant_name,
                TextFieldId::CarName,
                shell.focused_field == Some(TextFieldId::CarName),
            );
            spawn_small_btn(
                commands,
                vrow,
                ">",
                ShellAction::GarageCycleVariant(1),
                C_PHOSPHOR,
                chrome,
            );
        }

        if let Some(wp) = selected_wp {
            commands.spawn((
                ChildOf(info_box),
                BackgroundColor(Color::srgba(0.02, 0.06, 0.04, 0.85)),
                BorderColor::all(C_CRT_BORDER),
                Node {
                    width: Val::Percent(100.0),
                    margin: UiRect::top(Val::Auto),
                    padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(1.5),
                    ..default()
                },
                children![
                    (
                        Text::new(wp.name.clone()),
                        TextFont {
                            font_size: FontSize::Px(10.5),
                            ..default()
                        },
                        TextColor(C_AMBER),
                    ),
                    (
                        Text::new(selected_part_facts(wp)),
                        TextFont {
                            font_size: FontSize::Px(9.8),
                            ..default()
                        },
                        TextColor(C_RETAIL_GREEN),
                    ),
                ],
            ));
        }
        let about = commands
            .spawn((
                ChildOf(info_box),
                Node {
                    width: Val::Percent(100.0),
                    column_gap: Val::Px(4.0),
                    ..default()
                },
            ))
            .id();
        let about_car = !desc_trim.is_empty();
        for (label, action, _) in [
            ("About car", ShellAction::GarageToggleCarInfo, about_car),
            (
                "About part",
                ShellAction::GarageTogglePartInfo,
                selected_wp.is_some(),
            ),
        ]
        .into_iter()
        .filter(|b| b.2)
        {
            spawn_small_btn(commands, about, label, action, C_MINT, chrome);
        }
        if shell.trip_garage.is_none() && shell.chosen_own_car(&car).is_some() {
            let delete = ShellAction::GarageDeleteOwn;
            spawn_small_btn(commands, about, "Delete", delete, C_RED, chrome);
        }
    }

    let cash_bg = art.ensure("svcwbg03.rim", vfs, images).unwrap_or_default();
    spawn_panel_art(commands, parent, cash_bg, [558.0, 421.0, 218.0, 83.0]);
    let cash_box = commands
        .spawn((
            ChildOf(parent),
            Node {
                position_type: PositionType::Absolute,
                left: lx(558.0),
                top: lx(421.0),
                width: lx(218.0),
                height: lx(83.0),
                padding: UiRect {
                    left: Val::Px(12.0),
                    right: Val::Px(44.0),
                    top: Val::Px(8.0),
                    bottom: Val::Px(36.0),
                },
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            },
        ))
        .id();
    let parts_cost = totals.cost.saturating_sub(car.cost);
    let rows = match shell.trip_balance(catalog) {
        // The cash box of the original (shell 0x1001377a).
        Some(left) => {
            let had = if shell.has_credit() {
                left
            } else {
                i64::from(shell.trip_cash)
            };
            [
                ("PREVIOUS BALANCE:", dollars(had)),
                ("COST OF CHANGES:", dollars(had - left)),
                ("NEW BALANCE:", dollars(left)),
            ]
        }
        None => [
            ("CHASSIS BASE:", format!("${}", car.cost)),
            ("PARTS & UPG:", format!("${parts_cost}")),
            ("CAR AND PARTS:", format!("${}", totals.cost)),
        ],
    };
    for (lbl, val) in rows {
        let row = commands
            .spawn((
                ChildOf(cash_box),
                Node {
                    width: Val::Percent(100.0),
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(row),
            Text::new(lbl),
            TextFont {
                font_size: FontSize::Px(10.5),
                ..default()
            },
            TextColor(C_RETAIL_LABEL),
        ));
        commands.spawn((
            ChildOf(row),
            Text::new(val),
            TextFont {
                font_size: FontSize::Px(11.0),
                ..default()
            },
            TextColor(C_RETAIL_GREEN),
        ));
    }
}

fn dollars(amount: i64) -> String {
    let sign = if amount < 0 { "-" } else { "" };
    format!("{sign}${}", amount.abs())
}

#[allow(clippy::too_many_arguments)]
fn render_chassis_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    art: &mut ShellArtCache,
    vfs: &dyn i82_vfs::VfsProvider,
    images: &mut Assets<Image>,
    chrome: &ShellChromeSprites,
) {
    let car = shell.current_vehicle(catalog);
    let top_row = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: Val::Px(10.0),
                row_gap: Val::Px(4.0),
                flex_wrap: FlexWrap::Wrap,
                ..default()
            },
        ))
        .id();

    let classes = ["All", "Small", "Medium", "Large", "Other", "Lost"];
    let tabs = commands
        .spawn((
            ChildOf(top_row),
            Node {
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(5.0),
                ..default()
            },
        ))
        .id();
    for (i, c) in classes.iter().enumerate() {
        if *c == "Lost" && !shell.lost_features {
            continue;
        }
        spawn_small_btn(
            commands,
            tabs,
            c,
            ShellAction::ChassisSetClassFilter(i),
            if shell.garage.chassis_class_filter == i {
                C_AMBER
            } else {
                C_PHOSPHOR
            },
            chrome,
        );
    }
    commands.spawn((
        ChildOf(top_row),
        Text::new(format!(
            "Selected: {}  (${} | {} HP)",
            car.name, car.cost, car.engine_power as u32
        )),
        TextFont {
            font_size: FontSize::Px(11.5),
            ..default()
        },
        TextColor(C_RETAIL_GREEN),
    ));

    let vehicles = shell.available_vehicles(catalog);
    let wanted = classes
        .get(shell.garage.chassis_class_filter)
        .copied()
        .unwrap_or("All");
    let matching: Vec<&i82_sim::catalog::VehicleCatalogEntry> = vehicles
        .iter()
        .filter(|v| wanted == "All" || v.class.eq_ignore_ascii_case(wanted))
        .collect();
    let per_page = 10usize;
    let total_pages = matching.len().div_ceil(per_page).max(1);
    let page = shell.garage.chassis_page.min(total_pages - 1);
    let grid = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                display: Display::Grid,
                grid_template_columns: vec![GridTrack::flex(1.0), GridTrack::flex(1.0)],
                row_gap: Val::Px(6.0),
                column_gap: Val::Px(8.0),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();
    for v in matching.iter().skip(page * per_page).take(per_page) {
        let is_active = v.vdf.eq_ignore_ascii_case(&shell.garage.vehicle_vdf);
        let normal_bg = if is_active {
            Color::srgba(0.05, 0.20, 0.10, 0.94)
        } else {
            Color::srgba(0.045, 0.085, 0.13, 0.94)
        };
        let hover_bg = Color::srgba(0.09, 0.17, 0.24, 0.98);
        let normal_bd = if is_active {
            C_RETAIL_GREEN
        } else {
            Color::srgba(0.22, 0.38, 0.52, 0.72)
        };
        let card = commands
            .spawn((
                ChildOf(grid),
                ShellAction::ChassisSelectVehicle(v.vdf.clone()),
                ShellHoverBg {
                    normal: normal_bg,
                    hover: hover_bg,
                    border_normal: normal_bd,
                    border_hover: C_AMBER,
                },
                BackgroundColor(normal_bg),
                BorderColor::all(normal_bd),
                Node {
                    width: Val::Percent(100.0),
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    border: UiRect::all(Val::Px(if is_active { 1.5 } else { 1.0 })),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(8.0),
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id();
        {
            let icon = art.car_photo(&v.snap_file, vfs, images);
            commands.spawn((
                ChildOf(card),
                ImageNode {
                    image: icon,
                    color: Color::WHITE,
                    image_mode: NodeImageMode::Stretch,
                    ..default()
                },
                Node {
                    width: Val::Px(56.0),
                    height: Val::Px(46.0),
                    flex_shrink: 0.0,
                    ..default()
                },
            ));
        }
        let info = commands
            .spawn((
                ChildOf(card),
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(2.0),
                    flex_grow: 1.0,
                    min_width: Val::Px(0.0),
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(info),
            Text::new(v.name.clone()),
            TextFont {
                font_size: FontSize::Px(12.0),
                ..default()
            },
            TextColor(if is_active {
                C_RETAIL_GREEN
            } else {
                C_PHOSPHOR
            }),
        ));
        commands.spawn((
            ChildOf(info),
            Text::new(format!(
                "{}  |  {} HP  |  ${}",
                v.class, v.engine_power as u32, v.cost
            )),
            TextFont {
                font_size: FontSize::Px(10.0),
                ..default()
            },
            TextColor(C_AMBER),
        ));
        if is_active {
            commands.spawn((
                ChildOf(info),
                Text::new("ACTIVE"),
                TextFont {
                    font_size: FontSize::Px(9.5),
                    ..default()
                },
                TextColor(C_RETAIL_GREEN),
            ));
        }
    }
    if total_pages > 1 {
        let pager = commands
            .spawn((
                ChildOf(parent),
                Node {
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(6.0),
                    ..default()
                },
            ))
            .id();
        spawn_small_btn(
            commands,
            pager,
            "< Prev",
            ShellAction::ChassisPage(-1),
            C_PHOSPHOR,
            chrome,
        );
        spawn_small_btn(
            commands,
            pager,
            &format!("Page {}/{total_pages} >", page + 1),
            ShellAction::ChassisPage(1),
            C_PHOSPHOR,
            chrome,
        );
    }
}

/// Cuts at a word, and says so.
fn shorten(text: &str, max: usize) -> String {
    let text = &plain_punctuation(text);
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    let end = cut.rfind(' ').unwrap_or(cut.len());
    format!("{}...", cut[..end].trim_end())
}

/// The menu font has no curly quotes, long dashes or ellipsis, and draws a box for them.
fn plain_punctuation(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{2018}' | '\u{2019}' => "'".to_string(),
            '\u{201C}' | '\u{201D}' => "\"".to_string(),
            '\u{2013}' | '\u{2014}' => "-".to_string(),
            '\u{2026}' => "...".to_string(),
            _ => c.to_string(),
        })
        .collect()
}

/// The original's Component Box: maker, weight, price and the written description.
fn spawn_part_info(
    commands: &mut Commands,
    parent: Entity,
    part: &i82_sim::catalog::WeaponCatalogEntry,
    size: f32,
) {
    let maker = part.manuf.trim();
    let mut facts = format!("${}  |  {} lb", part.cost, part.weight);
    if part.ammo > 0 {
        facts += &format!("  |  {} rounds", part.ammo);
    }
    for (text, font_size, color) in [
        (part.name.clone(), size + 2., C_AMBER),
        (maker.to_string(), size, C_PHOSPHOR),
        (facts, size, C_RETAIL_GREEN),
        (plain_punctuation(part.description.trim()), size, C_PHOSPHOR),
    ] {
        if text.is_empty() {
            continue;
        }
        commands.spawn((
            ChildOf(parent),
            Text::new(text),
            TextFont {
                font_size: FontSize::Px(font_size),
                ..default()
            },
            TextColor(color),
        ));
    }
}

/// Own pictures go by their file name, the ones of the game by number.
fn paint_label(i: usize, (paint, source): (&str, &str)) -> String {
    if source == "PAINT FOLDER" {
        paint.to_string()
    } else {
        format!("Paint {}", i + 1)
    }
}

#[allow(clippy::too_many_arguments)]
fn render_repaint_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    art: &mut ShellArtCache,
    vfs: &dyn i82_vfs::VfsProvider,
    images: &mut Assets<Image>,
    upright: bool,
    chrome: &ShellChromeSprites,
) {
    let car = shell.current_vehicle(catalog);
    let active_paint = shell
        .garage
        .paint
        .as_deref()
        .unwrap_or("Stock Factory Paint");
    // Most files of the disc's paint folder are copies of the stock paints.
    let mut seen = std::collections::HashMap::new();
    let entries: Vec<(&str, &str)> = car
        .paints
        .iter()
        .map(|p| (p.as_str(), "STOCK"))
        .chain(
            car.custom_paints
                .iter()
                .map(|p| (p.as_str(), "PAINT FOLDER")),
        )
        .chain(
            catalog
                .own_paints
                .iter()
                .filter(|p| p.get(..3) == car.vdf.get(..3) && !car.custom_paints.contains(p))
                .map(|p| (p.as_str(), "PAINT FOLDER")),
        )
        .filter(|(paint, _)| {
            art.ensure_paint(paint, vfs, images);
            art.pixels(paint)
                .is_none_or(|pixels| *seen.entry(pixels).or_insert(*paint) == *paint)
        })
        .collect();
    let active = entries
        .iter()
        .position(|(paint, _)| *paint == active_paint)
        .map_or(active_paint.to_string(), |i| paint_label(i, entries[i]));
    let bar = commands
        .spawn((
            ChildOf(parent),
            BackgroundColor(Color::srgba(0.04, 0.075, 0.11, 0.92)),
            BorderColor::all(C_CRT_BORDER),
            Node {
                width: Val::Percent(100.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                flex_wrap: FlexWrap::Wrap,
                ..default()
            },
            children![
                (
                    Text::new(format!(
                        "{}  -  {} paint{}",
                        car.name,
                        entries.len(),
                        if entries.len() == 1 { "" } else { "s" }
                    )),
                    TextFont {
                        font_size: FontSize::Px(12.0),
                        ..default()
                    },
                    TextColor(C_AMBER),
                ),
                (
                    Text::new(format!("Active: {active}")),
                    TextFont {
                        font_size: FontSize::Px(11.5),
                        ..default()
                    },
                    TextColor(C_RETAIL_GREEN),
                ),
            ],
        ))
        .id();
    let keys = commands
        .spawn((
            ChildOf(bar),
            Node {
                column_gap: Val::Px(8.0),
                ..default()
            },
        ))
        .id();
    // A car without paints has nothing to start from.
    let unpainted = entries.is_empty();
    if !unpainted {
        spawn_small_btn(
            commands,
            keys,
            "SAVE .TGA",
            ShellAction::RepaintExport,
            C_PHOSPHOR,
            chrome,
        );
    }
    spawn_small_btn(
        commands,
        keys,
        "IMPORT PAINT",
        ShellAction::RepaintImport,
        C_MINT,
        chrome,
    );
    let grid = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                display: Display::Grid,
                grid_template_columns: vec![GridTrack::flex(1.0); if upright { 2 } else { 3 }],
                row_gap: Val::Px(8.0),
                column_gap: Val::Px(10.0),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();
    for (i, (paint, kind)) in entries.into_iter().enumerate() {
        let is_active = shell.garage.paint.as_deref() == Some(paint);
        let normal_bg = if is_active {
            Color::srgba(0.05, 0.20, 0.10, 0.94)
        } else {
            Color::srgba(0.045, 0.085, 0.13, 0.94)
        };
        let hover_bg = Color::srgba(0.09, 0.17, 0.24, 0.98);
        let normal_bd = if is_active {
            C_RETAIL_GREEN
        } else {
            Color::srgba(0.22, 0.38, 0.52, 0.72)
        };
        let card = commands
            .spawn((
                ChildOf(grid),
                ShellAction::RepaintSelect(paint.to_string()),
                ShellHoverBg {
                    normal: normal_bg,
                    hover: hover_bg,
                    border_normal: normal_bd,
                    border_hover: C_AMBER,
                },
                BackgroundColor(normal_bg),
                BorderColor::all(normal_bd),
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(if upright { 148.0 } else { 110.0 }),
                    padding: UiRect::all(Val::Px(8.0)),
                    border: UiRect::all(Val::Px(if is_active { 1.5 } else { 1.0 })),
                    flex_direction: if upright {
                        FlexDirection::Column
                    } else {
                        FlexDirection::Row
                    },
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(10.0),
                    row_gap: Val::Px(4.0),
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id();
        if let Some(tex) = art.ensure_paint(paint, vfs, images) {
            commands.spawn((
                ChildOf(card),
                ImageNode {
                    image: tex,
                    color: Color::WHITE,
                    image_mode: NodeImageMode::Stretch,
                    ..default()
                },
                Node {
                    width: Val::Px(92.0),
                    height: Val::Px(92.0),
                    flex_shrink: 0.0,
                    ..default()
                },
            ));
        }
        let meta = commands
            .spawn((
                ChildOf(card),
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(4.0),
                    flex_grow: 1.0,
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(meta),
            Text::new(paint_label(i, (paint, kind))),
            TextFont {
                font_size: FontSize::Px(12.0),
                ..default()
            },
            TextColor(if is_active {
                C_RETAIL_GREEN
            } else {
                C_PHOSPHOR
            }),
        ));
        commands.spawn((
            ChildOf(meta),
            Text::new(if is_active {
                format!("{kind}  |  ACTIVE")
            } else {
                format!("{kind} LIVERY")
            }),
            TextFont {
                font_size: FontSize::Px(10.0),
                ..default()
            },
            TextColor(if is_active { C_RETAIL_GREEN } else { C_AMBER }),
        ));
    }
    // The original's four steps, in the words of this paint shop.
    let help = commands
        .spawn((
            ChildOf(parent),
            BackgroundColor(Color::srgba(0.045, 0.085, 0.13, 0.94)),
            BorderColor::all(C_CRT_BORDER),
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(5.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
        ))
        .id();
    for (i, line) in PAINT_HELP.into_iter().enumerate() {
        let line = if unpainted && i == 1 {
            "1. The disc holds no paint for this vehicle: start with an empty picture."
        } else {
            line
        };
        commands.spawn((
            ChildOf(help),
            Text::new(line),
            TextFont {
                font_size: FontSize::Px(if i == 0 { 12.0 } else { 11.0 }),
                ..default()
            },
            TextColor(if i == 0 { C_AMBER } else { C_PHOSPHOR }),
        ));
    }
}

const PAINT_HELP: [&str; 5] = [
    "HOW TO MAKE YOUR OWN PAINT JOB",
    "1. Pick the paint to start from and press SAVE .TGA.",
    "2. Change the picture in any paint program: a team logo, other colors, whatever you like. Keep it 256 by 256 pixels. White parts of its alpha channel shine, dark parts do not.",
    "3. Save it as a .tga or .bmp file.",
    "4. Press IMPORT PAINT and choose your file. In multiplayer the other players see it too.",
];

/// Menu pictures on the disc that no screen of the game shows.
pub const LOST_ART: [(&str, &str); 38] = [
    ("svcpcr01.rim", "A garage snapshot of a dark car"),
    ("wonplten.rim", "Plate for WON.net, the online service"),
    ("wonpltde.rim", "The same plate in German"),
    ("wonpltfr.rim", "The same plate in French"),
    ("smpgrsbg.rim", "Multiplayer: room list"),
    ("smphngbg.rim", "Multiplayer: hosting a game"),
    ("smpjngbg.rim", "Multiplayer: joining a game"),
    ("smpsgsbg.rim", "Multiplayer: game list with three switches"),
    ("smpchssbg.rim", "Multiplayer: cars with their drivers"),
    ("smplstbg.rim", "Multiplayer: lobby"),
    ("siaaibg3.rim", "Instant Action: opponent editor"),
    ("siaaipwn.rim", "Instant Action: opponent list"),
    ("siawbggs.rim", "Instant Action: opponent details"),
    ("sokeysbg.rim", "Options: keys"),
    ("sopgrwn1.rim", "Options: graphics, with a preview"),
    ("sgvcrp02.rim", "Garage: paint shop"),
    ("logo2.rim", "A plain 2, standing in for a badge"),
    ("logo3.rim", "And a plain 3"),
    ("cftint03.rim", "Garage: three places inside a car"),
    ("cftint04.rim", "Garage: four places inside a car"),
    ("smpsvlst.rim", "Multiplayer: table for the server list"),
    ("ssl5bx13.rim", "Multiplayer: list of lobbies"),
    ("genbdy_5.tga", "A buzzsaw weapon that was cut"),
    ("t14trench.bmp", "Wall of a trench at Area 49"),
    ("lvzaslot.bmp", "Parking lot in Las Vegas"),
    ("tas_asjh.bmp", "Road with a single line"),
    ("lazasrw5.bmp", "Runway between cracked dirt"),
    (
        "s_sctfb0.tga",
        "Sign for the blue base in Capture the Trout",
    ),
    ("s_sctfr0.tga", "Sign for the red base"),
    ("s_sctfb1.bmp", "The blue base is a quarter mile ahead"),
    ("s_st0620.bmp", "Combat zone, stay in your car"),
    ("s_st0612.bmp", "Exit to a tunnel at Zion"),
    ("s_st0608.bmp", "Way to the Bad Lands"),
    ("s_st0106.bmp", "Las Vegas Railway"),
    ("s_sewsn7.bmp", "Way to Tamville, in the sewers"),
    ("cifiarel.bmp", "An early paint for the Fiarello"),
    ("sky.bmp", "An early sky"),
    ("horizon.tga", "An early horizon"),
];

fn render_lost_art(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    art: &mut ShellArtCache,
    vfs: &dyn i82_vfs::VfsProvider,
    images: &mut Assets<Image>,
    chrome: &ShellChromeSprites,
) {
    let page = shell.lost_art_page % LOST_ART.len();
    let (file, caption) = LOST_ART[page];
    let panel = commands
        .spawn((
            ChildOf(parent),
            BackgroundColor(C_CRT_BG),
            BorderColor::all(C_CRT_BORDER),
            Node {
                width: Val::Percent(100.0),
                flex_shrink: 0.0,
                padding: UiRect::all(Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(5.0),
                ..default()
            },
        ))
        .id();
    let mut line = |text: String, color: Color| {
        commands.spawn((
            ChildOf(panel),
            Text::new(text),
            TextFont {
                font_size: FontSize::Px(11.0),
                ..default()
            },
            TextColor(color),
        ));
    };
    line(
        format!("MENU ART NOBODY SAW ({}/{})", page + 1, LOST_ART.len()),
        C_AMBER,
    );
    line(format!("{caption}  ({file})"), C_PHOSPHOR);
    let pager = commands
        .spawn((
            ChildOf(panel),
            Node {
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .id();
    for (label, step) in [("< Prev", -1), ("Next >", 1)] {
        spawn_small_btn(
            commands,
            pager,
            label,
            ShellAction::LostArtPage(step),
            C_PHOSPHOR,
            chrome,
        );
    }
    // Always as high as the tallest picture, so the buttons stay under the pointer.
    let frame = commands
        .spawn((
            ChildOf(panel),
            Node {
                height: Val::Px(260.0),
                // On a lying phone the buttons and the picture fit together.
                max_height: Val::Vh(36.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    if let Some(picture) = art.ensure(file, vfs, images) {
        commands.spawn((
            ChildOf(frame),
            ImageNode::new(picture),
            Node {
                max_width: Val::Percent(100.0),
                max_height: Val::Percent(100.0),
                ..default()
            },
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn render_lost_features_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    art: &mut ShellArtCache,
    vfs: &dyn i82_vfs::VfsProvider,
    images: &mut Assets<Image>,
    chrome: &ShellChromeSprites,
) {
    spawn_push_btn(
        commands,
        parent,
        "Lost Features Mod (Cut Bikes / UFO / Heli / Robot / m07a / Low Gravity / Land Mines / Cut Weapons / Cut Audio / Base Signs / Old Loading Screen / Binoculars / Save Here (F6, F8) / Slow Motion / View Other Cars / Free Eye Camera (F10) / Chase Distance / 3D Explosions / Desert Plants / Punch on Foot / Uncut Meeting at the Base)",
        if shell.lost_features { "ON" } else { "OFF" },
        ShellAction::LostToggleMaster,
        chrome,
    );
    spawn_push_btn(
        commands,
        parent,
        "Bot Thoughts (the developers' bot states, shown next to each name)",
        on_off(shell.bot_thoughts),
        ShellAction::LostToggleThoughts,
        chrome,
    );
    spawn_push_btn(
        commands,
        parent,
        "Night Shine (an unused 1999 reflection of stars and neon on car paint, for Classic graphics with Car Shine at night)",
        on_off(shell.night_shine),
        ShellAction::LostToggleNightShine,
        chrome,
    );
    spawn_push_btn(
        commands,
        parent,
        "Credit Line (the developers' secret: endless trip money, every part for sale)",
        on_off(shell.has_credit()),
        ShellAction::LostToggleCredit,
        chrome,
    );
    if !catalog.garage.lost_texts.is_empty() {
        commands.spawn((
            ChildOf(parent),
            Text::new(format!(
                "WORDS NOBODY WAS EVER SHOWN\n{}",
                catalog
                    .garage
                    .lost_texts
                    .iter()
                    // Plain words only with the uncensored voices.
                    .map(|t| if shell.profanity_vo {
                        t.clone()
                    } else {
                        t.replace(" ass", " a**")
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            )),
            TextFont {
                font_size: FontSize::Px(10.5),
                ..default()
            },
            TextColor(C_PHOSPHOR),
        ));
    }
    let split = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(10.0),
                ..default()
            },
        ))
        .id();
    let left = commands
        .spawn((
            ChildOf(split),
            BackgroundColor(C_CRT_BG),
            BorderColor::all(C_CRT_BORDER),
            Node {
                width: Val::Percent(50.0),
                padding: UiRect::all(Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(5.0),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(left),
        Text::new("MISSION-ONLY VEHICLES & UNPLACED MODELS"),
        TextFont {
            font_size: FontSize::Px(11.5),
            ..default()
        },
        TextColor(C_AMBER),
    ));
    for &(vdf, name, blurb) in LOST_VEHICLES {
        let normal_bg = Color::srgba(0.045, 0.085, 0.13, 0.94);
        let hover_bg = Color::srgba(0.09, 0.17, 0.24, 0.98);
        let normal_bd = Color::srgba(0.22, 0.38, 0.52, 0.72);
        let card = commands
            .spawn((
                ChildOf(left),
                ShellAction::LostLaunchVehicle(vdf),
                ShellHoverBg {
                    normal: normal_bg,
                    hover: hover_bg,
                    border_normal: normal_bd,
                    border_hover: C_AMBER,
                },
                BackgroundColor(normal_bg),
                BorderColor::all(normal_bd),
                Node {
                    width: Val::Percent(100.0),
                    padding: UiRect::axes(Val::Px(9.0), Val::Px(5.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(8.0),
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id();
        let meta = commands
            .spawn((
                ChildOf(card),
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(1.5),
                    flex_grow: 1.0,
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(meta),
            Text::new(name),
            TextFont {
                font_size: FontSize::Px(11.5),
                ..default()
            },
            TextColor(C_PHOSPHOR),
        ));
        commands.spawn((
            ChildOf(meta),
            Text::new(blurb),
            TextFont {
                font_size: FontSize::Px(9.2),
                ..default()
            },
            TextColor(C_DIM),
        ));
        commands.spawn((
            ChildOf(card),
            BackgroundColor(Color::srgba(0.05, 0.22, 0.10, 0.92)),
            BorderColor::all(C_RETAIL_GREEN),
            Node {
                padding: UiRect::axes(Val::Px(7.0), Val::Px(3.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_shrink: 0.0,
                ..default()
            },
            children![(
                Text::new("DRIVE"),
                TextFont {
                    font_size: FontSize::Px(9.5),
                    ..default()
                },
                TextColor(C_RETAIL_GREEN),
            )],
        ));
    }
    spawn_push_btn(
        commands,
        left,
        &format!(
            "Launch m07a.mrm Orphan Vault ({} Models)",
            crate::LOST_MUSEUM_LAYOUT.len()
        ),
        "DRIVE",
        ShellAction::LostLaunchOrphanVault,
        chrome,
    );

    let right = commands
        .spawn((
            ChildOf(split),
            BackgroundColor(C_CRT_BG),
            BorderColor::all(C_CRT_BORDER),
            Node {
                width: Val::Percent(50.0),
                padding: UiRect::all(Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                ..default()
            },
        ))
        .id();
    let per_page = LOST_AUDIO_PER_PAGE;
    let total = catalog.lost_audio_clips.len();
    let total_pages = total.div_ceil(per_page).max(1);
    let page = shell.lost_audio_page.min(total_pages - 1);
    commands.spawn((
        ChildOf(right),
        Text::new(format!(
            "LOST AUDIO, UNUSED FIRST ({total} CLIPS - PAGE {}/{total_pages})",
            page + 1
        )),
        TextFont {
            font_size: FontSize::Px(11.0),
            ..default()
        },
        TextColor(C_MINT),
    ));
    for clip in catalog
        .lost_audio_clips
        .iter()
        .skip(page * per_page)
        .take(per_page)
    {
        spawn_push_btn(
            commands,
            right,
            clip,
            "PLAY",
            ShellAction::LostPlayAudioClip(clip.clone()),
            chrome,
        );
    }
    let pager = commands
        .spawn((
            ChildOf(right),
            Node {
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(6.0),
                margin: UiRect::top(Val::Auto),
                ..default()
            },
        ))
        .id();
    spawn_small_btn(
        commands,
        pager,
        "< Prev",
        ShellAction::LostAudioPage(-1),
        C_PHOSPHOR,
        chrome,
    );
    spawn_small_btn(
        commands,
        pager,
        "Next >",
        ShellAction::LostAudioPage(1),
        C_PHOSPHOR,
        chrome,
    );
    render_lost_art(commands, parent, shell, art, vfs, images, chrome);
}

/// The Options tab that lists the music tracks.
pub const SOUNDTRACK_TAB: u8 = 4;

/// Titles from the soundtrack album, for tracks 2 to 11; the disc names none of them.
const TRACK_TITLES: [&str; 10] = [
    "Faster And Faster (Devo)",
    "Beach Blast",
    "Cars On Fire",
    "Mystery",
    "Kaboom",
    "Love Theme",
    "New Wave Goodbye",
    "Shake It",
    "Ska Pretender",
    "Party Time",
];

#[allow(clippy::too_many_arguments)]
fn render_options_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    render_cfg: &I82RenderConfig,
    hud_opts: Option<&HudDisplayOptions>,
    mirror: Option<&RearViewMirrorEnabled>,
    lens_flare: Option<&LensFlareOverlayState>,
    audio_bank: Option<&I82AudioBank>,
    chrome: &ShellChromeSprites,
) {
    let tabs = commands
        .spawn((
            ChildOf(parent),
            Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                flex_shrink: 0.0,
                column_gap: Val::Px(6.0),
                row_gap: Val::Px(4.0),
                ..default()
            },
        ))
        .id();
    for (idx, lbl) in [
        (0u8, "Graphics"),
        (1, "Audio & HUD"),
        (2, "Keys"),
        (3, "Controller"),
        (SOUNDTRACK_TAB, "Soundtrack"),
    ] {
        spawn_small_btn(
            commands,
            tabs,
            lbl,
            ShellAction::OptionsSetTab(idx),
            if shell.options_tab == idx {
                C_AMBER
            } else {
                C_PHOSPHOR
            },
            chrome,
        );
    }

    let body = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(5.0),
                ..default()
            },
        ))
        .id();

    match shell.options_tab {
        0 => {
            spawn_push_btn(
                commands,
                body,
                "Graphics Preset (Click to Cycle)",
                GraphicsPreset::from_config(render_cfg).label(),
                ShellAction::OptionsCyclePreset,
                chrome,
            );
            let grid = commands
                .spawn((
                    ChildOf(body),
                    Node {
                        width: Val::Percent(100.0),
                        display: Display::Grid,
                        grid_template_columns: vec![GridTrack::flex(1.0), GridTrack::flex(1.0)],
                        row_gap: Val::Px(4.0),
                        column_gap: Val::Px(8.0),
                        ..default()
                    },
                ))
                .id();
            spawn_push_btn(
                commands,
                grid,
                "Authentic 1999 Fog",
                on_off(render_cfg.authentic_1999_fog),
                ShellAction::OptionsToggleFog,
                chrome,
            );
            spawn_push_btn(
                commands,
                grid,
                "Longer View Distance",
                if render_cfg.authentic_1999_fog {
                    "1999 fog on"
                } else {
                    on_off(render_cfg.long_view)
                },
                ShellAction::OptionsToggleLongView,
                chrome,
            );
            spawn_push_btn(
                commands,
                grid,
                "Vehicle Shine",
                on_off(render_cfg.car_shine),
                ShellAction::OptionsToggleCarShine,
                chrome,
            );
            spawn_push_btn(
                commands,
                grid,
                "Water Reflections",
                on_off(render_cfg.water_reflections),
                ShellAction::OptionsToggleWaterReflections,
                chrome,
            );
            spawn_push_btn(
                commands,
                grid,
                "Sun & Headlight Flares",
                on_off(lens_flare.is_none_or(|l| l.enabled)),
                ShellAction::OptionsToggleLensFlares,
                chrome,
            );
            let part_lbl = match (shell.particle_detail * 100.0).round() as u32 {
                0..=35 => "25% (Low)",
                36..=75 => "50% (Med)",
                _ => "100% (Full)",
            };
            spawn_push_btn(
                commands,
                grid,
                "Particle Detail",
                part_lbl,
                ShellAction::OptionsCycleParticleDetail,
                chrome,
            );
            let rbits = render_cfg.realism.bits();
            for (bit, name) in [
                (1u32 << 0, "Surface Maps"),
                (1u32 << 1, "Parallax Micro-Relief"),
                (1u32 << 2, "Metallic Paint Flake"),
                (1u32 << 3, "Wet-Road Specular"),
                (1u32 << 4, "Aerial Haze"),
                (1u32 << 5, "Dynamic Lights"),
                (1u32 << 6, "Filmic Color Grade"),
                (1u32 << 7, "Neon Lighting (Night)"),
                (1u32 << 8, "Wet Streets (Always)"),
                (1u32 << 9, "Temporal Anti-Aliasing"),
                (1u32 << 10, "Realistic Sky & Light"),
                (1u32 << 11, "Fine Ground Detail"),
                (1u32 << 12, "Grass, Shrubs & Stones"),
                (1u32 << 20, "Detailed Cars"),
                (1u32 << 21, "Detailed Buildings"),
                (1u32 << 22, "Detailed People"),
            ] {
                let desktop_only =
                    cfg!(target_arch = "wasm32") && bit & RealismOptions::DESKTOP_ONLY != 0;
                let waits = (10..=12).any(|i| bit == 1 << i) && !render_cfg.enhanced_lighting;
                spawn_push_btn(
                    commands,
                    grid,
                    name,
                    if desktop_only {
                        "Desktop\nonly"
                    } else if waits {
                        "Needs\nEnhanced"
                    } else {
                        on_off((rbits & bit) != 0)
                    },
                    ShellAction::OptionsToggleRealism(bit),
                    chrome,
                );
            }
        }
        SOUNDTRACK_TAB => {
            let hint = audio_bank.and_then(|b| {
                if b.muted {
                    Some("The sound is off. Switch Master Audio on under Audio & HUD.")
                } else {
                    (b.music_volume < 0.005).then_some("The music is at 0%. Turn it up below.")
                }
            });
            commands.spawn((
                ChildOf(body),
                Text::new(hint.unwrap_or(
                    "Plays while you are in the menus. In the game you hear the level's own music.",
                )),
                TextFont {
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(if hint.is_some() { C_AMBER } else { C_DIM }),
            ));
            let mus_pct = (audio_bank.map_or(0.30, |b| b.music_volume) * 100.0).round() as u32;
            spawn_volume_row(
                commands,
                body,
                "MUSIC VOLUME",
                mus_pct,
                ShellAction::OptionsCycleMusicVol(-10),
                ShellAction::OptionsCycleMusicVol(10),
                chrome,
            );
            let grid = commands
                .spawn((
                    ChildOf(body),
                    Node {
                        width: Val::Percent(100.0),
                        display: Display::Grid,
                        grid_template_columns: vec![GridTrack::flex(1.0), GridTrack::flex(1.0)],
                        row_gap: Val::Px(6.0),
                        column_gap: Val::Px(8.0),
                        ..default()
                    },
                ))
                .id();
            for track in 2..=11 {
                let playing = shell.soundtrack == Some(track);
                spawn_push_btn(
                    commands,
                    grid,
                    &format!("{track:02} {}", TRACK_TITLES[track as usize - 2]),
                    if playing { "STOP" } else { "PLAY" },
                    ShellAction::SoundtrackPlay(track),
                    chrome,
                );
            }
        }
        1 => {
            let sfx_pct = (audio_bank.map_or(0.65, |b| b.sfx_volume) * 100.0).round() as u32;
            let mus_pct = (audio_bank.map_or(0.30, |b| b.music_volume) * 100.0).round() as u32;
            spawn_push_btn(
                commands,
                body,
                "Master Audio [U]",
                if audio_bank.is_some_and(|b| b.muted) {
                    "MUTED"
                } else {
                    "ON"
                },
                ShellAction::OptionsToggleMute,
                chrome,
            );
            spawn_volume_row(
                commands,
                body,
                "SFX & ENGINE VOLUME",
                sfx_pct,
                ShellAction::OptionsCycleSfxVol(-10),
                ShellAction::OptionsCycleSfxVol(10),
                chrome,
            );
            let speech = audio_bank.map_or(0.65, |b| b.speech_volume);
            spawn_volume_row(
                commands,
                body,
                "SPEECH VOLUME",
                (speech * 100.0).round() as u32,
                ShellAction::OptionsCycleSpeechVol(-10),
                ShellAction::OptionsCycleSpeechVol(10),
                chrome,
            );
            spawn_volume_row(
                commands,
                body,
                "MUSIC VOLUME",
                mus_pct,
                ShellAction::OptionsCycleMusicVol(-10),
                ShellAction::OptionsCycleMusicVol(10),
                chrome,
            );
            spawn_cycle_row(
                commands,
                body,
                "TRIP DIFFICULTY",
                ["Low", "Medium", "High"][usize::from(shell.trip_skill.min(2))],
                ShellAction::OptionsCycleTripSkill(-1),
                ShellAction::OptionsCycleTripSkill(1),
                chrome,
            );
            spawn_push_btn(
                commands,
                body,
                "Rear-View Mirror [N]",
                on_off(mirror.is_some_and(|m| m.0)),
                ShellAction::OptionsToggleMirror,
                chrome,
            );
            spawn_push_btn(
                commands,
                body,
                "HUD Helper Overlays",
                on_off(hud_opts.is_some_and(|h| h.show_helper_banners)),
                ShellAction::OptionsToggleHudHelpers,
                chrome,
            );
            spawn_push_btn(
                commands,
                body,
                "Uncut Speech (Strong Language)",
                on_off(shell.profanity_vo),
                ShellAction::OptionsToggleProfanityVo,
                chrome,
            );
            spawn_push_btn(
                commands,
                body,
                "Subtitles (If the Game Files Have Any)",
                on_off(shell.subtitles_enabled),
                ShellAction::OptionsToggleSubtitles,
                chrome,
            );
            spawn_push_btn(
                commands,
                body,
                "Bail-Out Dive (Leaving at 11-22 mph)",
                on_off(shell.bail_out_dive),
                ShellAction::OptionsToggleBailOutDive,
                chrome,
            );
            spawn_push_btn(
                commands,
                body,
                "Onscreen Debug Overlay [F9]",
                "TOGGLE",
                ShellAction::OptionsToggleDebugOverlay,
                chrome,
            );
            spawn_push_btn(
                commands,
                body,
                "Test Taurus Poetry [P]",
                "PLAY",
                ShellAction::OptionsTestPoetry,
                chrome,
            );
            let row = commands
                .spawn((
                    ChildOf(body),
                    Node {
                        width: Val::Percent(100.0),
                        flex_direction: FlexDirection::Row,
                        column_gap: Val::Px(6.0),
                        ..default()
                    },
                ))
                .id();
            spawn_text_field(
                commands,
                row,
                "CHEAT CODE",
                &shell.cheat_input,
                TextFieldId::CheatCode,
                shell.focused_field == Some(TextFieldId::CheatCode),
            );
            spawn_small_btn(
                commands,
                row,
                "Apply",
                ShellAction::OptionsApplyCheat,
                C_AMBER,
                chrome,
            );
        }
        3 => {
            let grid = commands
                .spawn((
                    ChildOf(body),
                    Node {
                        width: Val::Percent(100.0),
                        display: Display::Grid,
                        grid_template_columns: vec![GridTrack::flex(1.0), GridTrack::flex(1.0)],
                        row_gap: Val::Px(4.0),
                        column_gap: Val::Px(8.0),
                        ..default()
                    },
                ))
                .id();
            for (job, label) in JOBS {
                let val = if shell.rebinding_pad == Some(job) {
                    "PRESS..."
                } else {
                    button_name(shell.pad_map.button(job))
                };
                spawn_push_btn(
                    commands,
                    grid,
                    label,
                    val,
                    ShellAction::OptionsStartPadRebind(job),
                    chrome,
                );
            }
            commands.spawn((
                ChildOf(body),
                Text::new(
                    "Left stick steers, right stick looks around, Start opens the menu. \
                     Hold the Scores button for the job after the slash.",
                ),
                TextFont {
                    font_size: FontSize::Px(10.5),
                    ..default()
                },
                TextColor(C_PHOSPHOR),
            ));
            let row = commands.spawn((ChildOf(body), Node::default())).id();
            spawn_small_btn(
                commands,
                row,
                "Reset Controller",
                ShellAction::OptionsResetPad,
                C_RED,
                chrome,
            );
        }
        _ => {
            let per_page = 14usize;
            let total_pages = KEYBIND_LABELS.len().div_ceil(per_page);
            let page = shell.keybind_page.min(total_pages - 1);
            // Two names with their keys do not fit side by side on an upright phone.
            let upright = shell
                .last_viewport_layout
                .is_some_and(|(_, upright)| upright);
            let columns = if upright { 1 } else { 2 };
            let grid = commands
                .spawn((
                    ChildOf(body),
                    Node {
                        width: Val::Percent(100.0),
                        display: Display::Grid,
                        grid_template_columns: vec![GridTrack::flex(1.0); columns],
                        row_gap: Val::Px(4.0),
                        column_gap: Val::Px(8.0),
                        ..default()
                    },
                ))
                .id();
            for &(id, label) in KEYBIND_LABELS.iter().skip(page * per_page).take(per_page) {
                let waiting = shell.rebinding_key == Some(id);
                let val = if waiting {
                    "PRESS KEY...".to_string()
                } else {
                    crate::key_label(get_keybind(&shell.keybindings, id))
                };
                spawn_push_btn(
                    commands,
                    grid,
                    label,
                    &val,
                    ShellAction::OptionsStartRebind(id),
                    chrome,
                );
            }
            let pager = commands
                .spawn((
                    ChildOf(body),
                    Node {
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::Wrap,
                        column_gap: Val::Px(6.0),
                        row_gap: Val::Px(4.0),
                        margin: UiRect::top(Val::Auto),
                        ..default()
                    },
                ))
                .id();
            spawn_small_btn(
                commands,
                pager,
                "< Prev",
                ShellAction::OptionsKeybindPage(-1),
                C_PHOSPHOR,
                chrome,
            );
            spawn_small_btn(
                commands,
                pager,
                &format!("Page {}/{} >", page + 1, total_pages),
                ShellAction::OptionsKeybindPage(1),
                C_PHOSPHOR,
                chrome,
            );
            spawn_small_btn(
                commands,
                pager,
                if shell.keys_confirm == Some(true) {
                    "Replace all keys? Press again"
                } else {
                    "1999 Numpad Preset"
                },
                ShellAction::OptionsRetailKeybinds,
                C_AMBER,
                chrome,
            );
            spawn_small_btn(
                commands,
                pager,
                if shell.keys_confirm == Some(false) {
                    "Reset all keys? Press again"
                } else {
                    "Reset WASD"
                },
                ShellAction::OptionsResetKeybinds,
                C_RED,
                chrome,
            );
            // A browser gives the mouse back on Escape, so there the switch would only half work.
            #[cfg(not(target_arch = "wasm32"))]
            spawn_small_btn(
                commands,
                pager,
                if shell.mouse_steering {
                    "Mouse Steering: ON"
                } else {
                    "Mouse Steering: OFF"
                },
                ShellAction::OptionsToggleMouseSteering,
                C_PHOSPHOR,
                chrome,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_open82_extras_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    art: &mut ShellArtCache,
    vfs: &dyn i82_vfs::VfsProvider,
    images: &mut Assets<Image>,
    render_cfg: &I82RenderConfig,
    chrome: &ShellChromeSprites,
) {
    let car = shell.current_vehicle(catalog);
    let totals = shell
        .garage
        .compute_totals(&car, &catalog.garage, shell.lost_features);
    let snap = Some(art.car_photo(&car.snap_file, vfs, images));

    let hero = commands
        .spawn((
            ChildOf(parent),
            BackgroundColor(C_CRT_BG),
            BorderColor::all(C_CRT_BORDER),
            Node {
                width: Val::Percent(100.0),
                padding: UiRect::all(Val::Px(10.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(12.0),
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    if let Some(h) = snap {
        commands.spawn((
            ChildOf(hero),
            ImageNode::new(h),
            Node {
                width: Val::Px(156.0),
                height: Val::Px(118.0),
                ..default()
            },
        ));
    }
    let meta = commands
        .spawn((
            ChildOf(hero),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(3.0),
                flex_grow: 1.0,
                ..default()
            },
        ))
        .id();
    for (txt, sz, col) in [
        (format!("Active Vehicle: {}", car.name), 14.0, C_AMBER),
        (
            format!(
                "{} | {} HP | {} Armor pts | {} lb",
                car.class,
                totals.hp,
                totals.armor / 100,
                totals.weight
            ),
            12.0,
            C_RETAIL_GREEN,
        ),
        (
            format!(
                "Variant: {} | ${} | {} mounted parts",
                shell.garage.variant_name,
                totals.cost,
                shell.garage.placements.len()
            ),
            11.5,
            C_PHOSPHOR,
        ),
        (
            format!(
                "Graphics: {} | Driver: {}",
                GraphicsPreset::from_config(render_cfg).short_label(),
                shell.player_name
            ),
            11.0,
            C_DIM,
        ),
    ] {
        commands.spawn((
            ChildOf(meta),
            Text::new(txt),
            TextFont {
                font_size: FontSize::Px(sz),
                ..default()
            },
            TextColor(col),
        ));
    }

    let grid = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                display: Display::Grid,
                grid_template_columns: vec![GridTrack::flex(1.0), GridTrack::flex(1.0)],
                row_gap: Val::Px(8.0),
                column_gap: Val::Px(10.0),
                ..default()
            },
        ))
        .id();
    spawn_push_btn(
        commands,
        grid,
        "Customize Car",
        "GARAGE",
        ShellAction::Nav(ShellScreen::Garage),
        chrome,
    );
    spawn_push_btn(
        commands,
        grid,
        "Purchase Chassis",
        "SHOWROOM",
        ShellAction::Nav(ShellScreen::Chassis),
        chrome,
    );
    spawn_push_btn(
        commands,
        grid,
        "Vehicle Paint Shop",
        "LIVERIES",
        ShellAction::Nav(ShellScreen::Repaint),
        chrome,
    );
    spawn_push_btn(
        commands,
        grid,
        "Soundtrack",
        "LISTEN",
        ShellAction::SoundtrackOpen,
        chrome,
    );
    spawn_push_btn(
        commands,
        grid,
        "Standings",
        "RANKING",
        ShellAction::Nav(ShellScreen::Standings),
        chrome,
    );
    spawn_push_btn(
        commands,
        grid,
        "Lost Features Vault",
        if shell.lost_features {
            "ENABLED"
        } else {
            "OFF"
        },
        ShellAction::Nav(ShellScreen::LostFeatures),
        chrome,
    );
    spawn_push_btn(
        commands,
        grid,
        "Select Local Game Dir",
        "MODS / FILES",
        ShellAction::PickLocalFolder,
        chrome,
    );
    spawn_push_btn(
        commands,
        grid,
        "Load Custom Map",
        "COMMUNITY",
        ShellAction::PickCustomMap,
        chrome,
    );
}

/// Mobile-first responsive DynaDyne 8200 shell (UiScale = 1.0 CSS px on phone viewports)
/// so buttons are >=44px tall and text is 13-16px crisp in both portrait and landscape.
#[allow(clippy::too_many_arguments)]
fn render_mobile_shell(
    commands: &mut Commands,
    parent: Entity,
    vp: ViewportLayout,
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    art: &mut ShellArtCache,
    vfs: &dyn i82_vfs::VfsProvider,
    images: &mut Assets<Image>,
    render_cfg: &I82RenderConfig,
    hud_opts: Option<&HudDisplayOptions>,
    mirror: Option<&RearViewMirrorEnabled>,
    lens_flare: Option<&LensFlareOverlayState>,
    audio_bank: Option<&I82AudioBank>,
    net: &ShellNetClient,
    chrome: &ShellChromeSprites,
) {
    let wrap = commands
        .spawn((
            ChildOf(parent),
            BackgroundColor(Color::srgba(0.02, 0.04, 0.07, 0.88)),
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                padding: UiRect::all(Val::Px(8.0)),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                row_gap: Val::Px(8.0),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();

    // Compact readable top title bar
    let hdr = commands
        .spawn((
            ChildOf(wrap),
            BackgroundColor(Color::srgba(0.03, 0.07, 0.11, 0.96)),
            BorderColor::all(C_CRT_BORDER),
            Node {
                width: Val::Percent(100.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
                border: UiRect::all(Val::Px(1.5)),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                flex_wrap: FlexWrap::Wrap,
                flex_shrink: 0.0,
                column_gap: Val::Px(6.0),
                row_gap: Val::Px(4.0),
                ..default()
            },
        ))
        .id();
    let paused = pause_title(shell);
    let title = match shell.screen {
        ShellScreen::Main if shell.has_launched_game => &paused,
        ShellScreen::Main => "INTERSTATE '82  -  DYNADYNE 8200",
        ShellScreen::Trip => "TRIP CAMPAIGN",
        ShellScreen::Training => "TRAINING TAPES",
        ShellScreen::InstantAction => "INSTANT ACTION",
        ShellScreen::Multiplayer => "MULTIPLAYER V-NET",
        ShellScreen::HostMp if shell.changing_setup => "CHANGE SETUP",
        ShellScreen::HostMp => "HOST GAME",
        ShellScreen::Garage => "CUSTOMIZE CAR",
        ShellScreen::Chassis => "PURCHASE CHASSIS",
        ShellScreen::Repaint => "PAINT SHOP",
        ShellScreen::LostFeatures => "LOST FEATURES",
        ShellScreen::Open82Extras => "OPEN82 EXTRAS",
        ShellScreen::Options => "OPTIONS",
        ShellScreen::Credits => "CREDITS",
        ShellScreen::MatchResult => "DEBRIEFING",
        ShellScreen::Standings => "STANDINGS",
    };
    commands.spawn((
        ChildOf(hdr),
        Text::new(title),
        TextFont {
            font_size: FontSize::Px(15.0),
            ..default()
        },
        TextColor(C_AMBER),
        // A long title takes two lines, so that the buttons beside it stay in one row.
        Node {
            flex_grow: 1.0,
            flex_basis: Val::Px(150.0),
            ..default()
        },
    ));
    if shell.screen != ShellScreen::Main {
        spawn_mobile_chip_btn(
            commands,
            hdr,
            "< MENU",
            ShellAction::Nav(ShellScreen::Main),
            C_PHOSPHOR,
            chrome,
        );
    } else if shell.has_launched_game {
        for (label, action, color) in [
            ("RESTART", ShellAction::RestartCurrent, C_AMBER),
            (exit_label(shell), ShellAction::ExitToMainMenu, C_RED),
        ]
        .into_iter()
        .skip(usize::from(shell.online_game_over()))
        {
            spawn_mobile_chip_btn(commands, hdr, label, action, color, chrome);
        }
        for (label, action) in moment_keys(shell, net) {
            spawn_mobile_chip_btn(commands, hdr, label, action, C_MINT, chrome);
        }
    } else if cfg!(not(target_arch = "wasm32")) {
        spawn_mobile_chip_btn(commands, hdr, "EXIT", ShellAction::QuitApp, C_RED, chrome);
    }

    let body = spawn_scrolling_body(commands, wrap, 5.0);

    match shell.screen {
        ShellScreen::Main => {
            let car = shell.current_vehicle(catalog);
            let totals = shell
                .garage
                .compute_totals(&car, &catalog.garage, shell.lost_features);
            let car_strip = commands
                .spawn((
                    ChildOf(body),
                    BackgroundColor(Color::srgba(0.03, 0.06, 0.10, 0.94)),
                    BorderColor::all(C_CRT_BORDER),
                    Node {
                        width: Val::Percent(100.0),
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(10.0),
                        ..default()
                    },
                ))
                .id();
            {
                let snap = art.car_photo(&car.snap_file, vfs, images);
                let (sw, sh) = if vp.portrait {
                    (88.0, 68.0)
                } else {
                    (72.0, 56.0)
                };
                commands.spawn((
                    ChildOf(car_strip),
                    ImageNode::new(snap),
                    Node {
                        width: Val::Px(sw),
                        height: Val::Px(sh),
                        flex_shrink: 0.0,
                        ..default()
                    },
                ));
            }
            let cmeta = commands
                .spawn((
                    ChildOf(car_strip),
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(2.0),
                        flex_grow: 1.0,
                        ..default()
                    },
                ))
                .id();
            commands.spawn((
                ChildOf(cmeta),
                Text::new(car.name.clone()),
                TextFont {
                    font_size: FontSize::Px(15.0),
                    ..default()
                },
                TextColor(C_PHOSPHOR),
            ));
            commands.spawn((
                ChildOf(cmeta),
                Text::new(format!(
                    "{} | {} HP | ${} | {} parts",
                    shell.garage.variant_name,
                    totals.hp,
                    totals.cost,
                    shell.garage.placements.len()
                )),
                TextFont {
                    font_size: FontSize::Px(12.5),
                    ..default()
                },
                TextColor(C_RETAIL_GREEN),
            ));

            // 2-column (portrait) or 3-column (landscape) large touch button grid (>=50px tall)
            let cols = if vp.portrait { 2 } else { 3 };
            let btn_h = if vp.portrait { 62.0 } else { 50.0 };
            let grid = commands
                .spawn((
                    ChildOf(body),
                    Node {
                        width: Val::Percent(100.0),
                        flex_grow: 1.0,
                        display: Display::Grid,
                        grid_template_columns: (0..cols).map(|_| GridTrack::flex(1.0)).collect(),
                        grid_auto_rows: vec![GridTrack::px(btn_h)],
                        align_content: AlignContent::Center,
                        row_gap: Val::Px(if vp.portrait { 12.0 } else { 8.0 }),
                        column_gap: Val::Px(8.0),
                        ..default()
                    },
                ))
                .id();
            let items: [(&str, ShellAction); 9] = [
                ("NEW TRIP", ShellAction::NewTrip),
                ("LOAD TRIP", ShellAction::Nav(ShellScreen::Trip)),
                ("TRAINING", ShellAction::Nav(ShellScreen::Training)),
                (
                    "INSTANT ACTION",
                    ShellAction::Nav(ShellScreen::InstantAction),
                ),
                ("MULTIPLAYER", ShellAction::Nav(ShellScreen::Multiplayer)),
                ("CUSTOMIZE CAR", ShellAction::Nav(ShellScreen::Garage)),
                ("OPTIONS", ShellAction::Nav(ShellScreen::Options)),
                ("OPEN82 / LOST", ShellAction::Nav(ShellScreen::Open82Extras)),
                ("CREDITS", ShellAction::Nav(ShellScreen::Credits)),
            ];
            for (lbl, act) in items {
                let btn = commands
                    .spawn((
                        ChildOf(grid),
                        act,
                        ShellSpriteButton {
                            normal: chrome.push_normal.clone(),
                            hover: chrome.push_hover.clone(),
                            pressed: chrome.push_pressed.clone(),
                        },
                        ImageNode {
                            image: chrome.push_normal.clone(),
                            // The padding is for the label only.
                            visual_box: VisualBox::BorderBox,
                            color: Color::WHITE,
                            image_mode: NodeImageMode::Stretch,
                            ..default()
                        },
                        Node {
                            width: Val::Percent(100.0),
                            height: Val::Px(btn_h),
                            padding: UiRect {
                                left: Val::Px(36.0),
                                right: Val::Px(10.0),
                                top: Val::Px(4.0),
                                bottom: Val::Px(4.0),
                            },
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                    ))
                    .id();
                commands.spawn((
                    ChildOf(btn),
                    Text::new(lbl),
                    TextFont {
                        font_size: FontSize::Px(if vp.portrait { 10.5 } else { 11.5 }),
                        ..default()
                    },
                    TextColor(C_PHOSPHOR),
                ));
            }
        }
        ShellScreen::Garage => {
            render_mobile_garage(
                commands, body, vp, shell, catalog, net, art, vfs, images, chrome,
            );
        }
        ShellScreen::Trip => render_trip_screen(commands, body, shell, chrome),
        ShellScreen::Training => render_training_screen(commands, body, chrome),
        ShellScreen::InstantAction => {
            render_instant_action_screen(commands, body, shell, catalog, art, vfs, images, chrome);
        }
        ShellScreen::Multiplayer => {
            render_multiplayer_screen(commands, body, shell, catalog, net, chrome)
        }
        ShellScreen::HostMp => render_host_mp_screen(commands, body, shell, catalog, chrome),
        ShellScreen::Chassis => {
            render_chassis_screen(commands, body, shell, catalog, art, vfs, images, chrome);
        }
        ShellScreen::Repaint => {
            render_repaint_screen(
                commands,
                body,
                shell,
                catalog,
                art,
                vfs,
                images,
                vp.portrait,
                chrome,
            );
        }
        ShellScreen::LostFeatures => {
            render_lost_features_screen(commands, body, shell, catalog, art, vfs, images, chrome);
        }
        ShellScreen::Open82Extras => {
            render_open82_extras_screen(
                commands, body, shell, catalog, art, vfs, images, render_cfg, chrome,
            );
        }
        ShellScreen::Options => render_options_screen(
            commands, body, shell, render_cfg, hud_opts, mirror, lens_flare, audio_bank, chrome,
        ),
        ShellScreen::Credits => {
            render_credits_screen(commands, body, shell, catalog, chrome);
        }
        ShellScreen::MatchResult => {
            let columns = if vp.width < vp.height { 1 } else { 2 };
            render_match_result_screen(commands, body, shell, net, chrome, columns)
        }
        ShellScreen::Standings => {
            let scale = ((vp.width - 24.0) / 426.0).min(1.0);
            render_standings_screen(commands, body, shell, art, vfs, images, scale)
        }
    }

    if let Some(err) = &shell.loading_error {
        commands.spawn((
            ChildOf(wrap),
            BackgroundColor(Color::srgba(0.20, 0.02, 0.02, 0.95)),
            BorderColor::all(C_RED),
            Node {
                width: Val::Percent(100.0),
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            children![(
                Text::new(format!("Load error: {err}")),
                TextFont {
                    font_size: FontSize::Px(12.5),
                    ..default()
                },
                TextColor(C_RED),
            )],
        ));
    } else if let Some(msg) = &shell.status_message {
        commands.spawn((
            ChildOf(wrap),
            BackgroundColor(Color::srgba(0.02, 0.10, 0.05, 0.94)),
            BorderColor::all(C_MINT),
            Node {
                width: Val::Percent(100.0),
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            children![(
                Text::new(msg.clone()),
                TextFont {
                    font_size: FontSize::Px(12.5),
                    ..default()
                },
                TextColor(C_MINT),
            )],
        ));
    }

    // Large mobile bottom jewel bar (>=52px tall)
    let [k1, k2, k3, k4] = bottom_key_slots(shell, net, true);
    let key_row = commands
        .spawn((
            ChildOf(wrap),
            Node {
                width: Val::Percent(100.0),
                height: Val::Px(if vp.portrait { 56.0 } else { 48.0 }),
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .id();
    for ((lbl, act), color) in [
        (k1, KeyColor::Red),
        (k2, KeyColor::Orange),
        (k3, KeyColor::Blue),
        (k4, KeyColor::Green),
    ] {
        let (normal, hover, pressed) = match color {
            KeyColor::Red => (
                chrome.key_red_normal.clone(),
                chrome.key_red_hover.clone(),
                chrome.key_red_pressed.clone(),
            ),
            KeyColor::Orange => (
                chrome.key_orange_normal.clone(),
                chrome.key_orange_hover.clone(),
                chrome.key_orange_pressed.clone(),
            ),
            KeyColor::Blue => (
                chrome.key_blue_normal.clone(),
                chrome.key_blue_hover.clone(),
                chrome.key_blue_pressed.clone(),
            ),
            KeyColor::Green => (
                chrome.key_green_normal.clone(),
                chrome.key_green_hover.clone(),
                chrome.key_green_pressed.clone(),
            ),
        };
        let key = commands
            .spawn((
                ChildOf(key_row),
                act,
                ShellSpriteButton {
                    normal: normal.clone(),
                    hover,
                    pressed,
                },
                ImageNode {
                    image: normal,
                    color: Color::WHITE,
                    image_mode: NodeImageMode::Stretch,
                    ..default()
                },
                Node {
                    flex_grow: 1.0,
                    height: Val::Percent(100.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(key),
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.62)),
            Node {
                padding: UiRect::axes(Val::Px(5.0), Val::Px(2.0)),
                ..default()
            },
            children![(
                Text::new(lbl),
                TextFont {
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextColor(Color::WHITE),
            )],
        ));
    }
    if let Some(dd) = shell.open_dropdown {
        render_dropdown_overlay(commands, parent, dd, shell, catalog, Some(vp));
    }
}

fn spawn_mobile_chip_btn(
    commands: &mut Commands,
    parent: Entity,
    label: &str,
    action: ShellAction,
    color: Color,
    chrome: &ShellChromeSprites,
) {
    let btn = commands
        .spawn((
            ChildOf(parent),
            action,
            ShellSpriteButton {
                normal: chrome.small_normal.clone(),
                hover: chrome.small_hover.clone(),
                pressed: chrome.small_pressed.clone(),
            },
            ImageNode {
                image: chrome.small_normal.clone(),
                color: Color::WHITE,
                image_mode: NodeImageMode::Stretch,
                visual_box: VisualBox::BorderBox,
                ..default()
            },
            Node {
                height: Val::Px(36.0),
                padding: UiRect::axes(Val::Px(12.0), Val::Px(4.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(btn),
        Text::new(label),
        TextFont {
            font_size: FontSize::Px(13.0),
            ..default()
        },
        TextColor(color),
    ));
}

const PART_FILTERS: [(u8, &str); 3] = [(0, "Weapons"), (1, "Specials"), (2, "Shields")];

/// The grid and the parts list, beside each other on a phone held sideways.
fn garage_split(commands: &mut Commands, parent: Entity, vp: ViewportLayout) -> Entity {
    commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                // On a low screen the page scrolls rather than squeezing the grid away.
                flex_shrink: 0.0,
                flex_direction: if vp.portrait {
                    FlexDirection::Column
                } else {
                    FlexDirection::Row
                },
                row_gap: Val::Px(8.0),
                column_gap: Val::Px(8.0),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id()
}

#[allow(clippy::too_many_arguments)]
fn render_mobile_garage(
    commands: &mut Commands,
    parent: Entity,
    vp: ViewportLayout,
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    net: &ShellNetClient,
    art: &mut ShellArtCache,
    vfs: &dyn i82_vfs::VfsProvider,
    images: &mut Assets<Image>,
    chrome: &ShellChromeSprites,
) {
    let car = shell.current_vehicle(catalog);
    let totals = shell
        .garage
        .compute_totals(&car, &catalog.garage, shell.lost_features);
    let grid = grid_for_vehicle(&catalog.garage, &car);
    let spaces = grid.map(|g| g.spaces).unwrap_or_default();
    let active_idx = shell
        .garage
        .active_space_idx
        .min(spaces.len().saturating_sub(1));
    let all_weapons = weapons_with_lost(&catalog.garage, shell.lost_features);
    let room_violations = if net.ws_connected {
        room_rule_violations(
            &car,
            &totals,
            &shell.garage.placements,
            &all_weapons,
            net.room_max_value,
            &net.room_max_weight_class,
            &net.room_restrict_flags,
        )
    } else {
        Vec::new()
    };

    commands.spawn((
        ChildOf(parent),
        Text::new(format!(
            "{}{} | {} | ${} | {} parts",
            shell
                .trip_balance(catalog)
                .map(|cash| format!("CASH ${} | ", cash.max(0)))
                .unwrap_or_default(),
            car.name,
            shell.garage.variant_name,
            totals.cost,
            shell.garage.placements.len()
        )),
        TextFont {
            font_size: FontSize::Px(13.5),
            ..default()
        },
        TextColor(C_RETAIL_GREEN),
    ));
    if !room_violations.is_empty() {
        commands.spawn((
            ChildOf(parent),
            Text::new(format!("ROOM RULE: {}", room_violations.join(" | "))),
            TextFont {
                font_size: FontSize::Px(11.5),
                ..default()
            },
            TextColor(C_RED),
        ));
    }

    // On its side a phone has no height to spare, so the grid and the parts come first.
    let split = (!vp.portrait).then(|| garage_split(commands, parent, vp));
    let tabs = commands
        .spawn((
            ChildOf(parent),
            Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(6.0),
                row_gap: Val::Px(4.0),
                ..default()
            },
        ))
        .id();
    if vp.portrait {
        for (idx, lbl) in PART_FILTERS {
            let color = if shell.garage.part_filter == idx {
                C_AMBER
            } else {
                C_PHOSPHOR
            };
            let action = ShellAction::GarageSetPartFilter(idx);
            spawn_mobile_chip_btn(commands, tabs, lbl, action, color, chrome);
        }
    }
    spawn_mobile_chip_btn(
        commands,
        tabs,
        "Auto-Fit",
        ShellAction::GarageAutoPlaceSelected,
        C_RETAIL_GREEN,
        chrome,
    );
    spawn_mobile_chip_btn(
        commands,
        tabs,
        "Revert",
        ShellAction::GarageRevert,
        C_AMBER,
        chrome,
    );
    spawn_mobile_chip_btn(
        commands,
        tabs,
        "Stock",
        ShellAction::GarageRestoreStock,
        C_AMBER,
        chrome,
    );
    if shell.trip_garage.is_none() {
        let own = shell.chosen_own_car(&car).is_some();
        for (label, action, color) in [
            ("< Variant", ShellAction::GarageCycleVariant(-1), C_PHOSPHOR),
            ("Variant >", ShellAction::GarageCycleVariant(1), C_PHOSPHOR),
            ("Keep Car", ShellAction::GarageKeepOwn, C_MINT),
            ("Delete", ShellAction::GarageDeleteOwn, C_RED),
        ] {
            if own || label != "Delete" {
                spawn_mobile_chip_btn(commands, tabs, label, action, color, chrome);
            }
        }
    }
    spawn_mobile_chip_btn(
        commands,
        tabs,
        "Load .VDF",
        ShellAction::GarageLoadVdf,
        C_MINT,
        chrome,
    );
    spawn_mobile_chip_btn(
        commands,
        tabs,
        "Save .VDF",
        ShellAction::GarageSaveVdf,
        C_MINT,
        chrome,
    );
    // Wave 214: Mobile internal upgrade cycling (Engine / Trans / Susp / Brakes) matching Desktop Garage
    let parts = &catalog.garage;
    for (short_lbl, tier, slot, tiers) in [
        ("ENG", shell.garage.engine, 0u8, parts.engine_tiers.len()),
        (
            "TRN",
            shell.garage.transmission,
            1,
            parts.transmission_tiers.len(),
        ),
        (
            "SUS",
            shell.garage.suspension,
            2,
            parts.suspension_tiers.len(),
        ),
        ("BRK", shell.garage.brakes, 3, parts.brakes_tiers.len()),
    ] {
        // A phone has one button per part, so the top level goes back to the first.
        let step = if tier as usize + 1 >= tiers {
            -(tier as i32)
        } else {
            1
        };
        let lbl = format!("{short_lbl} T{}", tier + 1);
        spawn_mobile_chip_btn(
            commands,
            tabs,
            &lbl,
            ShellAction::GarageCycleUpgrade(slot, step),
            if tier > 0 { C_RETAIL_GREEN } else { C_PHOSPHOR },
            chrome,
        );
    }

    let split = split.unwrap_or_else(|| garage_split(commands, parent, vp));

    // Active bay selector + large tappable cells
    let bay_col = commands
        .spawn((
            ChildOf(split),
            BackgroundColor(C_CRT_BG),
            BorderColor::all(C_CRT_BORDER),
            Node {
                flex_grow: 1.0,
                padding: UiRect::all(Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: if vp.portrait {
                    FlexDirection::Column
                } else {
                    FlexDirection::Row
                },
                row_gap: Val::Px(6.0),
                column_gap: Val::Px(10.0),
                ..default()
            },
        ))
        .id();
    let bay_tabs = commands
        .spawn((
            ChildOf(bay_col),
            Node {
                flex_direction: if vp.portrait {
                    FlexDirection::Row
                } else {
                    FlexDirection::Column
                },
                flex_wrap: if vp.portrait {
                    FlexWrap::Wrap
                } else {
                    FlexWrap::NoWrap
                },
                column_gap: Val::Px(4.0),
                row_gap: Val::Px(4.0),
                ..default()
            },
        ))
        .id();
    for (i, sp) in spaces.iter().enumerate() {
        spawn_small_btn(
            commands,
            bay_tabs,
            &bay_name(&sp.name),
            ShellAction::GarageSelectSpace(i),
            if i == active_idx { C_AMBER } else { C_PHOSPHOR },
            chrome,
        );
    }
    if let Some(sp) = spaces.get(active_idx) {
        let cell = if vp.portrait {
            40.0
        } else {
            (180.0 / sp.height.max(1) as f32).min(36.0)
        };
        let occ = cell_occupant_map(&shell.garage.placements, &sp.name, &all_weapons);
        let board = commands
            .spawn((
                ChildOf(bay_col),
                Node {
                    position_type: PositionType::Relative,
                    width: Val::Px(sp.width as f32 * cell),
                    height: Val::Px(sp.height as f32 * cell),
                    ..default()
                },
            ))
            .id();
        if let Some(plate) = art.ensure(
            &grid_plate_rim_for_state(&car, &spaces, sp, &shell.garage),
            vfs,
            images,
        ) {
            commands.spawn((
                ChildOf(board),
                ImageNode {
                    image: plate,
                    color: Color::WHITE,
                    image_mode: NodeImageMode::Stretch,
                    ..default()
                },
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
            ));
        }
        for y in 0..sp.height.min(7) {
            for x in 0..sp.width.min(7) {
                if !cell_usable(sp, x, y) {
                    continue;
                }
                let occupied = occ.contains_key(&(x, y));
                commands.spawn((
                    ChildOf(board),
                    ShellAction::GarageClickBayCell(active_idx, x, y),
                    BackgroundColor(if occupied {
                        Color::srgba(0.15, 0.35, 0.16, 0.25)
                    } else {
                        Color::srgba(0.05, 0.24, 0.14, 0.22)
                    }),
                    BorderColor::all(C_RETAIL_GREEN),
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(x as f32 * cell),
                        top: Val::Px(y as f32 * cell),
                        width: Val::Px(cell),
                        height: Val::Px(cell),
                        border: UiRect::all(Val::Px(1.0)),
                        ..default()
                    },
                ));
            }
        }
        for pl in &shell.garage.placements {
            if !pl.space_name.eq_ignore_ascii_case(&sp.name) {
                continue;
            }
            if let Some(wp) = find_weapon(&all_weapons, &pl.part_id)
                && let Some(icon) = art.ensure(&wp.sprite_file, vfs, images)
            {
                commands.spawn((
                    ChildOf(board),
                    ImageNode {
                        image: icon,
                        color: Color::WHITE,
                        image_mode: NodeImageMode::Stretch,
                        ..default()
                    },
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(pl.x as f32 * cell + 2.0),
                        top: Val::Px(pl.y as f32 * cell + 2.0),
                        width: Val::Px((wp.width as f32 * cell - 4.0).max(20.0)),
                        height: Val::Px((wp.height as f32 * cell - 4.0).max(20.0)),
                        ..default()
                    },
                ));
            }
        }
    }

    // Parts picker column
    let parts_col = commands
        .spawn((
            ChildOf(split),
            BackgroundColor(C_CRT_BG),
            BorderColor::all(C_CRT_BORDER),
            Node {
                flex_grow: 1.0,
                padding: UiRect::all(Val::Px(6.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();
    if !vp.portrait {
        let filters = commands
            .spawn((
                ChildOf(parts_col),
                Node {
                    column_gap: Val::Px(4.0),
                    ..default()
                },
            ))
            .id();
        for (idx, lbl) in PART_FILTERS {
            let color = if shell.garage.part_filter == idx {
                C_AMBER
            } else {
                C_PHOSPHOR
            };
            let action = ShellAction::GarageSetPartFilter(idx);
            spawn_small_btn(commands, filters, lbl, action, color, chrome);
        }
    }
    let filtered: Vec<(usize, &i82_sim::catalog::WeaponCatalogEntry)> = all_weapons
        .iter()
        .enumerate()
        .filter(|(_, w)| {
            w.item_type == u32::from(shell.garage.part_filter.min(2)) && shell.part_on_sale(w)
        })
        .collect();
    let balance = shell.trip_balance(catalog);
    let per_page = if vp.portrait {
        5usize
    } else if vp.height < 450.0 {
        3
    } else {
        4
    };
    let total_pages = filtered.len().div_ceil(per_page).max(1);
    let page = shell.garage.part_page.min(total_pages - 1);
    for (orig_idx, wp) in filtered.iter().skip(page * per_page).take(per_page) {
        let selected = shell.garage.selected_part_idx == *orig_idx;
        let banned = net.ws_connected && part_banned_by_room(wp, &net.room_restrict_flags);
        let too_dear = balance.is_some_and(|b| i64::from(wp.cost) > b)
            || shell.garage.capped(wp, &all_weapons);
        let row = commands
            .spawn((
                ChildOf(parts_col),
                ShellAction::GarageSelectPart(*orig_idx),
                BackgroundColor(if banned {
                    Color::srgba(0.18, 0.04, 0.04, 0.90)
                } else if selected {
                    Color::srgba(0.06, 0.25, 0.12, 0.94)
                } else {
                    Color::srgba(0.03, 0.06, 0.09, 0.90)
                }),
                BorderColor::all(if banned {
                    C_RED
                } else if selected {
                    C_RETAIL_GREEN
                } else {
                    C_CRT_BORDER
                }),
                Node {
                    width: Val::Percent(100.0),
                    min_height: Val::Px(40.0),
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(row),
            Text::new(if banned {
                format!("[BANNED] {}", wp.name)
            } else {
                wp.name.clone()
            }),
            TextFont {
                font_size: FontSize::Px(12.5),
                ..default()
            },
            TextColor(if banned {
                C_RED
            } else if too_dear {
                C_DIM
            } else if selected {
                C_RETAIL_GREEN
            } else {
                C_PHOSPHOR
            }),
        ));
        commands.spawn((
            ChildOf(row),
            Text::new(format!("${} {}x{}", wp.cost, wp.width, wp.height)),
            TextFont {
                font_size: FontSize::Px(12.0),
                ..default()
            },
            TextColor(C_AMBER),
        ));
    }
    if total_pages > 1 {
        let pr = commands
            .spawn((
                ChildOf(parts_col),
                Node {
                    margin: UiRect::top(Val::Auto),
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    ..default()
                },
            ))
            .id();
        spawn_mobile_chip_btn(
            commands,
            pr,
            "< Prev",
            ShellAction::GaragePartPage(-1),
            C_PHOSPHOR,
            chrome,
        );
        spawn_mobile_chip_btn(
            commands,
            pr,
            "Next >",
            ShellAction::GaragePartPage(1),
            C_PHOSPHOR,
            chrome,
        );
    }
    if let Some(part) = all_weapons.get(shell.garage.selected_part_idx) {
        let about = commands
            .spawn((
                ChildOf(parent),
                BackgroundColor(C_CRT_BG),
                BorderColor::all(C_CRT_BORDER),
                Node {
                    width: Val::Percent(100.0),
                    flex_shrink: 0.0,
                    padding: UiRect::all(Val::Px(8.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(3.0),
                    ..default()
                },
            ))
            .id();
        spawn_part_info(commands, about, part, 11.5);
    }
}

fn exit_label(shell: &ShellState) -> &'static str {
    if shell.last_launch.as_ref().is_some_and(|l| l.is_mission) {
        "Exit Mission"
    } else {
        "Exit Match"
    }
}

/// The pages of credit.txt. A phone held sideways has room for half of one.
pub fn credits_pages<'a>(shell: &ShellState, lines: &'a [String]) -> Vec<&'a [String]> {
    let flat = shell.last_viewport_layout == Some((true, false));
    lines
        .split(|l| l == i82_sim::catalog::CREDITS_PAGE_END)
        .flat_map(|page| page.chunks(if flat { 9 } else { 19 }))
        .collect()
}

/// A line of the credits that fades with its page.
#[derive(Component)]
pub struct CreditsLine;

fn render_credits_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    chrome: &ShellChromeSprites,
) {
    let lines = &catalog.garage.credits_lines;
    let pages = credits_pages(shell, lines);
    let total_pages = pages.len().max(1);
    let page = shell.credits_page.min(total_pages - 1);

    let panel = commands
        .spawn((
            ChildOf(parent),
            BackgroundColor(Color::srgba(0.02, 0.04, 0.07, 0.82)),
            BorderColor::all(C_CRT_BORDER),
            Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                padding: UiRect::all(Val::Px(12.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();

    if lines.is_empty() {
        commands.spawn((
            ChildOf(panel),
            Text::new(
                "INTERSTATE '82 (1999) - Activision / Original Retail Assets Loaded Directly",
            ),
            TextFont {
                font_size: FontSize::Px(13.0),
                ..default()
            },
            TextColor(C_AMBER),
        ));
        commands.spawn((
            ChildOf(panel),
            Text::new("Open82 Clean-Room Rust Engine - Unified Native Desktop + WebAssembly Shell"),
            TextFont {
                font_size: FontSize::Px(12.0),
                ..default()
            },
            TextColor(C_PHOSPHOR),
        ));
    } else {
        let cols = commands
            .spawn((
                ChildOf(panel),
                Node {
                    width: Val::Percent(100.0),
                    flex_grow: 1.0,
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: Val::Px(2.0),
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id();
        let small = shell.last_viewport_layout.is_some_and(|(mobile, _)| mobile);
        for raw in pages.get(page).copied().unwrap_or_default() {
            // The colours and sizes credit.txt asks for; a small screen gets smaller letters.
            let (txt, col, sz) = if let Some(h) = raw.strip_prefix("## ") {
                (
                    h,
                    Color::srgb_u8(61, 126, 193),
                    if small { 15.0 } else { 22.0 },
                )
            } else if let Some(h) = raw.strip_prefix("# ") {
                (
                    h,
                    Color::srgb_u8(1, 197, 84),
                    if small { 12.5 } else { 18.0 },
                )
            } else {
                (raw.as_str(), C_PHOSPHOR, if small { 11.0 } else { 14.0 })
            };
            commands.spawn((
                ChildOf(cols),
                Text::new(txt.to_string()),
                TextFont {
                    font_size: FontSize::Px(sz),
                    ..default()
                },
                TextColor(col.with_alpha(if shell.credits_by_hand { 1.0 } else { 0.0 })),
                CreditsLine,
                Node {
                    // A heading starts its own block.
                    margin: UiRect::top(Val::Px(match raw.starts_with('#') {
                        true if small => 3.0,
                        true => 7.0,
                        false => 0.0,
                    })),
                    ..default()
                },
            ));
        }

        let pager = commands
            .spawn((
                ChildOf(panel),
                Node {
                    width: Val::Percent(100.0),
                    margin: UiRect::top(Val::Auto),
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    ..default()
                },
            ))
            .id();
        spawn_small_btn(
            commands,
            pager,
            "< Prev Credits",
            ShellAction::CreditsPage(-1),
            C_PHOSPHOR,
            chrome,
        );
        commands.spawn((
            ChildOf(pager),
            Text::new(format!("Page {} of {total_pages}", page + 1)),
            TextFont {
                font_size: FontSize::Px(10.5),
                ..default()
            },
            TextColor(C_RETAIL_GREEN),
        ));
        spawn_small_btn(
            commands,
            pager,
            "Next Credits >",
            ShellAction::CreditsPage(1),
            C_PHOSPHOR,
            chrome,
        );
    }
}

fn render_room_chat(
    commands: &mut Commands,
    right: Entity,
    shell: &ShellState,
    net: &ShellNetClient,
    chrome: &ShellChromeSprites,
    lines: usize,
) {
    commands.spawn((
        ChildOf(right),
        Text::new("V-NET ROOM CHAT"),
        TextFont {
            font_size: FontSize::Px(11.5),
            ..default()
        },
        TextColor(C_AMBER),
    ));
    for line in net.chat_log.iter().rev().take(lines).rev() {
        commands.spawn((
            ChildOf(right),
            Text::new(line.clone()),
            TextFont {
                font_size: FontSize::Px(11.0),
                ..default()
            },
            TextColor(C_PHOSPHOR),
        ));
    }
    let bar = commands
        .spawn((
            ChildOf(right),
            Node {
                width: Val::Percent(100.0),
                margin: UiRect::top(Val::Auto),
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .id();
    let chan_lbl = match shell.mp_chat_channel {
        1 => "TEAM".to_string(),
        2 => {
            let others: Vec<_> = net
                .peers
                .iter()
                .filter(|p| Some(p.peer_id) != net.local_peer_id)
                .collect();
            if let Some(t) = others.get(shell.mp_whisper_peer_idx % others.len().max(1)) {
                format!("TO:{}", t.name)
            } else {
                "WHISPER".to_string()
            }
        }
        _ => "ALL".to_string(),
    };
    spawn_small_btn(
        commands,
        bar,
        &chan_lbl,
        ShellAction::MpCycleChatChannel,
        C_AMBER,
        chrome,
    );
    spawn_text_field(
        commands,
        bar,
        "CHAT",
        &shell.chat_input,
        TextFieldId::ChatInput,
        shell.focused_field == Some(TextFieldId::ChatInput),
    );
    spawn_small_btn(
        commands,
        bar,
        "Send",
        ShellAction::MpSendChat,
        C_MINT,
        chrome,
    );
}

fn render_match_result_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    net: &ShellNetClient,
    chrome: &ShellChromeSprites,
    columns: u16,
) {
    let card = commands
        .spawn((
            ChildOf(parent),
            BackgroundColor(C_CRT_BG),
            BorderColor::all(C_AMBER),
            Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                padding: UiRect::all(Val::Px(16.0)),
                border: UiRect::all(Val::Px(1.5)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(10.0),
                ..default()
            },
        ))
        .id();

    match &shell.match_result {
        Some(crate::shell::state::MatchResultSummary::Mission {
            level,
            succeeded,
            quip,
            pay,
            next_level,
        }) => {
            commands.spawn((
                ChildOf(card),
                Text::new(if *succeeded {
                    format!("MISSION SUCCESSFUL!  -  {}", level_title(level))
                } else {
                    format!("MISSION FAILED!  -  {}", level_title(level))
                }),
                TextFont {
                    font_size: FontSize::Px(20.0),
                    ..default()
                },
                TextColor(if *succeeded { C_MINT } else { C_RED }),
            ));
            if let Some(q) = quip
                && !q.trim().is_empty()
            {
                commands.spawn((
                    ChildOf(card),
                    Text::new(format!("\"{}\"", q.trim())),
                    TextFont {
                        font_size: FontSize::Px(13.5),
                        ..default()
                    },
                    TextColor(C_AMBER),
                ));
            }
            if let Some(pay) = pay {
                let sign = if *pay < 0 { "-" } else { "" };
                commands.spawn((
                    ChildOf(card),
                    Text::new(format!(
                        "SALVAGE  {sign}${}     CASH  ${}",
                        pay.abs(),
                        shell.trip_cash
                    )),
                    TextFont {
                        font_size: FontSize::Px(15.0),
                        ..default()
                    },
                    TextColor(C_RETAIL_GREEN),
                ));
            }
            let btns = commands
                .spawn((
                    ChildOf(card),
                    Node {
                        width: Val::Percent(100.0),
                        display: Display::Grid,
                        grid_template_columns: RepeatedGridTrack::flex(columns.max(2), 1.0),
                        column_gap: Val::Px(10.0),
                        row_gap: Val::Px(6.0),
                        margin: UiRect::top(Val::Auto),
                        ..default()
                    },
                ))
                .id();
            // The failed page has it too, from the second mission on (shell 0x100140ee).
            let trip_car = if *succeeded {
                pay.is_some() && next_level.is_some()
            } else {
                shell.drives_trip_car(level)
            };
            if trip_car {
                spawn_push_btn(
                    commands,
                    btns,
                    "Customize Car",
                    &format!("${}", shell.trip_cash),
                    ShellAction::TripCustomize,
                    chrome,
                );
            }
            if *succeeded && let Some(next) = next_level {
                spawn_push_btn(
                    commands,
                    btns,
                    &format!("Next Mission ({})", level_title(next)),
                    "CONTINUE",
                    ShellAction::ResultNextMission,
                    chrome,
                );
            } else if *succeeded
                && i82_sim::catalog::TRIP_MISSIONS
                    .last()
                    .is_some_and(|m| m.0.eq_ignore_ascii_case(level))
            {
                spawn_push_btn(
                    commands,
                    btns,
                    "Credits",
                    "CONTINUE",
                    ShellAction::ResultNextMission,
                    chrome,
                );
            }
            if !*succeeded && shell.usable_moment().is_some() {
                spawn_push_btn(
                    commands,
                    btns,
                    "Load Saved Moment",
                    "LOAD",
                    ShellAction::LoadMoment,
                    chrome,
                );
            }
            spawn_push_btn(
                commands,
                btns,
                "Retry Mission",
                "RESTART",
                ShellAction::RestartCurrent,
                chrome,
            );
            if i82_sim::catalog::TRIP_MISSIONS
                .iter()
                .any(|m| m.0.eq_ignore_ascii_case(level))
            {
                spawn_push_btn(
                    commands,
                    btns,
                    if *succeeded { "Save Trip" } else { "Load Trip" },
                    "TRIP",
                    ShellAction::Nav(ShellScreen::Trip),
                    chrome,
                );
            }
            spawn_push_btn(
                commands,
                btns,
                "Main Menu",
                "DYNADYNE",
                ShellAction::ExitToMainMenu,
                chrome,
            );
        }
        Some(crate::shell::state::MatchResultSummary::Arena {
            level,
            mode_label,
            banner,
            rows,
            is_mp,
        }) => {
            commands.spawn((
                ChildOf(card),
                Text::new(format!(
                    "MATCH COMPLETE  -  {} ({})",
                    level_title(level),
                    mode_label
                )),
                TextFont {
                    font_size: FontSize::Px(18.0),
                    ..default()
                },
                TextColor(C_AMBER),
            ));
            if !banner.trim().is_empty() {
                commands.spawn((
                    ChildOf(card),
                    Text::new(banner.clone()),
                    TextFont {
                        font_size: FontSize::Px(13.0),
                        ..default()
                    },
                    TextColor(C_MINT),
                ));
            }
            let stats = rows.first().map_or(0, |r| r.stats.len());
            // An upright phone has no room for the cars, they go below the names.
            let narrow = columns == 1;
            let mut tracks: Vec<RepeatedGridTrack> = if narrow {
                vec![GridTrack::px(12.0), GridTrack::flex(1.0)]
            } else {
                vec![
                    GridTrack::px(36.0),
                    GridTrack::flex(2.0),
                    GridTrack::flex(3.0),
                ]
            };
            // Never narrower than its title: on a phone KILLS ran into DEATHS.
            tracks.extend(vec![GridTrack::auto(); stats]);
            let table = commands
                .spawn((
                    ChildOf(card),
                    Node {
                        width: Val::Percent(100.0),
                        display: Display::Grid,
                        grid_template_columns: tracks,
                        column_gap: Val::Px(if narrow { 5.0 } else { 10.0 }),
                        row_gap: Val::Px(5.0),
                        ..default()
                    },
                ))
                .id();
            let mut cell = |text: String, color: Color| {
                commands.spawn((
                    ChildOf(table),
                    Text::new(text),
                    TextFont {
                        font_size: FontSize::Px(if narrow { 10.5 } else { 12.0 }),
                        ..default()
                    },
                    TextColor(color),
                ));
            };
            if let Some(first) = rows.first() {
                let car = (!narrow).then_some("CAR");
                for title in ["#", "PLAYER"]
                    .into_iter()
                    .chain(car)
                    .chain(first.stats.iter().map(|s| s.0))
                {
                    cell(title.to_string(), C_MINT);
                }
            }
            for row in rows.iter().take(8) {
                // Equal scores share a place.
                let rank = rows.iter().position(|r| r.ties_with(row)).unwrap_or(0);
                // The winner's whole team, or else whoever shares the first place.
                let beaten = |r: &super::state::ArenaResultRow| {
                    r.against(row) == Some(std::cmp::Ordering::Greater)
                };
                let won = !rows.iter().any(beaten);
                let color = if won { C_AMBER } else { C_PHOSPHOR };
                cell((rank + 1).to_string(), color);
                if narrow {
                    cell(format!("{}\n{}", row.player_name, row.vehicle_name), color);
                } else {
                    cell(row.player_name.clone(), color);
                    cell(row.vehicle_name.clone(), color);
                }
                for (_, value) in &row.stats {
                    cell(value.clone(), color);
                }
            }
            if *is_mp && net.ws_connected {
                let chat = commands
                    .spawn((
                        ChildOf(card),
                        Node {
                            width: Val::Percent(100.0),
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(4.0),
                            ..default()
                        },
                    ))
                    .id();
                render_room_chat(commands, chat, shell, net, chrome, 4);
            }
            let btns = commands
                .spawn((
                    ChildOf(card),
                    Node {
                        width: Val::Percent(100.0),
                        display: Display::Grid,
                        grid_template_columns: RepeatedGridTrack::flex(columns.max(2), 1.0),
                        column_gap: Val::Px(10.0),
                        row_gap: Val::Px(6.0),
                        margin: UiRect::top(Val::Auto),
                        ..default()
                    },
                ))
                .id();
            if !*is_mp || net.is_host() {
                spawn_push_btn(
                    commands,
                    btns,
                    "Rematch",
                    "PLAY AGAIN",
                    ShellAction::ResultRematch,
                    chrome,
                );
            }
            if *is_mp && net.ws_connected {
                spawn_push_btn(
                    commands,
                    btns,
                    "Waiting Room",
                    if narrow { "LOBBY" } else { "TEAMS & SETUP" },
                    ShellAction::Nav(ShellScreen::Multiplayer),
                    chrome,
                );
            }
            // Manual: "After a multiplayer game there is a Standings button".
            spawn_push_btn(
                commands,
                btns,
                "Standings",
                "RANKING",
                ShellAction::Nav(ShellScreen::Standings),
                chrome,
            );
            spawn_push_btn(
                commands,
                btns,
                "Main Menu",
                "DYNADYNE",
                ShellAction::ExitToMainMenu,
                chrome,
            );
        }
        None => {
            commands.spawn((
                ChildOf(card),
                Text::new("No active debriefing."),
                TextFont {
                    font_size: FontSize::Px(13.0),
                    ..default()
                },
                TextColor(C_DIM),
            ));
        }
    }
}

/// Places of `smpstsbg.rim` and the two lists on it, from `standingswindow` in `result.ldl`.
fn render_standings_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    art: &mut ShellArtCache,
    vfs: &dyn i82_vfs::VfsProvider,
    images: &mut Assets<Image>,
    scale: f32,
) {
    let px = |v: f32| Val::Px(v * scale);
    let panel = commands
        .spawn((
            ChildOf(parent),
            BackgroundColor(C_CRT_BG),
            Node {
                width: px(426.0),
                height: px(462.0),
                flex_shrink: 0.0,
                align_self: AlignSelf::Center,
                ..default()
            },
        ))
        .id();
    if let Some(image) = art.ensure("smpstsbg.rim", vfs, images) {
        commands.spawn((
            ChildOf(panel),
            ImageNode {
                image,
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
        ));
    }
    let mut text = |at: [f32; 3], size: f32, color: Color, line: String| {
        commands.spawn((
            ChildOf(panel),
            Node {
                position_type: PositionType::Absolute,
                left: px(at[0]),
                top: px(at[1]),
                width: px(at[2]),
                height: px(size * 1.4),
                overflow: Overflow::clip(),
                ..default()
            },
            children![(
                Text::new(line),
                TextFont {
                    font_size: FontSize::Px(size * scale),
                    ..default()
                },
                TextLayout::linebreak(LineBreak::NoWrap),
                TextColor(color),
            )],
        ));
    };
    text([165.0, 9.0, 200.0], 17.0, C_AMBER, "Standings".into());
    let me = shell.player_name.trim();
    let ranked = || shell.standings.iter().enumerate();
    let lists = [
        (
            "The Best".to_string(),
            35.0,
            7,
            ranked().collect::<Vec<_>>(),
        ),
        (
            format!("{me}'s Standings"),
            225.0,
            8,
            ranked().filter(|(_, s)| s.name == me).collect(),
        ),
    ];
    for (title, top, lines, rows) in lists {
        text([35.0, top, 356.0], 12.0, C_MINT, title);
        let columns = [(36.0, 33.0), (74.0, 116.0), (196.0, 132.0), (333.0, 58.0)];
        for ((x, w), head) in columns.into_iter().zip(["Rank", "Name", "Make", "Skill"]) {
            text([x, top + 21.0, w], 11.0, C_RETAIL_LABEL, head.into());
        }
        if rows.is_empty() {
            // Two lines, so that it stays inside the Name column.
            for (y, hint) in [(43.0, "Finish a match"), (61.0, "to get in here")] {
                text([74.0, top + y, 116.0], 11.0, C_DIM, hint.into());
            }
        }
        for (line, (rank, row)) in rows.into_iter().take(lines).enumerate() {
            let y = top + 43.0 + 18.0 * line as f32;
            let color = if row.name == me { C_AMBER } else { C_PHOSPHOR };
            let cells = [
                (rank + 1).to_string(),
                row.name.clone(),
                row.make.clone(),
                format!("{:.0}", row.skill),
            ];
            for ((x, w), cell) in columns.into_iter().zip(cells) {
                text([x, y, w], 11.0, color, cell);
            }
        }
    }
}

fn on_off(v: bool) -> &'static str {
    if v { "ON" } else { "OFF" }
}

fn spawn_push_btn(
    commands: &mut Commands,
    parent: Entity,
    label: &str,
    sublabel: &str,
    action: ShellAction,
    chrome: &ShellChromeSprites,
) {
    spawn_push_btn_with_icon(commands, parent, label, sublabel, None, action, chrome);
}

fn spawn_push_btn_with_icon(
    commands: &mut Commands,
    parent: Entity,
    label: &str,
    sublabel: &str,
    icon: Option<Handle<Image>>,
    action: ShellAction,
    _chrome: &ShellChromeSprites,
) {
    let normal_bg = Color::srgba(0.055, 0.095, 0.14, 0.94);
    let hover_bg = Color::srgba(0.10, 0.18, 0.25, 0.98);
    let normal_bd = Color::srgba(0.24, 0.42, 0.56, 0.78);
    let btn = commands
        .spawn((
            ChildOf(parent),
            action,
            ShellHoverBg {
                normal: normal_bg,
                hover: hover_bg,
                border_normal: normal_bd,
                border_hover: C_AMBER,
            },
            BackgroundColor(normal_bg),
            BorderColor::all(normal_bd),
            Node {
                width: Val::Percent(100.0),
                border: UiRect::all(Val::Px(1.0)),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                ..default()
            },
        ))
        .id();
    let left_group = commands
        .spawn((
            ChildOf(btn),
            Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                // Here and not on the button, which may then not shrink below its text.
                min_height: Val::Px(20.0),
                min_width: Val::Px(0.0),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(left_group),
        BackgroundColor(C_AMBER),
        Node {
            width: Val::Px(4.0),
            height: Val::Px(14.0),
            flex_shrink: 0.0,
            ..default()
        },
    ));
    if let Some(h) = icon {
        commands.spawn((
            ChildOf(left_group),
            ImageNode::new(h),
            Node {
                width: Val::Px(26.0),
                height: Val::Px(20.0),
                flex_shrink: 0.0,
                ..default()
            },
        ));
    }
    commands.spawn((
        ChildOf(left_group),
        Text::new(label.to_string()),
        TextFont {
            font_size: FontSize::Px(12.0),
            ..default()
        },
        TextColor(C_PHOSPHOR),
    ));
    if !sublabel.is_empty() {
        let is_on = matches!(sublabel, "ON" | "ENABLED" | "CUSTOM ON");
        commands.spawn((
            ChildOf(btn),
            BackgroundColor(if is_on {
                Color::srgba(0.05, 0.24, 0.10, 0.90)
            } else {
                Color::srgba(0.02, 0.04, 0.07, 0.85)
            }),
            BorderColor::all(if is_on {
                C_RETAIL_GREEN
            } else {
                Color::srgba(0.32, 0.48, 0.62, 0.55)
            }),
            Node {
                padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_shrink: 0.0,
                ..default()
            },
            children![(
                Text::new(sublabel.to_string()),
                TextFont {
                    font_size: FontSize::Px(9.5),
                    ..default()
                },
                TextColor(if is_on { C_RETAIL_GREEN } else { C_AMBER }),
            )],
        ));
    }
}

fn spawn_dropdown_row(
    commands: &mut Commands,
    parent: Entity,
    label: &str,
    value: &str,
    id: DropdownId,
    is_open: bool,
) {
    let normal_bg = if is_open {
        Color::srgba(0.09, 0.18, 0.24, 0.98)
    } else {
        Color::srgba(0.045, 0.085, 0.125, 0.95)
    };
    let hover_bg = Color::srgba(0.09, 0.17, 0.24, 0.98);
    let normal_bd = if is_open { C_AMBER } else { C_CRT_BORDER };
    let row = commands
        .spawn((
            ChildOf(parent),
            ShellAction::ToggleDropdown(id),
            ShellHoverBg {
                normal: normal_bg,
                hover: hover_bg,
                border_normal: normal_bd,
                border_hover: C_AMBER,
            },
            BackgroundColor(normal_bg),
            BorderColor::all(normal_bd),
            Node {
                width: Val::Percent(100.0),
                min_height: Val::Px(34.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(row),
        Text::new(label.to_string()),
        TextFont {
            font_size: FontSize::Px(10.5),
            ..default()
        },
        TextColor(C_AMBER),
    ));
    let right = commands
        .spawn((
            ChildOf(row),
            Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(right),
        Text::new(value.to_string()),
        TextFont {
            font_size: FontSize::Px(12.0),
            ..default()
        },
        TextColor(C_PHOSPHOR),
    ));
    commands.spawn((
        ChildOf(right),
        BackgroundColor(Color::srgba(0.02, 0.05, 0.08, 0.90)),
        BorderColor::all(if is_open { C_AMBER } else { C_CRT_BORDER }),
        Node {
            padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
            border: UiRect::all(Val::Px(1.0)),
            flex_shrink: 0.0,
            ..default()
        },
        children![(
            Text::new(if is_open { "^" } else { "v" }),
            TextFont {
                font_size: FontSize::Px(10.5),
                ..default()
            },
            TextColor(C_RETAIL_GREEN),
        )],
    ));
}

fn render_dropdown_overlay(
    commands: &mut Commands,
    parent: Entity,
    dd: DropdownId,
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    vp: Option<ViewportLayout>,
) {
    let mobile = vp.is_some();
    // A phone on its side has room for five rows.
    let wide_phone = vp.is_some_and(|v| !v.portrait);
    let (title, options, selected_idx, two_cols): (String, Vec<String>, usize, bool) = match dd {
        DropdownId::IaArena | DropdownId::HostArena => {
            let arenas = shell.available_arenas(catalog);
            let sel = if dd == DropdownId::IaArena {
                shell.ia_arena_idx
            } else {
                shell.host_arena_idx
            };
            (
                format!("SELECT ARENA ({})", arenas.len()),
                arenas.into_iter().map(|(_, lbl)| lbl).collect(),
                sel,
                !mobile,
            )
        }
        DropdownId::IaMode | DropdownId::HostMode => {
            let (modes, sel) = if dd == DropdownId::IaMode {
                (ALL_GAME_MODES, shell.ia_mode_idx)
            } else {
                (ONLINE_GAME_MODES, shell.host_mode_idx)
            };
            (
                "SELECT GAME MODE".to_string(),
                modes.iter().map(|m| m.label().to_string()).collect(),
                sel,
                false,
            )
        }
        DropdownId::IaVehicle => {
            let vehicles = shell.available_vehicles(catalog);
            (
                format!("SELECT VEHICLE ({})", vehicles.len()),
                vehicles
                    .into_iter()
                    .map(|v| format!("{}  [{}]", v.name, v.class))
                    .collect(),
                shell.ia_vehicle_idx,
                !mobile,
            )
        }
        DropdownId::IaBots | DropdownId::HostBots => {
            let sel = if dd == DropdownId::IaBots {
                shell.ia_bots
            } else {
                shell.host_ai_bots as usize
            };
            (
                "SELECT AI BOT COUNT".to_string(),
                (0..=7)
                    .map(|n| {
                        if n == 0 {
                            "0 Bots (Solo)".to_string()
                        } else {
                            format!("{n} AI Drivers")
                        }
                    })
                    .collect(),
                sel,
                false,
            )
        }
        DropdownId::IaSkill | DropdownId::HostSkill => {
            let sel = if dd == DropdownId::IaSkill {
                shell.ia_skill as usize
            } else {
                shell.host_ai_skill as usize
            };
            (
                "SELECT AI SKILL".to_string(),
                vec!["Easy".into(), "Medium".into(), "Hard".into()],
                sel,
                false,
            )
        }
        DropdownId::IaTime => {
            let sel = HOST_TIMES
                .iter()
                .position(|&t| t == shell.ia_time_limit_min)
                .unwrap_or(0);
            (
                "SELECT TIME LIMIT".to_string(),
                HOST_TIMES
                    .iter()
                    .map(|&t| {
                        if t == 0 {
                            "Unlimited".into()
                        } else {
                            format!("{t} Minutes")
                        }
                    })
                    .collect(),
                sel,
                false,
            )
        }
        DropdownId::IaCondition => {
            let sel = SCORE_LIMITS
                .iter()
                .position(|&s| s == shell.ia_condition_limit)
                .unwrap_or(0);
            (
                "SELECT SCORE LIMIT".to_string(),
                SCORE_LIMITS
                    .iter()
                    .map(|&s| {
                        if s == 0 {
                            "Unlimited".into()
                        } else {
                            score_limit_label(
                                ALL_GAME_MODES[shell.ia_mode_idx % ALL_GAME_MODES.len()],
                                s,
                            )
                        }
                    })
                    .collect(),
                sel,
                false,
            )
        }
        DropdownId::HostMaxPlayers => {
            const MAXP: [usize; 4] = [2, 4, 6, 8];
            let sel = MAXP
                .iter()
                .position(|&p| p == shell.host_max_players)
                .unwrap_or(3);
            (
                "SELECT MAX PLAYERS".to_string(),
                MAXP.iter().map(|&p| format!("{p} Players")).collect(),
                sel,
                false,
            )
        }
        DropdownId::HostWeight => (
            "SELECT MAX WEIGHT CLASS".to_string(),
            WEIGHT_CLASS_LIMITS
                .iter()
                .map(|(_, lbl)| (*lbl).to_string())
                .collect(),
            shell.host_max_weight_idx,
            false,
        ),
        DropdownId::HostBudget => {
            let sel = HOST_BUDGETS
                .iter()
                .position(|&b| b == shell.host_max_value)
                .unwrap_or(0);
            (
                "SELECT MAX VEHICLE BUDGET".to_string(),
                HOST_BUDGETS
                    .iter()
                    .map(|&b| {
                        if b == 0 {
                            "Unlimited".into()
                        } else {
                            format!("${b}")
                        }
                    })
                    .collect(),
                sel,
                false,
            )
        }
        DropdownId::HostTime => {
            let sel = HOST_TIMES
                .iter()
                .position(|&t| t == shell.host_time_limit_min)
                .unwrap_or(0);
            (
                "SELECT MATCH TIME LIMIT".to_string(),
                HOST_TIMES
                    .iter()
                    .map(|&t| {
                        if t == 0 {
                            "Unlimited".into()
                        } else {
                            format!("{t} Minutes")
                        }
                    })
                    .collect(),
                sel,
                false,
            )
        }
        DropdownId::HostCondition => {
            let sel = SCORE_LIMITS
                .iter()
                .position(|&s| s == shell.host_condition_limit)
                .unwrap_or(0);
            (
                "SELECT SCORE / LAP LIMIT".to_string(),
                SCORE_LIMITS
                    .iter()
                    .map(|&s| {
                        if s == 0 {
                            "Unlimited".into()
                        } else {
                            score_limit_label(
                                ONLINE_GAME_MODES[shell.host_mode_idx % ONLINE_GAME_MODES.len()],
                                s,
                            )
                        }
                    })
                    .collect(),
                sel,
                false,
            )
        }
        DropdownId::HostPotato => {
            let sel = HOST_POTATO_TIMES
                .iter()
                .position(|&p| p == shell.host_potato_timer_sec)
                .unwrap_or(2);
            (
                "SELECT HOT POTATO TIMER".to_string(),
                HOST_POTATO_TIMES
                    .iter()
                    .map(|&p| format!("{p} Seconds"))
                    .collect(),
                sel,
                false,
            )
        }
    };

    let two_cols = if mobile {
        wide_phone
    } else {
        two_cols || options.len() > 10
    };
    let backdrop = commands
        .spawn((
            ChildOf(parent),
            ShellModalLayer,
            ShellAction::CloseDropdown,
            BackgroundColor(Color::srgba(0.0, 0.01, 0.02, 0.72)),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                top: Val::Px(0.0),
                bottom: Val::Px(0.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: UiRect::all(Val::Px(if mobile { 12.0 } else { 42.0 })),
                ..default()
            },
        ))
        .id();

    let card = commands
        .spawn((
            ChildOf(backdrop),
            BackgroundColor(Color::srgba(0.035, 0.065, 0.10, 0.99)),
            BorderColor::all(C_AMBER),
            Node {
                width: Val::Px(if two_cols {
                    680.0
                } else if mobile {
                    350.0
                } else {
                    400.0
                }),
                max_width: Val::Percent(96.0),
                padding: UiRect::all(Val::Px(12.0)),
                border: UiRect::all(Val::Px(2.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(8.0),
                ..default()
            },
        ))
        .id();

    let hdr = commands
        .spawn((
            ChildOf(card),
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(hdr),
        Text::new(title),
        TextFont {
            font_size: FontSize::Px(13.0),
            ..default()
        },
        TextColor(C_AMBER),
    ));
    commands.spawn((
        ChildOf(hdr),
        ShellModalLayer,
        ShellAction::CloseDropdown,
        BackgroundColor(Color::srgba(0.24, 0.06, 0.06, 0.92)),
        BorderColor::all(C_RED),
        Node {
            padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        children![(
            Text::new("CLOSE [ESC]"),
            TextFont {
                font_size: FontSize::Px(10.5),
                ..default()
            },
            TextColor(C_RED),
        )],
    ));

    let per_page = if mobile { 10usize } else { 16usize };
    let total_pages = options.len().div_ceil(per_page).max(1);
    let page = shell.dropdown_page.min(total_pages - 1);

    let list_grid = commands
        .spawn((
            ChildOf(card),
            Node {
                width: Val::Percent(100.0),
                display: Display::Grid,
                grid_template_columns: if two_cols {
                    vec![GridTrack::flex(1.0), GridTrack::flex(1.0)]
                } else {
                    vec![GridTrack::flex(1.0)]
                },
                row_gap: Val::Px(5.0),
                column_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .id();

    for (idx, opt_label) in options
        .iter()
        .enumerate()
        .skip(page * per_page)
        .take(per_page)
    {
        let is_sel = idx == selected_idx;
        let normal_bg = if is_sel {
            Color::srgba(0.06, 0.24, 0.12, 0.96)
        } else {
            Color::srgba(0.055, 0.095, 0.14, 0.95)
        };
        let hover_bg = Color::srgba(0.11, 0.22, 0.30, 0.98);
        let normal_bd = if is_sel {
            C_RETAIL_GREEN
        } else {
            Color::srgba(0.24, 0.40, 0.54, 0.72)
        };
        let item = commands
            .spawn((
                ChildOf(list_grid),
                ShellModalLayer,
                ShellAction::SelectDropdownOption(dd, idx),
                ShellHoverBg {
                    normal: normal_bg,
                    hover: hover_bg,
                    border_normal: normal_bd,
                    border_hover: C_AMBER,
                },
                BackgroundColor(normal_bg),
                BorderColor::all(normal_bd),
                Node {
                    width: Val::Percent(100.0),
                    min_height: Val::Px(if mobile { 38.0 } else { 30.0 }),
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(item),
            Text::new(opt_label.clone()),
            TextFont {
                font_size: FontSize::Px(if mobile { 13.0 } else { 11.5 }),
                ..default()
            },
            TextColor(if is_sel { C_RETAIL_GREEN } else { C_PHOSPHOR }),
        ));
        if is_sel {
            commands.spawn((
                ChildOf(item),
                Text::new("ACTIVE"),
                TextFont {
                    font_size: FontSize::Px(9.5),
                    ..default()
                },
                TextColor(C_RETAIL_GREEN),
            ));
        }
    }

    if total_pages > 1 {
        let foot = commands
            .spawn((
                ChildOf(card),
                Node {
                    width: Val::Percent(100.0),
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    ..default()
                },
            ))
            .id();
        for (lbl, delta) in [("< PREV PAGE", total_pages - 1), ("NEXT PAGE >", 1)] {
            if lbl.starts_with('N') {
                commands.spawn((
                    ChildOf(foot),
                    Text::new(format!("Page {} of {total_pages}", page + 1)),
                    TextFont {
                        font_size: FontSize::Px(11.0),
                        ..default()
                    },
                    TextColor(C_DIM),
                ));
            }
            commands.spawn((
                ChildOf(foot),
                ShellModalLayer,
                ShellAction::DropdownPage((page + delta) % total_pages),
                BackgroundColor(Color::srgba(0.06, 0.12, 0.18, 0.95)),
                BorderColor::all(C_CRT_BORDER),
                Node {
                    padding: UiRect::axes(Val::Px(12.0), Val::Px(6.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                children![(
                    Text::new(lbl),
                    TextFont {
                        font_size: FontSize::Px(11.0),
                        ..default()
                    },
                    TextColor(C_AMBER),
                )],
            ));
        }
    }
}

fn spawn_small_btn(
    commands: &mut Commands,
    parent: Entity,
    label: &str,
    action: ShellAction,
    text_color: Color,
    _chrome: &ShellChromeSprites,
) -> Entity {
    let normal_bg = Color::srgba(0.06, 0.11, 0.16, 0.95);
    let hover_bg = Color::srgba(0.12, 0.22, 0.30, 0.98);
    let normal_bd = Color::srgba(0.28, 0.48, 0.62, 0.85);
    let btn = commands
        .spawn((
            ChildOf(parent),
            action,
            ShellHoverBg {
                normal: normal_bg,
                hover: hover_bg,
                border_normal: normal_bd,
                border_hover: C_AMBER,
            },
            BackgroundColor(normal_bg),
            BorderColor::all(normal_bd),
            Node {
                height: Val::Px(26.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(2.0)),
                border: UiRect::all(Val::Px(1.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(btn),
        Text::new(label.to_string()),
        TextFont {
            font_size: FontSize::Px(11.0),
            ..default()
        },
        TextColor(text_color),
    ));
    btn
}

fn spawn_cycle_row(
    commands: &mut Commands,
    parent: Entity,
    label: &str,
    value: &str,
    prev: ShellAction,
    next: ShellAction,
    chrome: &ShellChromeSprites,
) {
    spawn_setting_row(
        commands,
        parent,
        label,
        value,
        None,
        170.0,
        [prev, next],
        chrome,
    );
}

fn spawn_volume_row(
    commands: &mut Commands,
    parent: Entity,
    label: &str,
    percent: u32,
    prev: ShellAction,
    next: ShellAction,
    chrome: &ShellChromeSprites,
) {
    let lit = (percent as f32 / 10.0).round() as usize;
    let lamps = chrome.lamps.get(lit).cloned();
    let value = format!("{percent}%");
    let width = if lamps.is_some() { 36.0 } else { 170.0 };
    spawn_setting_row(
        commands,
        parent,
        label,
        &value,
        lamps,
        width,
        [prev, next],
        chrome,
    );
}

#[allow(clippy::too_many_arguments)]
fn spawn_setting_row(
    commands: &mut Commands,
    parent: Entity,
    label: &str,
    value: &str,
    lamps: Option<Handle<Image>>,
    value_width: f32,
    [prev, next]: [ShellAction; 2],
    chrome: &ShellChromeSprites,
) {
    let row = commands
        .spawn((
            ChildOf(parent),
            BackgroundColor(C_CRT_BG),
            BorderColor::all(C_CRT_BORDER),
            Node {
                width: Val::Percent(100.0),
                padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
                border: UiRect::all(Val::Px(1.0)),
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(row),
        Text::new(label.to_string()),
        TextFont {
            font_size: FontSize::Px(11.0),
            ..default()
        },
        TextColor(C_AMBER),
    ));
    let ctrls = commands
        .spawn((
            ChildOf(row),
            Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(5.0),
                ..default()
            },
        ))
        .id();
    spawn_small_btn(commands, ctrls, "<", prev, C_PHOSPHOR, chrome);
    if let Some(image) = lamps {
        commands.spawn((
            ChildOf(ctrls),
            ImageNode::new(image),
            Node {
                width: Val::Px(129.0),
                height: Val::Px(15.0),
                ..default()
            },
        ));
    }
    commands.spawn((
        ChildOf(ctrls),
        Text::new(value.to_string()),
        TextFont {
            font_size: FontSize::Px(11.5),
            ..default()
        },
        TextColor(C_PHOSPHOR),
        Node {
            min_width: Val::Px(value_width),
            justify_content: JustifyContent::Center,
            ..default()
        },
    ));
    spawn_small_btn(commands, ctrls, ">", next, C_PHOSPHOR, chrome);
}

fn spawn_text_field(
    commands: &mut Commands,
    parent: Entity,
    label: &str,
    value: &str,
    field: TextFieldId,
    focused: bool,
) {
    let btn = commands
        .spawn((
            ChildOf(parent),
            ShellAction::FocusField(field),
            BackgroundColor(if focused {
                Color::srgba(0.08, 0.16, 0.12, 0.96)
            } else {
                C_CRT_BG
            }),
            BorderColor::all(if focused { C_AMBER } else { C_CRT_BORDER }),
            Node {
                flex_grow: 1.0,
                // A long name without spaces must not push its neighbours out of the row.
                min_width: Val::Px(0.0),
                overflow: Overflow::clip(),
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(btn),
        Text::new(label.to_string()),
        TextFont {
            font_size: FontSize::Px(10.5),
            ..default()
        },
        TextColor(C_AMBER),
    ));
    let is_secret = matches!(field, TextFieldId::HostPassword | TextFieldId::JoinPassword);
    let text = if is_secret {
        "*".repeat(value.chars().count().min(16))
    } else {
        value.to_string()
    };
    let shown = if focused {
        format!("{text}_")
    } else if value.is_empty() {
        "(click to type)".to_string()
    } else {
        text
    };
    commands.spawn((
        ChildOf(btn),
        Text::new(shown),
        TextFont {
            font_size: FontSize::Px(11.5),
            ..default()
        },
        TextColor(if focused { C_MINT } else { C_PHOSPHOR }),
    ));
}

/// A limit in what the mode counts. Scored multiplies it by 800, as the original does.
fn score_limit_label(mode: GameMode, limit: u32) -> String {
    let (one, many) = match mode {
        GameMode::Scored => {
            let dollars = limit * 800;
            return match dollars / 1000 {
                0 => format!("${dollars}"),
                thousands => format!("${thousands},{:03}", dollars % 1000),
            };
        }
        GameMode::KillFest => ("kill", "kills"),
        GameMode::HotPotato => ("win", "wins"),
        GameMode::CaptureTheTrout => ("catch", "catches"),
        GameMode::Race => ("lap", "laps"),
    };
    format!("{limit} {}", if limit == 1 { one } else { many })
}

#[cfg(test)]
#[test]
fn wave247_score_limits_say_what_they_count() {
    assert_eq!(score_limit_label(GameMode::Scored, 10), "$8,000");
    assert_eq!(score_limit_label(GameMode::Scored, 1), "$800");
    assert_eq!(score_limit_label(GameMode::Scored, 2), "$1,600");
    assert_eq!(score_limit_label(GameMode::KillFest, 1), "1 kill");
    assert_eq!(score_limit_label(GameMode::Race, 5), "5 laps");
}

#[cfg(test)]
mod pad_tests {
    use super::*;

    #[test]
    fn the_pad_goes_to_the_nearest_button_in_its_direction() {
        let buttons = [(10., 10.), (10., 50.), (200., 12.), (30., 90.)].map(Vec2::from);
        let go = |from: usize, step| next_button(buttons[from], step, buttons.into_iter());
        assert_eq!(go(0, Vec2::Y), Some(buttons[1]));
        assert_eq!(go(0, Vec2::X), Some(buttons[2]));
        assert_eq!(go(1, Vec2::Y), Some(buttons[3]));
        assert_eq!(go(0, Vec2::NEG_Y), None);
    }
}
