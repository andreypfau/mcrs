use mcrs_minecraft_engine_shared::PersistedForm;
use mcrs_minecraft_engine_world::entity::physics::{Rotation, Transform};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Serialize, Deserialize)]
pub(crate) struct Pose {
    #[serde(rename = "Pos", default, skip_serializing_if = "Option::is_none")]
    pub(crate) pos: Option<[f64; 3]>,
    #[serde(rename = "Rotation", default, skip_serializing_if = "Option::is_none")]
    pub(crate) rotation: Option<[f32; 2]>,
}

impl PersistedForm<Transform> for Pose {
    fn from_value(transform: &Transform) -> Self {
        Self {
            pos: Some(transform.translation.to_array()),
            rotation: Some([transform.rotation.yaw(), transform.rotation.pitch()]),
        }
    }

    fn into_value(self) -> Result<Transform, String> {
        let [yaw, pitch] = self.rotation.unwrap_or_default();
        Ok(Transform {
            translation: bevy_math::DVec3::from_array(self.pos.unwrap_or_default()),
            rotation: Rotation::new(yaw, pitch),
        })
    }
}

pub(crate) fn serialize<S: Serializer>(
    transform: &Transform,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    Pose::from_value(transform).serialize(serializer)
}

pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Transform, D::Error> {
    Pose::deserialize(deserializer)?
        .into_value()
        .map_err(serde::de::Error::custom)
}
