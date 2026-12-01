use bevy::ecs::system::SystemParam;
use bevy::math::{DVec3, Vec3};
use bevy::prelude::*;
use mcrs_minecraft_block::definition::{BlockDefinitions, Blocks};
use mcrs_minecraft_client_world::block_target::{Reach, Target, target};
use mcrs_minecraft_client_world::column_store::ColumnStore;
use mcrs_minecraft_client_world::section::AIR;
use mcrs_minecraft_core::voxel_shape::Aabb;
use mcrs_minecraft_entity_attribute::AttributeInstances;
use mcrs_minecraft_entity_attribute::attribute_keys::Attribute;
use mcrs_minecraft_entity_visual::CameraMode;
use mcrs_minecraft_volume::BlockVolume;
use mcrs_voxel::BlockPos;

const NEAR_PLANE_HALF_HEIGHT: f32 = 0.05;
const MIN_CORNER_OFFSET: f32 = 0.1;
const DEFAULT_SCALE: f32 = 1.0;
const DEFAULT_CAMERA_DISTANCE: f32 = 4.0;
const FULL: &[Aabb] = &[Aabb {
    min: Vec3::ZERO,
    max: Vec3::ONE,
}];
const CORNERS: [DVec3; 8] = [
    DVec3::new(-1.0, -1.0, -1.0),
    DVec3::new(-1.0, -1.0, 1.0),
    DVec3::new(-1.0, 1.0, -1.0),
    DVec3::new(-1.0, 1.0, 1.0),
    DVec3::new(1.0, -1.0, -1.0),
    DVec3::new(1.0, -1.0, 1.0),
    DVec3::new(1.0, 1.0, -1.0),
    DVec3::new(1.0, 1.0, 1.0),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VisualShape {
    Collision,
    Empty,
    Full,
    Outline,
}

impl VisualShape {
    fn of(namespace: &str, path: &str) -> Self {
        if namespace != "minecraft" {
            return Self::Collision;
        }
        match path {
            "glass" | "tinted_glass" | "glass_pane" | "iron_bars" | "powder_snow" => Self::Empty,
            "mud" | "soul_sand" => Self::Full,
            "snow" => Self::Outline,
            _ if path.ends_with("stained_glass")
                || path.ends_with("copper_grate")
                || path.ends_with("stained_glass_pane")
                || path.ends_with("copper_bars") =>
            {
                Self::Empty
            }
            _ if path.ends_with("_fence") => Self::Outline,
            _ => Self::Collision,
        }
    }
}

#[derive(Resource, Default)]
pub(crate) struct VisualShapes(Vec<VisualShape>);

pub(crate) fn index_visual_shapes(blocks: Res<Blocks>, mut shapes: ResMut<VisualShapes>) {
    shapes.0.clear();
    shapes.0.extend(
        blocks
            .blocks()
            .iter()
            .map(|entry| VisualShape::of(entry.identifier.namespace(), entry.identifier.path())),
    );
}

#[derive(SystemParam)]
pub(crate) struct ThirdPerson<'w> {
    mode: Option<Res<'w, CameraMode>>,
    blocks: Option<Res<'w, Blocks>>,
    store: Option<Res<'w, ColumnStore>>,
    shapes: Res<'w, VisualShapes>,
}

impl ThirdPerson<'_> {
    pub(crate) fn mode(&self) -> CameraMode {
        self.mode.as_deref().copied().unwrap_or_default()
    }

    pub(crate) fn distance(
        &self,
        instances: Option<&AttributeInstances>,
        view: View,
        fov_degrees: f32,
    ) -> f32 {
        let limit = distance_limit(instances);
        let (Some(blocks), Some(store)) = (self.blocks.as_deref(), self.store.as_deref()) else {
            return limit;
        };
        pulled_distance(view, fov_degrees, limit, |pos| {
            visual_shape_at(blocks, &self.shapes, store, pos)
        })
    }
}

