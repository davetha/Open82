use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use i82_audio::I82AudioBank;
use i82_render::I82RenderConfig;
use i82_sim::catalog::{LOST_ORPHAN_MODELS, LOST_VEHICLES, TRAINING_MISSIONS, TRIP_MISSIONS};
use i82_ui::{HudDisplayOptions, LensFlareOverlayState};

use crate::shell::art::ShellArtCache;
use crate::shell::garage::{
    cell_occupant_map, cell_usable, find_weapon, grid_for_vehicle, grid_plate_rim,
    part_allowed_in_space, weapons_with_lost,
};
use crate::shell::net::ShellNetClient;
use crate::shell::state::{
    ALL_GAME_MODES, GraphicsPreset, KEYBIND_LABELS, RETAIL_RESTRICT_FLAGS, ShellCatalogRes,
    ShellScreen, ShellState, TextFieldId, WEIGHT_CLASS_LIMITS, get_keybind,
};
use crate::{ActiveVfs, RearViewMirrorEnabled};

#[derive(Resource, Default)]
pub struct PendingShellActions {
    pub actions: Vec<ShellAction>,
    pub last_hovered: Option<Entity>,
    pub hover_entered: bool,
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
}

impl ShellChromeSprites {
    fn resolve(
        art: &mut ShellArtCache,
        vfs: &dyn i82_vfs::VfsProvider,
        images: &mut Assets<Image>,
    ) -> Self {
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

#[derive(Component)]
pub struct ShellUiRoot;

#[derive(Component)]
pub struct ShellUiContent;

#[derive(Component)]
pub struct ShellChatBarRoot;

#[derive(Component, Clone, Debug)]
pub enum ShellAction {
    Nav(ShellScreen),
    ResumeOrQuickDrive,
    RestartCurrent,
    ExitToMainMenu,
    LaunchTrip(&'static str),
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
    CycleCustomBotLevel(usize, i32),
    FocusField(TextFieldId),
    MpRefreshRooms,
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
    HostCycleSkill(i32),
    HostCycleWeightClass(i32),
    HostCycleMaxValue(i32),
    HostToggleRestrict(&'static str),
    HostToggleSyncLaunch,
    HostCreateAndJoin,
    GarageSelectSpace(usize),
    GarageSetPartFilter(u8),
    GarageSelectPart(usize),
    GaragePartPage(i32),
    GarageCycleVariant(i32),
    GarageClickCell(u32, u32),
    GarageAutoPlaceSelected,
    GarageClearSpace,
    GarageRestoreStock,
    GarageSaveVdf,
    GarageCycleUpgrade(u8, i32),
    GarageEquipAndDrive,
    ChassisSetClassFilter(usize),
    ChassisPage(i32),
    ChassisSelectVehicle(String),
    RepaintSelect(String),
    LostToggleMaster,
    LostLaunchVehicle(&'static str),
    LostLaunchOrphanVault,
    LostPlayAudioClip(String),
    LostAudioPage(i32),
    OptionsSetTab(u8),
    OptionsCyclePreset,
    OptionsToggleRealism(u32),
    OptionsToggleFog,
    OptionsToggleMirror,
    OptionsToggleCarShine,
    OptionsToggleWaterReflections,
    OptionsToggleLensFlares,
    OptionsToggleHudHelpers,
    OptionsToggleMute,
    OptionsCycleSfxVol(i32),
    OptionsCycleMusicVol(i32),
    OptionsToggleProfanityVo,
    OptionsTestPoetry,
    OptionsStartRebind(&'static str),
    OptionsResetKeybinds,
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

#[allow(clippy::type_complexity)]
pub fn shell_pointer_hit_test_system(
    shell: Option<Res<ShellState>>,
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    mut pending: ResMut<PendingShellActions>,
    mut buttons: Query<(
        Entity,
        &ComputedNode,
        &UiGlobalTransform,
        &ShellAction,
        Option<&ShellSpriteButton>,
        Option<&mut ImageNode>,
    )>,
) {
    if !shell.as_deref().is_some_and(|s| s.open) {
        return;
    }
    let Ok(win) = window_q.single() else {
        return;
    };
    let touch_pos = touches
        .iter_just_pressed()
        .next()
        .map(|t| t.position() * win.scale_factor());
    let phys_pos = touch_pos.or_else(|| win.physical_cursor_position());
    let clicked = mouse.just_pressed(MouseButton::Left) || touch_pos.is_some();
    let held = mouse.pressed(MouseButton::Left);

    let mut fired = false;
    let mut now_hovered: Option<Entity> = None;
    for (ent, computed, transform, action, sprite_btn, maybe_img) in &mut buttons {
        let inside = phys_pos.is_some_and(|pt| computed.contains_point(*transform, pt));
        if inside && now_hovered.is_none() {
            now_hovered = Some(ent);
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
        if clicked && inside && !fired {
            pending.actions.push(action.clone());
            fired = true;
        }
    }
    if now_hovered.is_some() && now_hovered != pending.last_hovered {
        pending.hover_entered = true;
    }
    pending.last_hovered = now_hovered;
}

pub fn spawn_shell_root(commands: &mut Commands, start_open: bool, bg_img: Handle<Image>) {
    let root = commands
        .spawn((
            ShellUiRoot,
            GlobalZIndex(220),
            BackgroundColor(Color::srgba(0.01, 0.02, 0.04, 0.98)),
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
            ImageNode {
                image: bg_img,
                color: Color::WHITE,
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            BackgroundColor(Color::srgb(0.07, 0.14, 0.22)),
            BorderColor::all(Color::srgb(0.24, 0.40, 0.55)),
            Node {
                width: Val::Px(960.0),
                max_width: Val::Percent(98.0),
                height: Val::Px(690.0),
                max_height: Val::Percent(96.0),
                border: UiRect::all(Val::Px(3.0)),
                padding: UiRect {
                    left: Val::Px(18.0),
                    right: Val::Px(18.0),
                    top: Val::Px(12.0),
                    bottom: Val::Px(6.0),
                },
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .id();

    commands.spawn((
        ChildOf(console),
        ShellUiContent,
        Node {
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::SpaceBetween,
            row_gap: Val::Px(6.0),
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
            bottom: Val::Px(84.0),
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
    mut root_q: Query<
        (&mut Node, Option<&Children>),
        (With<ShellUiRoot>, Without<ShellChatBarRoot>),
    >,
    mut chat_q: Query<
        (Entity, &mut Node, Option<&Children>),
        (With<ShellChatBarRoot>, Without<ShellUiRoot>),
    >,
    mut img_q: Query<&mut ImageNode>,
    content_q: Query<
        (Entity, Option<&Children>),
        (With<ShellUiContent>, Without<ShellChatBarRoot>),
    >,
) {
    let Some(shell) = shell.as_deref_mut() else {
        return;
    };
    if art.loaded_any_new {
        art.loaded_any_new = false;
        shell.dirty = true;
    }
    if !shell.dirty {
        return;
    }
    shell.dirty = false;

    if let Ok((chat_ent, mut chat_node, maybe_chat_children)) = chat_q.single_mut() {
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
                Text::new(format!("{chan_lbl} (Tab=Channel):")),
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

    if let Ok((mut root_node, maybe_children)) = root_q.single_mut() {
        let show_overlay = shell.open || shell.loading_level.is_some();
        root_node.display = if show_overlay {
            Display::Flex
        } else {
            Display::None
        };
        if let Some(children) = maybe_children
            && let Some(&console_ent) = children.first()
            && let Ok(mut img) = img_q.get_mut(console_ent)
            && let Some(bg) = art.ensure("smannbg.rim", vfs.provider.as_ref(), &mut images)
        {
            img.image = bg;
        }
    }

    let Ok((content_entity, maybe_children)) = content_q.single() else {
        return;
    };
    if let Some(children) = maybe_children {
        for child in children.iter() {
            commands.entity(child).despawn();
        }
    }
    if !shell.open {
        if let Some(lvl) = &shell.loading_level {
            let load1 = art.ensure("logload1.bmp", vfs.provider.as_ref(), &mut images);
            let load2 = art.ensure("logload2.bmp", vfs.provider.as_ref(), &mut images);
            let redbar = art.ensure("redbar.tga", vfs.provider.as_ref(), &mut images);
            let box_ent = commands
                .spawn((
                    ChildOf(content_entity),
                    BackgroundColor(Color::srgba(0.01, 0.02, 0.05, 0.94)),
                    BorderColor::all(C_AMBER),
                    Node {
                        width: Val::Percent(100.0),
                        flex_grow: 1.0,
                        border: UiRect::all(Val::Px(2.0)),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(14.0),
                        ..default()
                    },
                ))
                .id();
            if let (Some(l1), Some(l2)) = (load1, load2) {
                let splash_row = commands
                    .spawn((
                        ChildOf(box_ent),
                        Node {
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            ..default()
                        },
                    ))
                    .id();
                for img in [l1, l2] {
                    commands.spawn((
                        ChildOf(splash_row),
                        ImageNode::new(img),
                        Node {
                            width: Val::Px(256.0),
                            height: Val::Px(256.0),
                            ..default()
                        },
                    ));
                }
            }
            commands.spawn((
                ChildOf(box_ent),
                Text::new(format!(
                    "DYNADYNE 8200  -  LOADING ARENA {}",
                    lvl.to_ascii_uppercase()
                )),
                TextFont {
                    font_size: FontSize::Px(18.0),
                    ..default()
                },
                TextColor(C_AMBER),
            ));
            let bar_frame = commands
                .spawn((
                    ChildOf(box_ent),
                    BackgroundColor(Color::srgba(0.05, 0.08, 0.12, 0.95)),
                    BorderColor::all(C_AMBER),
                    Node {
                        width: Val::Px(420.0),
                        height: Val::Px(18.0),
                        padding: UiRect::all(Val::Px(2.0)),
                        border: UiRect::all(Val::Px(1.5)),
                        ..default()
                    },
                ))
                .id();
            if let Some(rb) = redbar {
                commands.spawn((
                    ChildOf(bar_frame),
                    ImageNode {
                        image: rb,
                        color: Color::WHITE,
                        image_mode: NodeImageMode::Stretch,
                        ..default()
                    },
                    Node {
                        width: Val::Percent(72.0),
                        height: Val::Percent(100.0),
                        ..default()
                    },
                ));
            }
            commands.spawn((
                ChildOf(box_ent),
                Text::new("Streaming original 1999 terrain, vehicles, weapons, and HUD assets..."),
                TextFont {
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextColor(C_MINT),
            ));
        }
        return;
    }

    let chrome = ShellChromeSprites::resolve(&mut art, vfs.provider.as_ref(), &mut images);

    if shell.has_launched_game {
        render_pause_strip(&mut commands, content_entity, shell, &chrome);
    }

    let sub_bg_name = match shell.screen {
        ShellScreen::Main => None,
        ShellScreen::Trip | ShellScreen::Training => Some("stropbg1.rim"),
        ShellScreen::InstantAction => Some("siaaibg2.rim"),
        ShellScreen::Multiplayer | ShellScreen::HostMp => Some("smplbybg.rim"),
        ShellScreen::Garage => Some("svcwbg01.rim"),
        ShellScreen::Chassis | ShellScreen::Repaint => Some("sgvcrp01.rim"),
        ShellScreen::Options => Some("sopwnbg1.rim"),
        ShellScreen::LostFeatures => Some("siaaibg2.rim"),
        ShellScreen::Credits => Some("socredit.rim"),
        ShellScreen::MatchResult => Some("smplbybg.rim"),
    };

    let upper_bay = if let Some(rim_name) = sub_bg_name {
        let rim = art
            .ensure(rim_name, vfs.provider.as_ref(), &mut images)
            .unwrap_or_default();
        commands
            .spawn((
                ChildOf(content_entity),
                ImageNode {
                    image: rim,
                    color: Color::WHITE,
                    image_mode: NodeImageMode::Stretch,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.03, 0.06, 0.10, 0.90)),
                Node {
                    width: Val::Percent(100.0),
                    flex_grow: 1.0,
                    padding: UiRect::all(Val::Px(14.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(7.0),
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id()
    } else {
        commands
            .spawn((
                ChildOf(content_entity),
                Node {
                    width: Val::Percent(100.0),
                    flex_grow: 1.0,
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(7.0),
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id()
    };

    render_header(&mut commands, upper_bay, shell);

    match shell.screen {
        ShellScreen::Main => render_main_screen(
            &mut commands,
            upper_bay,
            shell,
            &catalog,
            &mut art,
            vfs.provider.as_ref(),
            &mut images,
            &render_cfg,
            &net,
            &chrome,
        ),
        ShellScreen::Trip => render_trip_screen(&mut commands, upper_bay, &chrome),
        ShellScreen::Training => render_training_screen(&mut commands, upper_bay, &chrome),
        ShellScreen::InstantAction => {
            render_instant_action_screen(&mut commands, upper_bay, shell, &catalog, &chrome);
        }
        ShellScreen::Multiplayer => {
            render_multiplayer_screen(&mut commands, upper_bay, shell, &net, &chrome);
        }
        ShellScreen::HostMp => {
            render_host_mp_screen(&mut commands, upper_bay, shell, &catalog, &chrome);
        }
        ShellScreen::Garage => render_garage_screen(
            &mut commands,
            upper_bay,
            shell,
            &catalog,
            &mut art,
            vfs.provider.as_ref(),
            &mut images,
            &chrome,
        ),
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
            render_repaint_screen(&mut commands, upper_bay, shell, &catalog, &chrome);
        }
        ShellScreen::LostFeatures => {
            render_lost_features_screen(&mut commands, upper_bay, shell, &catalog, &chrome);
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
        ShellScreen::Credits => render_credits_screen(&mut commands, upper_bay),
        ShellScreen::MatchResult => {
            render_match_result_screen(&mut commands, upper_bay, shell, &chrome);
        }
    }

    if let Some(msg) = &shell.status_message {
        commands.spawn((
            ChildOf(upper_bay),
            BackgroundColor(Color::srgba(0.02, 0.08, 0.04, 0.94)),
            BorderColor::all(C_MINT),
            Node {
                width: Val::Percent(100.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                margin: UiRect::top(Val::Auto),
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

    render_bottom_hardware_keys(&mut commands, content_entity, shell, &chrome);
}

fn render_bottom_hardware_keys(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    chrome: &ShellChromeSprites,
) {
    let row = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                height: Val::Px(74.0),
                padding: UiRect {
                    left: Val::Percent(27.5),
                    right: Val::Percent(11.5),
                    top: Val::Px(4.0),
                    bottom: Val::Px(2.0),
                },
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::FlexEnd,
                column_gap: Val::Px(14.0),
                ..default()
            },
        ))
        .id();

    type KeySlot = (&'static str, ShellAction);
    let [k1, k2, k3, k4]: [KeySlot; 4] = match shell.screen {
        ShellScreen::Main => [
            (
                if shell.has_launched_game {
                    "RESUME"
                } else {
                    "QUICK DRIVE"
                },
                ShellAction::ResumeOrQuickDrive,
            ),
            ("GARAGE", ShellAction::Nav(ShellScreen::Garage)),
            ("MULTIPLAYER", ShellAction::Nav(ShellScreen::Multiplayer)),
            (
                "INSTANT ACTION",
                ShellAction::Nav(ShellScreen::InstantAction),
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
            ("CREATE ROOM", ShellAction::HostCreateAndJoin),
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
        _ => [
            ("MAIN MENU", ShellAction::Nav(ShellScreen::Main)),
            ("GARAGE", ShellAction::Nav(ShellScreen::Garage)),
            ("OPTIONS", ShellAction::Nav(ShellScreen::Options)),
            (
                if shell.has_launched_game {
                    "RESUME"
                } else {
                    "DRIVE NOW"
                },
                ShellAction::ResumeOrQuickDrive,
            ),
        ],
    };

    spawn_hardware_key(commands, row, k1.0, k1.1, KeyColor::Red, chrome);
    spawn_hardware_key(commands, row, k2.0, k2.1, KeyColor::Orange, chrome);
    spawn_hardware_key(commands, row, k3.0, k3.1, KeyColor::Blue, chrome);
    spawn_hardware_key(commands, row, k4.0, k4.1, KeyColor::Green, chrome);
}

fn spawn_hardware_key(
    commands: &mut Commands,
    parent: Entity,
    label: &str,
    action: ShellAction,
    color: KeyColor,
    chrome: &ShellChromeSprites,
) {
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
                flex_grow: 1.0,
                height: Val::Px(64.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(key),
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.45)),
        Node {
            padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
            margin: UiRect::bottom(Val::Px(8.0)),
            ..default()
        },
        children![(
            Text::new(label.to_string()),
            TextFont {
                font_size: FontSize::Px(10.5),
                ..default()
            },
            TextColor(Color::WHITE),
        )],
    ));
}

fn render_pause_strip(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    chrome: &ShellChromeSprites,
) {
    let bar = commands
        .spawn((
            ChildOf(parent),
            BackgroundColor(Color::srgba(0.05, 0.08, 0.12, 0.96)),
            BorderColor::all(Color::srgb(0.32, 0.48, 0.62)),
            Node {
                width: Val::Percent(100.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                border: UiRect::bottom(Val::Px(1.5)),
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
        Text::new(format!(
            "MISSION PAUSED  |  {} ({})",
            shell.active_level.to_ascii_uppercase(),
            shell.active_mode.label()
        )),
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
    spawn_small_btn(
        commands,
        btns,
        "Return To Game",
        ShellAction::ResumeOrQuickDrive,
        C_MINT,
        chrome,
    );
    spawn_small_btn(
        commands,
        btns,
        "Restart",
        ShellAction::RestartCurrent,
        C_AMBER,
        chrome,
    );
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
        "Exit Mission",
        ShellAction::ExitToMainMenu,
        C_RED,
        chrome,
    );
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
        ShellScreen::HostMp => "HOST MULTIPLAYER GAME",
        ShellScreen::Garage => "CUSTOMIZE CAR  -  TETRIS GARAGE",
        ShellScreen::Chassis => "PURCHASE CHASSIS SHOWROOM",
        ShellScreen::Repaint => "VEHICLE PAINT SHOP",
        ShellScreen::LostFeatures => "LOST FEATURES VAULT",
        ShellScreen::Options => "OPTIONS  -  GRAPHICS / AUDIO / 42 KEYS",
        ShellScreen::Credits => "INTERSTATE '82  -  CREDITS",
        ShellScreen::MatchResult => "DEBRIEFING  -  MISSION & MATCH RESULTS",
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
        "PRESS ANY KEY TO BIND (ESC CANCELS)"
    } else if shell.focused_field.is_some() {
        "TYPING TEXT - ENTER OR ESC"
    } else if shell.has_launched_game {
        "ESC: RETURN TO GAME"
    } else {
        "SELECT A GAME MODE TO LAUNCH"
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

#[allow(clippy::too_many_arguments)]
fn render_main_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    art: &mut ShellArtCache,
    vfs: &dyn i82_vfs::VfsProvider,
    images: &mut Assets<Image>,
    render_cfg: &I82RenderConfig,
    net: &ShellNetClient,
    chrome: &ShellChromeSprites,
) {
    let body = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(12.0),
                ..default()
            },
        ))
        .id();

    let bay_bg = art.ensure("smannwn.rim", vfs, images).unwrap_or_default();
    let left = commands
        .spawn((
            ChildOf(body),
            ImageNode {
                image: bay_bg,
                color: Color::WHITE,
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            Node {
                width: Val::Percent(47.0),
                padding: UiRect {
                    left: Val::Px(18.0),
                    right: Val::Px(18.0),
                    top: Val::Px(16.0),
                    bottom: Val::Px(16.0),
                },
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(5.0),
                ..default()
            },
        ))
        .id();

    spawn_push_btn(
        commands,
        left,
        "New Trip",
        "17 MISSIONS",
        ShellAction::LaunchTrip("t01"),
        chrome,
    );
    spawn_push_btn(
        commands,
        left,
        "Load Trip",
        "ALL MISSIONS",
        ShellAction::Nav(ShellScreen::Trip),
        chrome,
    );
    spawn_push_btn(
        commands,
        left,
        "Training",
        "TAPE 1 & 2",
        ShellAction::Nav(ShellScreen::Training),
        chrome,
    );
    spawn_push_btn(
        commands,
        left,
        "Instant Action",
        "34 MAPS",
        ShellAction::Nav(ShellScreen::InstantAction),
        chrome,
    );
    spawn_push_btn(
        commands,
        left,
        "Multiplayer",
        if net.ws_connected { "IN ROOM" } else { "V-NET" },
        ShellAction::Nav(ShellScreen::Multiplayer),
        chrome,
    );
    spawn_push_btn(
        commands,
        left,
        "Options",
        GraphicsPreset::from_config(render_cfg).short_label(),
        ShellAction::Nav(ShellScreen::Options),
        chrome,
    );
    spawn_push_btn(
        commands,
        left,
        "Credits",
        "1999",
        ShellAction::Nav(ShellScreen::Credits),
        chrome,
    );
    spawn_push_btn(
        commands,
        left,
        if shell.has_launched_game {
            "Return To Game"
        } else {
            "Exit / Drive"
        },
        "ESC",
        ShellAction::ResumeOrQuickDrive,
        chrome,
    );
    #[cfg(not(target_arch = "wasm32"))]
    spawn_push_btn(
        commands,
        left,
        "Quit",
        "DESKTOP",
        ShellAction::QuitApp,
        chrome,
    );

    let dash_bg = art.ensure("smanstu2.rim", vfs, images).unwrap_or_default();
    let right = commands
        .spawn((
            ChildOf(body),
            ImageNode {
                image: dash_bg,
                color: Color::WHITE,
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            Node {
                width: Val::Percent(53.0),
                padding: UiRect::all(Val::Px(14.0)),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                row_gap: Val::Px(8.0),
                ..default()
            },
        ))
        .id();

    let car = shell.current_vehicle(catalog);
    let snap = art
        .ensure(&car.snap_file, vfs, images)
        .or_else(|| art.ensure("litsnap.rim", vfs, images));
    let hero = commands
        .spawn((
            ChildOf(right),
            BackgroundColor(Color::srgba(0.03, 0.05, 0.08, 0.94)),
            BorderColor::all(C_CRT_BORDER),
            Node {
                width: Val::Percent(100.0),
                padding: UiRect::all(Val::Px(10.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(10.0),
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
    let totals = shell.garage.compute_totals(&car, &catalog.garage);
    for (txt, sz, col) in [
        (car.name.clone(), 13.5, C_PHOSPHOR),
        (
            format!("{} | {} HP | {} Armor", car.class, totals.hp, totals.armor),
            11.0,
            C_MINT,
        ),
        (
            format!(
                "${} | {} mounted parts",
                totals.cost,
                shell.garage.placements.len()
            ),
            11.0,
            C_AMBER,
        ),
        (format!("Driver: {}", shell.player_name), 10.5, C_DIM),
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

    let qgrid = commands
        .spawn((
            ChildOf(right),
            Node {
                width: Val::Percent(100.0),
                display: Display::Grid,
                grid_template_columns: vec![GridTrack::fr(1.0), GridTrack::fr(1.0)],
                row_gap: Val::Px(6.0),
                column_gap: Val::Px(8.0),
                ..default()
            },
        ))
        .id();
    spawn_push_btn(
        commands,
        qgrid,
        "Customize Car",
        "",
        ShellAction::Nav(ShellScreen::Garage),
        chrome,
    );
    spawn_push_btn(
        commands,
        qgrid,
        "Purchase Chassis",
        "",
        ShellAction::Nav(ShellScreen::Chassis),
        chrome,
    );
    spawn_push_btn(
        commands,
        qgrid,
        "Paint Shop",
        "",
        ShellAction::Nav(ShellScreen::Repaint),
        chrome,
    );
    spawn_push_btn(
        commands,
        qgrid,
        "Lost Features",
        if shell.lost_features { "ON" } else { "" },
        ShellAction::Nav(ShellScreen::LostFeatures),
        chrome,
    );
    spawn_push_btn(
        commands,
        qgrid,
        "Local Dir / Mods",
        "",
        ShellAction::PickLocalFolder,
        chrome,
    );
    spawn_push_btn(
        commands,
        qgrid,
        "Load Custom .MSA",
        "",
        ShellAction::PickCustomMap,
        chrome,
    );

    let foot = commands
        .spawn((
            ChildOf(right),
            BackgroundColor(Color::srgba(0.03, 0.05, 0.08, 0.92)),
            BorderColor::all(C_CRT_BORDER),
            Node {
                width: Val::Percent(100.0),
                padding: UiRect::all(Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(3.0),
                ..default()
            },
        ))
        .id();
    let rt = if render_cfg.pathtracer {
        "Hardware Path Tracer ACTIVE"
    } else if render_cfg.hardware_raytracing {
        "Hardware Ray Tracing (ReSTIR) ACTIVE"
    } else if cfg!(target_arch = "wasm32") {
        "Open82 WebGL2 - Unified Rust DynaDyne 8200"
    } else {
        "Open82 Native Desktop - Unified Rust DynaDyne 8200"
    };
    commands.spawn((
        ChildOf(foot),
        Text::new(rt),
        TextFont {
            font_size: FontSize::Px(10.5),
            ..default()
        },
        TextColor(C_MINT),
    ));
    commands.spawn((
        ChildOf(foot),
        Text::new("WASD Drive | Space Fire | E Special | Tab Weapon | X Exit Car | ESC Menu"),
        TextFont {
            font_size: FontSize::Px(10.0),
            ..default()
        },
        TextColor(C_DIM),
    ));
}

fn render_trip_screen(commands: &mut Commands, parent: Entity, chrome: &ShellChromeSprites) {
    let grid = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                display: Display::Grid,
                grid_template_columns: vec![GridTrack::fr(1.0), GridTrack::fr(1.0)],
                row_gap: Val::Px(4.0),
                column_gap: Val::Px(8.0),
                ..default()
            },
        ))
        .id();
    for &(code, label, _desc) in TRIP_MISSIONS {
        spawn_push_btn(
            commands,
            grid,
            label,
            code,
            ShellAction::LaunchTrip(code),
            chrome,
        );
    }
}

fn render_training_screen(commands: &mut Commands, parent: Entity, chrome: &ShellChromeSprites) {
    let col = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(12.0),
                ..default()
            },
        ))
        .id();
    for &(code, label, desc) in TRAINING_MISSIONS {
        spawn_push_btn(
            commands,
            col,
            label,
            code,
            ShellAction::LaunchTraining(code),
            chrome,
        );
        commands.spawn((
            ChildOf(col),
            BackgroundColor(C_CRT_BG),
            Node {
                padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                ..default()
            },
            children![(
                Text::new(desc),
                TextFont {
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(C_PHOSPHOR),
            )],
        ));
    }
}

fn render_instant_action_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    chrome: &ShellChromeSprites,
) {
    let arenas = shell.available_arenas(catalog);
    let vehicles = shell.available_vehicles(catalog);
    let arena_lbl = arenas
        .get(shell.ia_arena_idx % arenas.len().max(1))
        .map(|a| a.1.as_str())
        .unwrap_or("m10");
    let mode_lbl = ALL_GAME_MODES[shell.ia_mode_idx % ALL_GAME_MODES.len()].label();
    let veh_lbl = vehicles
        .get(shell.ia_vehicle_idx % vehicles.len().max(1))
        .map(|v| v.name.as_str())
        .unwrap_or("Lightning");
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
                column_gap: Val::Px(10.0),
                ..default()
            },
        ))
        .id();

    let left = commands
        .spawn((
            ChildOf(split),
            Node {
                width: Val::Percent(60.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(5.0),
                ..default()
            },
        ))
        .id();
    spawn_cycle_row(
        commands,
        left,
        "ARENA",
        arena_lbl,
        ShellAction::CycleIaArena(-1),
        ShellAction::CycleIaArena(1),
        chrome,
    );
    spawn_cycle_row(
        commands,
        left,
        "MODE",
        mode_lbl,
        ShellAction::CycleIaMode(-1),
        ShellAction::CycleIaMode(1),
        chrome,
    );
    spawn_cycle_row(
        commands,
        left,
        "VEHICLE",
        veh_lbl,
        ShellAction::CycleIaVehicle(-1),
        ShellAction::CycleIaVehicle(1),
        chrome,
    );
    spawn_cycle_row(
        commands,
        left,
        "AI BOTS",
        &format!("{} Drivers", shell.ia_bots),
        ShellAction::CycleIaBots(-1),
        ShellAction::CycleIaBots(1),
        chrome,
    );
    spawn_cycle_row(
        commands,
        left,
        "AI SKILL",
        skill_lbl,
        ShellAction::CycleIaSkill(-1),
        ShellAction::CycleIaSkill(1),
        chrome,
    );
    spawn_cycle_row(
        commands,
        left,
        "TIME LIMIT",
        &if shell.ia_time_limit_min == 0 {
            "Unlimited".into()
        } else {
            format!("{} min", shell.ia_time_limit_min)
        },
        ShellAction::CycleIaTime(-5),
        ShellAction::CycleIaTime(5),
        chrome,
    );
    spawn_cycle_row(
        commands,
        left,
        "SCORE LIMIT",
        &if shell.ia_condition_limit == 0 {
            "Unlimited".into()
        } else {
            format!("{}", shell.ia_condition_limit)
        },
        ShellAction::CycleIaCondition(-5),
        ShellAction::CycleIaCondition(5),
        chrome,
    );
    spawn_push_btn(
        commands,
        left,
        "5-Level Custom AI Roster",
        if shell.ia_use_custom_roster {
            "ON"
        } else {
            "AUTO"
        },
        ShellAction::ToggleIaCustomRoster,
        chrome,
    );
    if shell.ia_use_custom_roster {
        for (idx, bot) in shell.ia_custom_roster.iter().enumerate() {
            spawn_cycle_row(
                commands,
                left,
                &format!("BOT {}: {}", idx + 1, bot.name),
                &format!("Lvl {}/5 ({})", bot.aggression + 1, bot.vdf_file),
                ShellAction::CycleCustomBotLevel(idx, -1),
                ShellAction::CycleCustomBotLevel(idx, 1),
                chrome,
            );
        }
    }

    let right = commands
        .spawn((
            ChildOf(split),
            BackgroundColor(C_CRT_BG),
            BorderColor::all(C_CRT_BORDER),
            Node {
                width: Val::Percent(40.0),
                padding: UiRect::all(Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(5.0),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(right),
        Text::new("RETAIL IGAMES.CFG PRESETS"),
        TextFont {
            font_size: FontSize::Px(11.5),
            ..default()
        },
        TextColor(C_AMBER),
    ));
    for (i, p) in catalog.garage.instant_presets.iter().take(7).enumerate() {
        spawn_push_btn(
            commands,
            right,
            &p.name,
            &p.arena,
            ShellAction::LaunchInstantPreset(i),
            chrome,
        );
    }
}

fn render_multiplayer_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    net: &ShellNetClient,
    chrome: &ShellChromeSprites,
) {
    let top = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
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
                    column_gap: Val::Px(10.0),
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
                    width: Val::Percent(52.0),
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
            Text::new(format!(
                "ROOM: {} | {} ({}){}",
                net.current_room_name,
                net.current_arena,
                net.current_mode,
                if net.sync_launch { " [SYNC]" } else { "" }
            )),
            TextFont {
                font_size: FontSize::Px(12.0),
                ..default()
            },
            TextColor(C_MINT),
        ));
        for peer in &net.peers {
            let role = if Some(peer.peer_id) == net.host_peer_id {
                "[HOST] "
            } else {
                ""
            };
            let prow = commands
                .spawn((
                    ChildOf(left),
                    Node {
                        width: Val::Percent(100.0),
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
                    "{role}{} | {} | T{} | {} | {}ms",
                    peer.name,
                    peer.vehicle,
                    peer.team,
                    if peer.ready { "READY" } else { "WAIT" },
                    peer.ping_ms
                )),
                TextFont {
                    font_size: FontSize::Px(11.0),
                    ..default()
                },
                TextColor(if peer.ready { C_MINT } else { C_PHOSPHOR }),
            ));
            if net.is_host() && Some(peer.peer_id) != net.local_peer_id {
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
            &format!("Team {}", net.local_team),
            ShellAction::MpCycleTeam,
            C_AMBER,
            chrome,
        );
        if net.is_host() {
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
                    width: Val::Percent(48.0),
                    padding: UiRect::all(Val::Px(8.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(4.0),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(right),
            Text::new("V-NET ROOM CHAT"),
            TextFont {
                font_size: FontSize::Px(11.5),
                ..default()
            },
            TextColor(C_AMBER),
        ));
        for line in net.chat_log.iter().rev().take(10).rev() {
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
            for r in net.rooms.iter().take(8) {
                let sync = if r.sync_launch { " [SYNC]" } else { "" };
                spawn_push_btn(
                    commands,
                    list,
                    &r.name,
                    &format!(
                        "{} {} {}/{}{}",
                        r.arena, r.mode, r.players, r.max_players, sync
                    ),
                    ShellAction::MpJoinRoom {
                        room_id: r.id.clone(),
                        arena: r.arena.clone(),
                        mode: r.mode.clone(),
                    },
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
    let mode_lbl = ALL_GAME_MODES[shell.host_mode_idx % ALL_GAME_MODES.len()].label();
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
    let cols = commands
        .spawn((
            ChildOf(form),
            Node {
                width: Val::Percent(100.0),
                display: Display::Grid,
                grid_template_columns: vec![GridTrack::fr(1.0), GridTrack::fr(1.0)],
                row_gap: Val::Px(5.0),
                column_gap: Val::Px(8.0),
                ..default()
            },
        ))
        .id();
    spawn_cycle_row(
        commands,
        cols,
        "ARENA",
        arena_lbl,
        ShellAction::HostCycleArena(-1),
        ShellAction::HostCycleArena(1),
        chrome,
    );
    spawn_cycle_row(
        commands,
        cols,
        "MODE",
        mode_lbl,
        ShellAction::HostCycleMode(-1),
        ShellAction::HostCycleMode(1),
        chrome,
    );
    spawn_cycle_row(
        commands,
        cols,
        "MAX PLAYERS",
        &format!("{}", shell.host_max_players),
        ShellAction::HostCycleMaxPlayers(-1),
        ShellAction::HostCycleMaxPlayers(1),
        chrome,
    );
    spawn_cycle_row(
        commands,
        cols,
        "AI BOTS / SKILL",
        &format!("{} ({skill_lbl})", shell.host_ai_bots),
        ShellAction::HostCycleBots(-1),
        ShellAction::HostCycleBots(1),
        chrome,
    );
    let weight_lbl = WEIGHT_CLASS_LIMITS[shell.host_max_weight_idx % WEIGHT_CLASS_LIMITS.len()].1;
    spawn_cycle_row(
        commands,
        cols,
        "MAX WEIGHT",
        weight_lbl,
        ShellAction::HostCycleWeightClass(-1),
        ShellAction::HostCycleWeightClass(1),
        chrome,
    );
    let budget_lbl = if shell.host_max_value == 0 {
        "Unlimited".to_string()
    } else {
        format!("${}", shell.host_max_value)
    };
    spawn_cycle_row(
        commands,
        cols,
        "MAX BUDGET",
        &budget_lbl,
        ShellAction::HostCycleMaxValue(-25_000),
        ShellAction::HostCycleMaxValue(25_000),
        chrome,
    );
    let flags_row = commands
        .spawn((
            ChildOf(form),
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(5.0),
                row_gap: Val::Px(4.0),
                ..default()
            },
        ))
        .id();
    for &(flag, lbl) in RETAIL_RESTRICT_FLAGS {
        let on = shell.host_restrict_flags.iter().any(|f| f == flag);
        spawn_small_btn(
            commands,
            flags_row,
            &format!("{lbl}: {}", if on { "ON" } else { "OFF" }),
            ShellAction::HostToggleRestrict(flag),
            if on { C_RED } else { C_PHOSPHOR },
            chrome,
        );
    }
    spawn_small_btn(
        commands,
        flags_row,
        &format!("AI Skill: {skill_lbl}"),
        ShellAction::HostCycleSkill(1),
        C_AMBER,
        chrome,
    );
    spawn_push_btn(
        commands,
        form,
        "Synchronize Launch (Wait For All Players Ready)",
        if shell.host_sync_launch { "ON" } else { "OFF" },
        ShellAction::HostToggleSyncLaunch,
        chrome,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_garage_screen(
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
    let totals = shell.garage.compute_totals(&car, &catalog.garage);
    let grid = grid_for_vehicle(&catalog.garage, &car);
    let spaces = grid.map(|g| g.spaces).unwrap_or_default();
    let active_idx = shell
        .garage
        .active_space_idx
        .min(spaces.len().saturating_sub(1));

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
                width: Val::Percent(52.0),
                padding: UiRect::all(Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .id();

    commands.spawn((
        ChildOf(left),
        Text::new(format!(
            "{} | ${} | {} HP | {} Armor | {} lb",
            car.name, totals.cost, totals.hp, totals.armor, totals.weight
        )),
        TextFont {
            font_size: FontSize::Px(11.5),
            ..default()
        },
        TextColor(C_MINT),
    ));

    let tabs = commands
        .spawn((
            ChildOf(left),
            Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(4.0),
                row_gap: Val::Px(4.0),
                ..default()
            },
        ))
        .id();
    for (i, sp) in spaces.iter().enumerate() {
        spawn_small_btn(
            commands,
            tabs,
            &sp.name,
            ShellAction::GarageSelectSpace(i),
            if i == active_idx { C_AMBER } else { C_PHOSPHOR },
            chrome,
        );
    }

    let all_weapons = weapons_with_lost(&catalog.garage, shell.lost_features);
    if let Some(sp) = spaces.get(active_idx) {
        let plate_img = art
            .ensure(grid_plate_rim(&car, sp), vfs, images)
            .unwrap_or_default();
        let occ = cell_occupant_map(&shell.garage.placements, &sp.name, &all_weapons);
        let cell_w = 40.0f32;
        let cell_h = 30.0f32;
        let gap = 3.0f32;
        let pad = 8.0f32;
        let board = commands
            .spawn((
                ChildOf(left),
                ImageNode {
                    image: plate_img,
                    color: Color::WHITE,
                    image_mode: NodeImageMode::Stretch,
                    ..default()
                },
                Node {
                    position_type: PositionType::Relative,
                    padding: UiRect::all(Val::Px(pad)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(gap),
                    align_self: AlignSelf::Start,
                    ..default()
                },
            ))
            .id();
        for y in 0..sp.height.min(7) {
            let row = commands
                .spawn((
                    ChildOf(board),
                    Node {
                        flex_direction: FlexDirection::Row,
                        column_gap: Val::Px(gap),
                        ..default()
                    },
                ))
                .id();
            for x in 0..sp.width.min(7) {
                let usable = cell_usable(sp, x, y);
                let occupant = occ.get(&(x, y)).copied();
                let (bg, border) = if !usable {
                    (
                        Color::srgba(0.03, 0.03, 0.05, 0.30),
                        Color::srgba(0.2, 0.2, 0.2, 0.25),
                    )
                } else if occupant.is_some() {
                    (Color::srgba(0.62, 0.34, 0.08, 0.62), C_AMBER)
                } else {
                    (Color::srgba(0.05, 0.20, 0.14, 0.42), C_MINT)
                };
                commands.spawn((
                    ChildOf(row),
                    ShellAction::GarageClickCell(x, y),
                    BackgroundColor(bg),
                    BorderColor::all(border),
                    Node {
                        width: Val::Px(cell_w),
                        height: Val::Px(cell_h),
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
            let Some(wp) = find_weapon(&all_weapons, &pl.part_id) else {
                continue;
            };
            let px_x = pad + pl.x as f32 * (cell_w + gap);
            let px_y = pad + pl.y as f32 * (cell_h + gap);
            let px_w = wp.width as f32 * cell_w + (wp.width.saturating_sub(1)) as f32 * gap;
            let px_h = wp.height as f32 * cell_h + (wp.height.saturating_sub(1)) as f32 * gap;
            if let Some(icon) = art.ensure(&wp.sprite_file, vfs, images) {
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
                        left: Val::Px(px_x + 2.0),
                        top: Val::Px(px_y + 2.0),
                        width: Val::Px((px_w - 4.0).max(16.0)),
                        height: Val::Px((px_h - 4.0).max(16.0)),
                        ..default()
                    },
                ));
            }
        }
    }

    let upg = commands
        .spawn((
            ChildOf(left),
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(3.0),
                margin: UiRect::top(Val::Auto),
                ..default()
            },
        ))
        .id();
    fn tier(list: &[i82_sim::catalog::UpgradeTierInfo], idx: u32) -> &str {
        list.get(idx as usize)
            .map(|t| t.name.as_str())
            .unwrap_or("Stock")
    }
    if !car.variants.is_empty() {
        let var_lbl = format!(
            "{} ({}/{})",
            shell.garage.variant_name,
            shell.garage.variant_idx + 1,
            car.variants.len()
        );
        spawn_cycle_row(
            commands,
            upg,
            "VARIANT",
            &var_lbl,
            ShellAction::GarageCycleVariant(-1),
            ShellAction::GarageCycleVariant(1),
            chrome,
        );
    }
    spawn_cycle_row(
        commands,
        upg,
        "ENGINE",
        tier(&catalog.garage.engine_tiers, shell.garage.engine),
        ShellAction::GarageCycleUpgrade(0, -1),
        ShellAction::GarageCycleUpgrade(0, 1),
        chrome,
    );
    spawn_cycle_row(
        commands,
        upg,
        "TRANS",
        tier(
            &catalog.garage.transmission_tiers,
            shell.garage.transmission,
        ),
        ShellAction::GarageCycleUpgrade(1, -1),
        ShellAction::GarageCycleUpgrade(1, 1),
        chrome,
    );
    spawn_cycle_row(
        commands,
        upg,
        "SUSP",
        tier(&catalog.garage.suspension_tiers, shell.garage.suspension),
        ShellAction::GarageCycleUpgrade(2, -1),
        ShellAction::GarageCycleUpgrade(2, 1),
        chrome,
    );
    spawn_cycle_row(
        commands,
        upg,
        "BRAKES",
        tier(&catalog.garage.brakes_tiers, shell.garage.brakes),
        ShellAction::GarageCycleUpgrade(3, -1),
        ShellAction::GarageCycleUpgrade(3, 1),
        chrome,
    );

    let right = commands
        .spawn((
            ChildOf(split),
            BackgroundColor(C_CRT_BG),
            BorderColor::all(C_CRT_BORDER),
            Node {
                width: Val::Percent(48.0),
                padding: UiRect::all(Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                ..default()
            },
        ))
        .id();

    let filters = commands
        .spawn((
            ChildOf(right),
            Node {
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(4.0),
                ..default()
            },
        ))
        .id();
    for (idx, lbl) in [(0u8, "Weapons"), (1, "Specials"), (2, "Armor")] {
        spawn_small_btn(
            commands,
            filters,
            lbl,
            ShellAction::GarageSetPartFilter(idx),
            if shell.garage.part_filter == idx {
                C_AMBER
            } else {
                C_PHOSPHOR
            },
            chrome,
        );
    }

    let cur_space = spaces.get(active_idx);
    let filtered: Vec<(usize, &i82_sim::catalog::WeaponCatalogEntry)> = all_weapons
        .iter()
        .enumerate()
        .filter(|(_, w)| w.item_type == u32::from(shell.garage.part_filter))
        .filter(|(_, w)| cur_space.is_none_or(|sp| part_allowed_in_space(w, sp)))
        .collect();
    let per_page = 7usize;
    let total_pages = filtered.len().div_ceil(per_page).max(1);
    let page = shell.garage.part_page.min(total_pages - 1);
    for (orig_idx, wp) in filtered.iter().skip(page * per_page).take(per_page) {
        let mark = if shell.garage.selected_part_idx == *orig_idx {
            "* "
        } else {
            ""
        };
        let icon = art.ensure(&wp.sprite_file, vfs, images);
        spawn_push_btn_with_icon(
            commands,
            right,
            &format!("{mark}{}", wp.name),
            &format!("{}x{} ${}", wp.width, wp.height, wp.cost),
            icon,
            ShellAction::GarageSelectPart(*orig_idx),
            chrome,
        );
    }

    if let Some(wp) = all_weapons.get(shell.garage.selected_part_idx) {
        let spec_box = commands
            .spawn((
                ChildOf(right),
                BackgroundColor(Color::srgba(0.02, 0.05, 0.08, 0.92)),
                BorderColor::all(C_CRT_BORDER),
                Node {
                    width: Val::Percent(100.0),
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(2.0),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(spec_box),
            Text::new(format!(
                "{} ({})  |  Mount: {}  |  {}x{}",
                wp.name,
                if wp.manuf.is_empty() {
                    "DynaDyne"
                } else {
                    &wp.manuf
                },
                wp.mount_point,
                wp.width,
                wp.height
            )),
            TextFont {
                font_size: FontSize::Px(10.5),
                ..default()
            },
            TextColor(C_AMBER),
        ));
        commands.spawn((
            ChildOf(spec_box),
            Text::new(format!(
                "DMG {} | AMMO {} | ARMOR +{} | WT {} lb | ${}",
                wp.damage, wp.ammo, wp.armor_points, wp.weight, wp.cost
            )),
            TextFont {
                font_size: FontSize::Px(10.0),
                ..default()
            },
            TextColor(C_MINT),
        ));
    }

    let act = commands
        .spawn((
            ChildOf(right),
            Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(5.0),
                row_gap: Val::Px(4.0),
                margin: UiRect::top(Val::Auto),
                ..default()
            },
        ))
        .id();
    if total_pages > 1 {
        spawn_small_btn(
            commands,
            act,
            "<",
            ShellAction::GaragePartPage(-1),
            C_PHOSPHOR,
            chrome,
        );
        spawn_small_btn(
            commands,
            act,
            &format!("{}/{total_pages} >", page + 1),
            ShellAction::GaragePartPage(1),
            C_PHOSPHOR,
            chrome,
        );
    }
    spawn_small_btn(
        commands,
        act,
        "Auto-Fit Part",
        ShellAction::GarageAutoPlaceSelected,
        C_MINT,
        chrome,
    );
    spawn_small_btn(
        commands,
        act,
        "Clear Bay",
        ShellAction::GarageClearSpace,
        C_RED,
        chrome,
    );
    spawn_small_btn(
        commands,
        act,
        "Restore Stock",
        ShellAction::GarageRestoreStock,
        C_AMBER,
        chrome,
    );
    spawn_small_btn(
        commands,
        act,
        "Save .VDF",
        ShellAction::GarageSaveVdf,
        C_MINT,
        chrome,
    );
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
    let classes = ["All", "Small", "Medium", "Large", "Other", "Lost"];
    let tabs = commands
        .spawn((
            ChildOf(parent),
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

    let vehicles = shell.available_vehicles(catalog);
    let wanted = classes
        .get(shell.garage.chassis_class_filter)
        .copied()
        .unwrap_or("All");
    let matching: Vec<&i82_sim::catalog::VehicleCatalogEntry> = vehicles
        .iter()
        .filter(|v| wanted == "All" || v.class.eq_ignore_ascii_case(wanted))
        .collect();
    let per_page = 12usize;
    let total_pages = matching.len().div_ceil(per_page).max(1);
    let page = shell.garage.chassis_page.min(total_pages - 1);
    let grid = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                display: Display::Grid,
                grid_template_columns: vec![GridTrack::fr(1.0), GridTrack::fr(1.0)],
                row_gap: Val::Px(5.0),
                column_gap: Val::Px(8.0),
                ..default()
            },
        ))
        .id();
    for v in matching.iter().skip(page * per_page).take(per_page) {
        let icon = art.ensure(&v.snap_file, vfs, images);
        let mark = if v.vdf.eq_ignore_ascii_case(&shell.garage.vehicle_vdf) {
            "ACTIVE"
        } else {
            &v.class
        };
        spawn_push_btn_with_icon(
            commands,
            grid,
            &v.name,
            &format!("{mark} {}HP", v.engine_power as u32),
            icon,
            ShellAction::ChassisSelectVehicle(v.vdf.clone()),
            chrome,
        );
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

fn render_repaint_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    chrome: &ShellChromeSprites,
) {
    let car = shell.current_vehicle(catalog);
    commands.spawn((
        ChildOf(parent),
        Text::new(format!(
            "PAINT SHOP: {} (Stock + Retail Paint/ Skins)",
            car.name
        )),
        TextFont {
            font_size: FontSize::Px(12.5),
            ..default()
        },
        TextColor(C_AMBER),
    ));
    let grid = commands
        .spawn((
            ChildOf(parent),
            Node {
                width: Val::Percent(100.0),
                flex_grow: 1.0,
                display: Display::Grid,
                grid_template_columns: vec![
                    GridTrack::fr(1.0),
                    GridTrack::fr(1.0),
                    GridTrack::fr(1.0),
                ],
                row_gap: Val::Px(5.0),
                column_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .id();
    for paint in car.paints.iter().chain(car.custom_paints.iter()).take(21) {
        let tag = if shell.garage.paint.as_deref() == Some(paint.as_str()) {
            "ON"
        } else {
            ""
        };
        spawn_push_btn(
            commands,
            grid,
            paint,
            tag,
            ShellAction::RepaintSelect(paint.clone()),
            chrome,
        );
    }
}

fn render_lost_features_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    chrome: &ShellChromeSprites,
) {
    spawn_push_btn(
        commands,
        parent,
        "Lost Features Mod (Cut Bikes / UFO / Heli / Robot / m07a / Cut Audio)",
        if shell.lost_features { "ON" } else { "OFF" },
        ShellAction::LostToggleMaster,
        chrome,
    );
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
        Text::new("CUT VEHICLES & 10 ORPHAN .SBX MODELS"),
        TextFont {
            font_size: FontSize::Px(11.5),
            ..default()
        },
        TextColor(C_AMBER),
    ));
    for &(vdf, name, _) in LOST_VEHICLES {
        spawn_push_btn(
            commands,
            left,
            name,
            "DRIVE",
            ShellAction::LostLaunchVehicle(vdf),
            chrome,
        );
    }
    spawn_push_btn(
        commands,
        left,
        "Launch m07a.mrm Orphan Vault",
        &format!("{} MODELS", LOST_ORPHAN_MODELS.len()),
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
    let per_page = 7usize;
    let total = catalog.lost_audio_clips.len();
    let total_pages = total.div_ceil(per_page).max(1);
    let page = shell.lost_audio_page.min(total_pages - 1);
    commands.spawn((
        ChildOf(right),
        Text::new(format!(
            "UNREFERENCED AUDIO ({total} CLIPS - PAGE {}/{total_pages})",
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
}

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
                column_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .id();
    for (idx, lbl) in [
        (0u8, "Graphics & v5 Realism"),
        (1, "Audio / HUD / Cheats"),
        (2, "42 Key Bindings"),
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
                        grid_template_columns: vec![GridTrack::fr(1.0), GridTrack::fr(1.0)],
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
            let rbits = render_cfg.realism.bits();
            for (bit, name) in [
                (1u32 << 0, "v5 PBR Surface Maps"),
                (1u32 << 1, "v5 Parallax Micro-Relief"),
                (1u32 << 2, "v5 Metallic Paint Flake"),
                (1u32 << 3, "v5 Wet-Road Specular"),
                (1u32 << 4, "v5 Aerial Haze"),
                (1u32 << 5, "v5 Dynamic Lights"),
                (1u32 << 6, "v5 Filmic Color Grade"),
            ] {
                spawn_push_btn(
                    commands,
                    grid,
                    name,
                    on_off((rbits & bit) != 0),
                    ShellAction::OptionsToggleRealism(bit),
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
                "Audio Mute [U]",
                if audio_bank.is_some_and(|b| b.muted) {
                    "MUTED"
                } else {
                    "ON"
                },
                ShellAction::OptionsToggleMute,
                chrome,
            );
            spawn_cycle_row(
                commands,
                body,
                "SFX & ENGINE VOLUME",
                &format!("{sfx_pct}%"),
                ShellAction::OptionsCycleSfxVol(-10),
                ShellAction::OptionsCycleSfxVol(10),
                chrome,
            );
            spawn_cycle_row(
                commands,
                body,
                "MUSIC VOLUME",
                &format!("{mus_pct}%"),
                ShellAction::OptionsCycleMusicVol(-10),
                ShellAction::OptionsCycleMusicVol(10),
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
                "Uncensored Profanity VO",
                "TOGGLE",
                ShellAction::OptionsToggleProfanityVo,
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
                "DLL CHEAT",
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
        _ => {
            let per_page = 14usize;
            let total_pages = KEYBIND_LABELS.len().div_ceil(per_page);
            let page = shell.keybind_page.min(total_pages - 1);
            let grid = commands
                .spawn((
                    ChildOf(body),
                    Node {
                        width: Val::Percent(100.0),
                        display: Display::Grid,
                        grid_template_columns: vec![GridTrack::fr(1.0), GridTrack::fr(1.0)],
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
                    format!("{:?}", get_keybind(&shell.keybindings, id))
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
                "Reset Defaults",
                ShellAction::OptionsResetKeybinds,
                C_RED,
                chrome,
            );
        }
    }
}

fn render_credits_screen(commands: &mut Commands, parent: Entity) {
    commands.spawn((
        ChildOf(parent),
        BackgroundColor(Color::srgba(0.02, 0.04, 0.07, 0.84)),
        Node {
            margin: UiRect::top(Val::Auto),
            padding: UiRect::all(Val::Px(10.0)),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(3.0),
            ..default()
        },
        children![
            (
                Text::new(
                    "INTERSTATE '82 (1999) - Activision / Original Retail Assets Loaded Directly"
                ),
                TextFont {
                    font_size: FontSize::Px(12.5),
                    ..default()
                },
                TextColor(C_AMBER),
            ),
            (
                Text::new(
                    "Open82 Clean-Room Rust Engine - Unified Native Desktop + WebAssembly Shell"
                ),
                TextFont {
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(C_PHOSPHOR),
            ),
        ],
    ));
}

fn render_match_result_screen(
    commands: &mut Commands,
    parent: Entity,
    shell: &ShellState,
    chrome: &ShellChromeSprites,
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
            next_level,
        }) => {
            commands.spawn((
                ChildOf(card),
                Text::new(if *succeeded {
                    format!("MISSION ACCOMPLISHED  -  {}", level.to_ascii_uppercase())
                } else {
                    format!("MISSION FAILED  -  {}", level.to_ascii_uppercase())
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
            let btns = commands
                .spawn((
                    ChildOf(card),
                    Node {
                        flex_direction: FlexDirection::Row,
                        column_gap: Val::Px(10.0),
                        margin: UiRect::top(Val::Auto),
                        ..default()
                    },
                ))
                .id();
            if *succeeded && let Some(next) = next_level {
                spawn_push_btn(
                    commands,
                    btns,
                    &format!("Next Mission ({})", next.to_ascii_uppercase()),
                    "CONTINUE",
                    ShellAction::ResultNextMission,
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
            is_host,
        }) => {
            commands.spawn((
                ChildOf(card),
                Text::new(format!(
                    "MATCH COMPLETE  -  {} ({})",
                    level.to_ascii_uppercase(),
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
            for (rank, (name, score, kills, deaths)) in rows.iter().take(8).enumerate() {
                commands.spawn((
                    ChildOf(card),
                    Text::new(format!(
                        "#{}  {:<22}  SCORE {:>4}  |  K {} / D {}",
                        rank + 1,
                        name,
                        score,
                        kills,
                        deaths
                    )),
                    TextFont {
                        font_size: FontSize::Px(12.0),
                        ..default()
                    },
                    TextColor(if rank == 0 { C_AMBER } else { C_PHOSPHOR }),
                ));
            }
            let btns = commands
                .spawn((
                    ChildOf(card),
                    Node {
                        flex_direction: FlexDirection::Row,
                        column_gap: Val::Px(10.0),
                        margin: UiRect::top(Val::Auto),
                        ..default()
                    },
                ))
                .id();
            if !*is_mp || *is_host {
                spawn_push_btn(
                    commands,
                    btns,
                    "Rematch",
                    "PLAY AGAIN",
                    ShellAction::ResultRematch,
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
    chrome: &ShellChromeSprites,
) {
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
                ..default()
            },
            Node {
                width: Val::Percent(100.0),
                height: Val::Px(34.0),
                ..default()
            },
        ))
        .id();
    let inner = commands
        .spawn((
            ChildOf(btn),
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                padding: UiRect {
                    left: Val::Percent(22.0),
                    right: Val::Px(14.0),
                    top: Val::Px(2.0),
                    bottom: Val::Px(2.0),
                },
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .id();
    let left_group = commands
        .spawn((
            ChildOf(inner),
            Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .id();
    if let Some(h) = icon {
        commands.spawn((
            ChildOf(left_group),
            ImageNode::new(h),
            Node {
                width: Val::Px(26.0),
                height: Val::Px(20.0),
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
        commands.spawn((
            ChildOf(inner),
            Text::new(sublabel.to_string()),
            TextFont {
                font_size: FontSize::Px(9.5),
                ..default()
            },
            TextColor(C_AMBER),
        ));
    }
}

fn spawn_small_btn(
    commands: &mut Commands,
    parent: Entity,
    label: &str,
    action: ShellAction,
    text_color: Color,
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
                ..default()
            },
            Node {
                height: Val::Px(24.0),
                ..default()
            },
        ))
        .id();
    let inner = commands
        .spawn((
            ChildOf(btn),
            Node {
                height: Val::Percent(100.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(2.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(inner),
        Text::new(label.to_string()),
        TextFont {
            font_size: FontSize::Px(11.0),
            ..default()
        },
        TextColor(text_color),
    ));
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
    commands.spawn((
        ChildOf(ctrls),
        Text::new(value.to_string()),
        TextFont {
            font_size: FontSize::Px(11.5),
            ..default()
        },
        TextColor(C_PHOSPHOR),
        Node {
            min_width: Val::Px(170.0),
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
    let shown = if focused {
        format!("{value}_")
    } else if value.is_empty() {
        "(click to type)".to_string()
    } else {
        value.to_string()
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
