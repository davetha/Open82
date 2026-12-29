//! Retail simulation text. Keep the archive's punctuation and word order,
//! including the final (empty in English) pedestrian translation slot.
use crate::{SimTextTable, VehicleState};

pub(crate) fn entry(table: &SimTextTable, id: u32) -> &str {
    table.entries.get(&id).map_or("", String::as_str)
}

pub(crate) fn suicide(table: &SimTextTable, name: &str, local: bool) -> String {
    if local {
        entry(table, 126).into()
    } else {
        format!("{name} {}", entry(table, 22))
    }
}

// PEDO 0x1009ac40, CAR 0x10067a40, BUNK 0x10053470. The unoccupied
// branches jump past the formatter, even though simtext has unused strings.
pub(crate) fn death(
    table: &SimTextTable,
    victim: &VehicleState,
    killer: Option<&VehicleState>,
    on_foot: bool,
    viewer: Option<u32>,
) -> Option<String> {
    let name = &victim.driver_name;
    if name.is_empty() || (!on_foot && !victim.occupied) {
        return None;
    }
    let text = |id| entry(table, id);
    let local = viewer == Some(victim.id);
    let Some(killer) = killer.filter(|k| k.id != victim.id && !k.driver_name.is_empty()) else {
        return Some(suicide(table, name, local));
    };
    let (verb, suffix, first, second) = if on_foot {
        (20, 136, 124, 131)
    } else if victim.spec.is_bunker() {
        (28, 29, 129, 133)
    } else {
        (24, 25, 127, 132)
    };
    let attacker = &killer.driver_name;
    Some(if viewer == Some(killer.id) {
        format!("{} {name} {}", text(first), text(suffix))
    } else if local {
        format!("{attacker} {}", text(second))
    } else {
        format!("{attacker} {} {name} {}", text(verb), text(suffix))
    })
}

#[derive(Clone, Copy)]
pub(crate) enum TroutAction {
    Score,
    Save,
    Take,
    Killed,
}

// 0x10042728..0x100428b2, 0x10042a24..0x10042c15. The actor is
// the killer for saves and the former carrier for an uncredited loss.
pub(crate) fn trout(
    table: &SimTextTable,
    action: TroutAction,
    team: i32,
    actor: &VehicleState,
    viewer: Option<(u32, i32)>,
    victim: Option<u32>,
) -> Option<String> {
    use TroutAction::*;
    if !(1..=4).contains(&team) {
        return None;
    }
    let t = team as u32;
    let (other, first) = match action {
        Score => (46, Some(95 + t)),
        Save => (51, Some(100)),
        Take => (56, Some(100 + t)),
        Killed => (105, None),
    };
    if viewer.is_some_and(|(id, _)| id == actor.id)
        && let Some(id) = first
    {
        return Some(entry(table, id).into());
    }
    let own = viewer.is_some_and(|(_, side)| side == team);
    if !own && viewer.is_some_and(|(id, _)| Some(id) == victim) {
        return None;
    }
    Some(format!(
        "{} {}",
        actor.driver_name,
        entry(table, other + if own { 0 } else { t })
    ))
}