fn visual_shape_at<'s>(
    blocks: &'s BlockDefinitions,
    shapes: &VisualShapes,
    store: &ColumnStore,
    pos: BlockPos,
) -> &'s [Aabb] {
    let state = store.block(pos).unwrap_or(AIR);
    let data = blocks.state(state);
    let visual = blocks
        .block_index(state)
        .and_then(|block| shapes.0.get(block.index()))
        .copied()
        .unwrap_or(VisualShape::Collision);
    match visual {
        VisualShape::Collision => blocks.shape(data.collision_shape),
        VisualShape::Empty => &[],
        VisualShape::Full => FULL,
        VisualShape::Outline => blocks.shape(data.selection_shape),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct View {
    pub position: DVec3,
    pub direction: DVec3,
    pub aspect: f32,
}

#[must_use]
pub(crate) fn view_angles(mode: CameraMode, yaw: f32, pitch: f32) -> (f32, f32) {
    match mode {
        CameraMode::ThirdPersonFront => (yaw + 180.0, -pitch),
        CameraMode::FirstPerson | CameraMode::ThirdPersonBack => (yaw, pitch),
    }
}

#[must_use]
pub(crate) fn distance_limit(instances: Option<&AttributeInstances>) -> f32 {
    let read = |attribute: Attribute, default: f32| {
        instances
            .and_then(|instances| instances.value(attribute))
            .map_or(default, |value| value as f32)
    };
    read(Attribute::Scale, DEFAULT_SCALE) * read(Attribute::CameraDistance, DEFAULT_CAMERA_DISTANCE)
}

#[must_use]
fn corner_offset(fov_degrees: f32, aspect: f32) -> f32 {
    let height = NEAR_PLANE_HALF_HEIGHT * (fov_degrees.to_radians() / 2.0).tan();
    let width = height * aspect;
    let diagonal = (NEAR_PLANE_HALF_HEIGHT.powi(2) + height.powi(2) + width.powi(2)).sqrt();
    diagonal.max(MIN_CORNER_OFFSET)
}

#[must_use]
pub(crate) fn pulled_distance<'s>(
    view: View,
    fov_degrees: f32,
    limit: f32,
    visual_at: impl Fn(BlockPos) -> &'s [Aabb],
) -> f32 {
    let offset = f64::from(corner_offset(fov_degrees, view.aspect));
    let mut distance = limit;
    for corner in CORNERS {
        let start = view.position + corner * offset;
        let reach = Reach {
            block: f64::from(distance),
            entity: 0.0,
        };
        let hit = target(start, -view.direction, reach, &visual_at, []);
        if let Some(Target::Block(hit)) = hit {
            distance = distance.min(hit.point.distance(start) as f32);
        }
    }
    distance
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: f32 = 16.0 / 9.0;

    fn view(direction: DVec3) -> View {
        View {
            position: DVec3::new(0.5, 1.62, 0.5),
            direction,
            aspect: WIDE,
        }
    }

    #[test]
    fn camera_distance_is_pulled_in_by_a_wall() {
        let cases = [
            ("open space", DVec3::Z, None, 4.0, 4.0),
            ("wall 2 blocks behind", DVec3::Z, Some(-2), 4.0, 1.4),
            (
                "wall in front, mirrored view",
                DVec3::NEG_Z,
                Some(2),
                4.0,
                1.4,
            ),
            ("short attribute limit", DVec3::Z, Some(-2), 1.0, 1.0),
        ];
        for (name, direction, wall_cell, limit, expected) in cases {
            let visual_at = |pos: BlockPos| -> &'static [Aabb] {
                if Some(pos.as_ivec3().z) == wall_cell {
                    FULL
                } else {
                    &[]
                }
            };
            let distance = pulled_distance(view(direction), 70.0, limit, visual_at);
            assert!((distance - expected).abs() < 1e-4, "{name}: {distance}");
        }
    }

    #[test]
    fn front_mode_mirrors_the_view() {
        assert_eq!(
            view_angles(CameraMode::ThirdPersonFront, 30.0, 10.0),
            (210.0, -10.0)
        );
        assert_eq!(
            view_angles(CameraMode::ThirdPersonBack, 30.0, 10.0),
            (30.0, 10.0)
        );
    }

    #[test]
    fn a_visual_shape_belongs_to_the_minecraft_namespace_only() {
        let cases = [
            ("minecraft", "glass", VisualShape::Empty),
            ("other", "glass", VisualShape::Collision),
            ("minecraft", "stone", VisualShape::Collision),
        ];
        for (namespace, path, expected) in cases {
            assert_eq!(
                VisualShape::of(namespace, path),
                expected,
                "{namespace}:{path}"
            );
        }
    }
}
