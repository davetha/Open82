//! Eyes adapt inside a tunnel. The realistic sky leaves little light there, so the ambient light
//! rises while the camera is under a roof and falls again outside.

use bevy::prelude::*;

use crate::rt_bake::StaticProp;
use crate::sky::UndergroundLightingConfig;

/// Ambient light inside, about what Enhanced daylight uses everywhere.
const INSIDE: f32 = 1000.0;
/// Seconds until the eye has adapted by 63%.
const ADAPT: f32 = 0.45;

/// Bounds of everything in the arena that a car can drive through.
#[derive(Resource)]
pub(crate) struct Shelters {
    roofs: Vec<(Vec3, Vec3)>,
    inside: Option<f32>,
}

impl Shelters {
    pub(crate) fn new(props: &[StaticProp]) -> Option<Self> {
        let roofs: Vec<_> = props
            .iter()
            .map(|p| (p.min, p.max))
            .filter(|(min, max)| {
                // Trees and poles are smaller. Courtyards and stands are wider and open above.
                let size = max - min;
                let (narrow, wide) = (size.x.min(size.z), size.x.max(size.z));
                size.y > 4.0 && (8.0..45.0).contains(&narrow) && wide > 20.0
            })
            .collect();
        (!roofs.is_empty()).then_some(Self {
            roofs,
            inside: None,
        })
    }

    fn covers(&self, eye: Vec3) -> bool {
        self.roofs
            .iter()
            .any(|(min, max)| eye.cmpge(*min).all() && eye.cmple(*max).all())
    }
}

pub(super) fn adapt(
    shelters: Option<ResMut<Shelters>>,
    lighting: Option<Res<UndergroundLightingConfig>>,
    ambient: Option<ResMut<GlobalAmbientLight>>,
    cameras: Query<&GlobalTransform, (With<Camera3d>, With<IsDefaultUiCamera>)>,
    time: Res<Time>,
) {
    let (Some(mut shelters), Some(lighting), Some(mut ambient), Some(camera)) =
        (shelters, lighting, ambient, cameras.iter().next())
    else {
        return;
    };
    // Levels with their own underground zone already change their light by altitude.
    if lighting.enabled {
        return;
    }
    let goal = f32::from(shelters.covers(camera.translation()));
    let now = shelters.inside.map_or(goal, |was| {
        goal + (was - goal) * (-time.delta_secs() / ADAPT).exp()
    });
    if shelters.inside != Some(now) {
        shelters.inside = Some(now);
        let outside = lighting.surface_ambient_brightness;
        ambient.brightness = outside + (INSIDE - outside).max(0.0) * now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use i82_formats::ascii::{decode_i82_text, parse_msa};
    use i82_vfs::{LocalDirProvider, VfsProvider};

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn t03_has_tunnels_and_open_desert_is_not_covered() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let shelters = |level: &str| {
            let bytes = vfs.read_bytes(&format!("{level}.msa")).unwrap();
            let msa = parse_msa(&decode_i82_text(&bytes)).unwrap();
            let props = crate::scene::collect_static_props(
                &msa,
                &vfs,
                &mut Default::default(),
                &mut Default::default(),
            );
            Shelters::new(&props)
        };
        assert!(shelters("t03").is_some());
        let open = Vec3::new(1990.0, 60.0, 2200.0);
        assert!(shelters("m10").is_none_or(|s| !s.covers(open)));
    }
}
