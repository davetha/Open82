//! The original has a finished "Standings" page (`result.ldl`, shell state 21 at 0x100aabc0) that
//! no button opens and nothing ever fills. Here every finished match moves its drivers up or down.

use super::state::ArenaResultRow;

/// Where every driver begins. A chess rating: beating better drivers counts for more.
const START_SKILL: f32 = 1000.0;
const STAKE: f32 = 40.0;
const MAX_DRIVERS: usize = 200;

/// One driver in one make of car, as the page's columns have it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(default)]
pub struct Standing {
    pub name: String,
    pub make: String,
    pub skill: f32,
    pub matches: u32,
}

impl Default for Standing {
    fn default() -> Self {
        Self {
            name: String::new(),
            make: String::new(),
            skill: START_SKILL,
            matches: 0,
        }
    }
}

fn place(table: &mut Vec<Standing>, row: &ArenaResultRow) -> usize {
    let known = table
        .iter()
        .position(|s| s.name == row.player_name && s.make == row.vehicle_name);
    known.unwrap_or_else(|| {
        table.push(Standing {
            name: row.player_name.clone(),
            make: row.vehicle_name.clone(),
            ..Default::default()
        });
        table.len() - 1
    })
}

/// Of a driver in both tables the one with more matches stays.
pub fn merge(own: &mut Vec<Standing>, file: Vec<Standing>) {
    for new in file {
        match (own.iter_mut()).find(|s| s.name == new.name && s.make == new.make) {
            Some(old) if old.matches >= new.matches => {}
            Some(old) => *old = new,
            None => own.push(new),
        }
    }
    own.sort_by(|a, b| b.skill.total_cmp(&a.skill));
    own.truncate(MAX_DRIVERS);
}

/// Takes in a finished match. Nobody gains anything by driving alone.
pub fn record(table: &mut Vec<Standing>, rows: &[ArenaResultRow], me: &str) {
    if rows.len() < 2 {
        return;
    }
    // Matches against bots were kept under "You" before.
    if !me.is_empty()
        && !table.iter().any(|s| s.name == me)
        && let Some(old) = table.iter_mut().find(|s| s.name == "You")
    {
        old.name = me.to_string();
    }
    let drivers: Vec<usize> = rows.iter().map(|r| place(table, r)).collect();
    let before: Vec<f32> = drivers.iter().map(|&i| table[i].skill).collect();
    let stake = STAKE / (rows.len() - 1) as f32;
    for (a, row) in rows.iter().enumerate() {
        let mut gain = 0.0;
        for (b, other) in rows.iter().enumerate().filter(|(b, _)| *b != a) {
            let won = match row.against(other) {
                Some(std::cmp::Ordering::Greater) => 1.0,
                Some(std::cmp::Ordering::Equal) => 0.5,
                Some(std::cmp::Ordering::Less) => 0.0,
                None => continue,
            };
            let expected = 1.0 / (1.0 + 10f32.powf((before[b] - before[a]) / 400.0));
            gain += stake * (won - expected);
        }
        let entry = &mut table[drivers[a]];
        entry.skill = (entry.skill + gain).max(0.0);
        entry.matches += 1;
    }
    table.sort_by(|a, b| b.skill.total_cmp(&a.skill));
    // The worst strangers make room first.
    while table.len() > MAX_DRIVERS {
        let gone = table.iter().rposition(|s| s.name != me);
        table.remove(gone.unwrap_or(table.len() - 1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, score: i32) -> ArenaResultRow {
        ArenaResultRow {
            player_name: name.into(),
            vehicle_name: "'69 Dover".into(),
            stats: Vec::new(),
            sort_primary: score,
            sort_secondary: 0,
            team: None,
        }
    }

    #[test]
    fn wave352_a_team_wins_together() {
        let of = |name, score, team, points| ArenaResultRow {
            team: Some((team, points)),
            ..row(name, score)
        };
        let rows = [of("Red", 4, 1, 4), of("A", 3, 2, 6), of("B", 3, 2, 6)];
        let mut table = Vec::new();
        record(&mut table, &rows, "Red");
        let skill = |name: &str| table.iter().find(|s| s.name == name).unwrap().skill;
        assert!(skill("Red") < START_SKILL && skill("A") > START_SKILL);
        assert_eq!(skill("A"), skill("B"));
    }

    #[test]
    fn wave291_matches_move_the_standings() {
        let mut table = Vec::new();
        record(&mut table, &[row("Me", 5)], "Me");
        assert!(table.is_empty(), "driving alone counts for nothing");

        record(&mut table, &[row("Me", 5), row("A", 2), row("B", 2)], "Me");
        assert_eq!(table[0].name, "Me");
        assert_eq!(table[1].skill, table[2].skill, "a tie");
        let first = table[0].skill;
        record(&mut table, &[row("Me", 5), row("A", 2), row("B", 1)], "Me");
        let gain = table[0].skill - first;
        assert!(gain > 0.0 && gain < first - START_SKILL, "{gain}");
        assert!(table.iter().all(|s| s.matches == 2));
        let sum: f32 = table.iter().map(|s| s.skill).sum();
        assert!((sum - 3.0 * START_SKILL).abs() < 0.01, "{sum}");
    }

    #[test]
    fn wave291_a_full_table_keeps_the_player() {
        let mut table = Vec::new();
        for i in 0..MAX_DRIVERS + 20 {
            record(&mut table, &[row("Me", 0), row(&format!("D{i}"), 9)], "Me");
        }
        assert_eq!(table.len(), MAX_DRIVERS);
        assert!(table.iter().any(|s| s.name == "Me"));
    }
}
