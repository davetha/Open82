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

// 0x100451e0. The ticker walks the ledger in insertion order. The team
// branch instead reports the best two contributors (stable for ties).
pub(crate) fn score_ticker(
    table: &SimTextTable,
    mode: &crate::ModeRuntime,
    user_cash: f32,
) -> String {
    use crate::GameMode::*;
    use std::fmt::Write;
    let text = |id| entry(table, id);
    let count = |n: i32, single, plural| {
        format!(
            "  {n} {}",
            text(if n.unsigned_abs() == 1 {
                single
            } else {
                plural
            })
        )
    };
    let cash = |row: &crate::ScoreRow| {
        if row.vehicle_id == 1 {
            user_cash
        } else {
            row.cash as f32
        }
    };
    let money = |value: f32| text(32).replace("%.2f", &format!("{value:.2}"));
    let laps = |row: &crate::ScoreRow| {
        let mut label = count(row.laps as i32, 35, 4);
        if row.laps > 0 {
            let total = mode
                .race
                .as_ref()
                .and_then(|r| r.completed_lap_secs.get(&row.vehicle_id))
                .copied()
                .unwrap_or_default();
            write!(
                label,
                "  {total:.2}s {}  {:.2}s {}",
                text(6),
                row.last_lap_secs,
                text(5)
            )
            .unwrap();
        }
        label
    };
    let mut lines = Vec::new();
    if mode.team_count >= 2 || mode.mode == CaptureTheTrout {
        for team in 0..=4 {
            let mut members: Vec<_> = mode.scores.iter().filter(|r| r.team == team).collect();
            // 0x10045b95 adds each float before the integer ranking pass.
            let team_cash = members.iter().map(|r| cash(r)).sum::<f32>();
            members.sort_by_key(|r| std::cmp::Reverse(r.points(mode.mode)));
            let Some(leader) = members.first() else {
                continue;
            };
            let total = members
                .iter()
                .fold(0i32, |sum, r| sum.wrapping_add(r.points(mode.mode)));
            let mut line = format!("{}:", text(36 + team as u32));
            if mode.mode == Race {
                line.push_str(&laps(leader));
            } else {
                line.push_str(&match mode.mode {
                    KillFest => count(total, 33, 2),
                    Scored => format!("  {}", money(team_cash)),
                    _ => count(total, 45, 61),
                });
                let top = members
                    .iter()
                    .take(2)
                    .map(|r| {
                        if mode.mode == Scored {
                            format!("{} {}", r.player_name, money(cash(r)))
                        } else {
                            format!("{} {}", r.player_name, r.points(mode.mode))
                        }
                    })
                    .collect::<Vec<_>>();
                write!(line, "  ({})", top.join(", ")).unwrap();
            }
            lines.push(line);
        }
    } else {
        for row in &mode.scores {
            let kills = mode.net_kills_and_saves(row).0;
            let value = match mode.mode {
                Scored => format!("  {}{}", money(cash(row)), count(kills, 33, 2)),
                KillFest => count(kills, 33, 2) + &count(row.deaths as i32, 34, 3),
                Race => laps(row),
                HotPotato | CaptureTheTrout => count(row.points(mode.mode), 45, 61),
            };
            lines.push(format!("{}{value}", row.player_name));
        }
    }
    if lines.is_empty() {
        String::new()
    } else {
        format!("{}:  {}", text(1), lines.join("  /  "))
    }
}
