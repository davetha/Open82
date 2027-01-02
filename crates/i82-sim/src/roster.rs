//! Shell AI records. The legacy field names in i82-formats predate the
//! shell disassembly. See 0x1006d0f0, 0x1008fb17 and 0x10021a43.
use crate::modes::GameMode;
use crate::{BOT_PRESETS, decode_i82_text, parse_vdf};
use i82_formats::ascii::parse_carlist;
use i82_vfs::VfsProvider;

/// One occupied slot in a custom solo arena lineup.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CustomBotConfig {
    pub name: String,
    pub vdf_file: String,
    /// Zero for unteamed play, otherwise the arena team number.
    pub team: i32,
    /// Zero-based tactic row, Very Easy (0) through Very Hard (4).
    pub aggression: u8,
}

#[derive(Debug, PartialEq)]
pub(super) struct Driver {
    pub name: String,
    pub vdf: Option<String>,
    pub aggression: Option<i32>,
    pub team: i32,
    pub active: bool,
}

impl From<&CustomBotConfig> for Driver {
    fn from(bot: &CustomBotConfig) -> Self {
        Self {
            name: bot.name.clone(),
            vdf: Some(bot.vdf_file.clone()),
            aggression: Some(i32::from(bot.aggression.min(4))),
            team: bot.team.clamp(0, 4),
            active: true,
        }
    }
}

/// The side each driver of a custom lineup plays on, 0 in a game without teams. Once one of
/// them has a side, the rest take Red and Blue in turn, as the drivers of the game do.
pub fn custom_teams(mode: GameMode, bots: &[CustomBotConfig]) -> Vec<i32> {
    let trout = mode == GameMode::CaptureTheTrout;
    let sides = trout || (mode.has_team_choice() && bots.iter().any(|b| b.team > 0));
    let side = |(i, bot): (usize, &CustomBotConfig)| match bot.team.clamp(0, 4) {
        _ if !sides => 0,
        0 => 2 - (i % 2) as i32,
        // Only Blue and Red have a base to bring a trout to.
        team if trout && team > 2 => team - 2,
        team => team,
    };
    bots.iter().enumerate().map(side).collect()
}

pub(super) fn load(level: &str, vfs: &dyn VfsProvider) -> Vec<Driver> {
    // igames.cfg in file order. An explicit host count can also select
    // reserves, after every enabled entry, without changing either order.
    let level = level.trim().to_ascii_lowercase();
    let preset = ["m02", "m05", "m06", "m09", "m12", "m14", "m15"]
        .iter()
        .position(|&name| name == level.strip_suffix(".msa").unwrap_or(&level));
    let read = |file: &str| {
        let mut bytes = vfs.read_bytes(file).ok()?;
        // +0x130 is the byte following the NUL-terminated display name.
        // The shared parser expects a zero here, as in all shipped files.
        let mut teams = Vec::new();
        let mut rest = bytes.as_mut_slice();
        while let Some((&mut len, payload)) = rest.split_first_mut() {
            let (record, tail) = payload.split_at_mut_checked(len.into())?;
            let team = record.get_mut(usize::from(len).checked_sub(21)?)?;
            teams.push(i32::from(*team));
            *team = 0;
            rest = tail;
        }
        let rows = i82_formats::ais::parse_ais_cfg(&bytes).ok()?;
        (!rows.is_empty()).then_some((rows, teams))
    };
    let Some((rows, teams)) = preset
        .and_then(|i| read(&format!("ais{i:02}.cfg")))
        .or_else(|| read("ais.cfg"))
    else {
        return Vec::new();
    };

    let stock = vfs
        .read_bytes("carlist.def")
        .ok()
        .and_then(|b| parse_carlist(&decode_i82_text(&b)).ok())
        .unwrap_or_default();
    let classes = [stock.small, stock.medium, stock.large, stock.other];
    let mut files = vfs.list_by_ext("vdf");
    files.sort_unstable();
    let mut variants = std::collections::BTreeMap::new();
    for file in files {
        let lower = file.to_ascii_lowercase();
        let Some(class) = lower
            .strip_prefix("va")
            .and_then(|n| n.as_bytes().first())
            .and_then(|c| b"smlo".iter().position(|x| x == c))
        else {
            continue;
        };
        if let Ok(bytes) = vfs.read_bytes(&file)
            && let Ok(vdf) = parse_vdf(&decode_i82_text(&bytes))
            && let Some(index) = vdf.index
            && vfs.exists(&vdf.chassis)
        {
            variants.insert((class, index as u32), lower);
        }
    }
    let mut drivers: Vec<_> = rows
        .into_iter()
        .zip(teams)
        .map(|(r, team)| {
            let class = r.tactic as usize;
            let vdf = variants
                .get(&(class, r.vehicle_idx))
                .or_else(|| {
                    let list = classes.get(class)?;
                    list.get(r.vehicle_idx as usize)
                        .or_else(|| list.get(r.skill as usize))
                })
                .cloned();
            Driver {
                name: r.name,
                vdf,
                aggression: (r.team_or_paint < 5).then_some(r.team_or_paint as i32),
                team,
                active: r.active != 0,
            }
        })
        .collect();
    drivers.sort_by_key(|r| !r.active);
    drivers
}

pub(super) fn vehicle(driver: Option<&Driver>, slot: usize) -> &str {
    driver
        .and_then(|r| r.vdf.as_deref())
        .unwrap_or(BOT_PRESETS[slot])
}
