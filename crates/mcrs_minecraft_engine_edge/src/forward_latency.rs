use crate::latency::Latency;
use crate::muxer_link::MuxerLink;
use crate::session::HostAnchorRef;
use bevy_ecs::prelude::{Changed, Populated, Query, ResMut};
use mcrs_minecraft_engine_world::session::Session;

pub fn forward_latency(
    connections: Populated<(&Latency, &HostAnchorRef), Changed<Latency>>,
    sessions: Query<&Session>,
    muxer: Option<ResMut<MuxerLink>>,
) {
    let Some(mut muxer) = muxer else {
        return;
    };
    for (&Latency(latency), &HostAnchorRef(anchor)) in &connections {
        if let Ok(&Session(session)) = sessions.get(anchor) {
            muxer.send_latency(session, latency);
        }
    }
}
