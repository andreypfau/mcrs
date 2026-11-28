use std::time::{Duration, Instant};

use bevy_app::App;
use bevy_ecs::entity::Entity;
use bevy_state::state::State;
use mcrs_minecraft_assets::AppState;
use mcrs_minecraft_block::definition::Blocks;
use mcrs_minecraft_dimension::{Dimension, DimensionType};
use mcrs_minecraft_engine::client_info::ClientInfo;
use mcrs_minecraft_engine_registries::install_registries;
use mcrs_minecraft_engine_registries::test_corpus;
use mcrs_minecraft_engine_shared::{PacketPayload, PacketTarget};
use mcrs_minecraft_engine_world::world::dimension_list::DimensionList;
use mcrs_minecraft_game_registries::dimension::{DimensionEntry, Dimensions, bake};
use mcrs_minecraft_game_registries::registry_load::test_registries;
use mcrs_minecraft_game_registries::worldgen::world_preset::WorldPreset;
use mcrs_minecraft_item::{ItemHoverMap, Items};
use mcrs_minecraft_protocol::setting::ChatMode;
use mcrs_minecraft_protocol_game::text::Text;
use mcrs_minecraft_registries::{Registries, Resolver};
use mcrs_minecraft_resource::{Id, ResourceKeyBuf, ResourceLocationBuf};

use crate::host_app::PlayServer;

pub fn standalone_corpus() -> &'static (Blocks, Items) {
    test_corpus()
}

pub fn insert_registries(app: &mut App) {
    let (blocks, items) = standalone_corpus();
    install_registries(
        app.world_mut(),
        test_registries().clone(),
        blocks.clone(),
        items.clone(),
    );
}

pub fn dimension_type(name: impl std::fmt::Display) -> Id<DimensionType> {
    Resolver::id(
        test_registries(),
        &ResourceKeyBuf::from_location(ResourceLocationBuf::read(&name.to_string()).unwrap()),
    )
    .unwrap_or_else(|error| panic!("the dimension type {name} is loaded: {error}"))
}

pub fn preset(name: impl std::fmt::Display) -> Dimensions {
    let presets = test_registries()
        .registry::<WorldPreset>()
        .expect("the presets are loaded");
    presets
        .by_name(&ResourceLocationBuf::read(&name.to_string()).unwrap())
        .and_then(|id| presets.get(id))
        .unwrap_or_else(|| panic!("the preset {name} is loaded"))
        .dimensions
        .clone()
}

pub fn baked(
    dimensions: &Dimensions,
    registries: &Registries,
) -> Vec<(ResourceKeyBuf<Dimension>, DimensionEntry)> {
    bake(dimensions, registries).expect("a list with an overworld bakes")
}

pub fn dimension_list_with_extra() -> DimensionList {
    use mcrs_minecraft_game_registries::worldgen::chunk_generator::ChunkGenerator;

    let mut dimensions = preset(mcrs_minecraft_game_registries::world_preset_keys::NORMAL);
    dimensions.insert(
        ResourceKeyBuf::from_location("test:extra".parse().unwrap()),
        DimensionEntry {
            dimension_type: dimension_type(
                mcrs_minecraft_dimension::dimension_type_keys::OVERWORLD,
            ),
            generator: ChunkGenerator::Debug,
        },
    );
    DimensionList::new(
        baked(&dimensions, test_registries())
            .into_iter()
            .map(|(key, entry)| (key, entry.dimension_type)),
    )
}

pub fn update_until_playing(app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(45);
    while *app.world().resource::<State<AppState>>().get() != AppState::Playing {
        assert!(Instant::now() < deadline, "never reached Playing");
        app.update();
    }
}

pub fn client_info_with_view_distance(view_distance: u8) -> ClientInfo {
    ClientInfo {
        locale: "en_us".to_owned(),
        view_distance,
        chat_mode: ChatMode::Enabled,
    }
}

pub use mcrs_minecraft_region_disk::{CorpusBlockStates, RegistryBiomes};

pub use mcrs_minecraft_worldgen_generator::staging::SectionData;

pub fn column_sections(
    mut saved: Vec<mcrs_minecraft_anvil::Section>,
    y_sections: &[i32],
) -> Vec<Option<SectionData>> {
    y_sections
        .iter()
        .map(|&y| {
            let (blocks, biomes) = saved
                .iter()
                .position(|section| i32::from(section.y) == y)
                .map(|index| {
                    let section = saved.swap_remove(index);
                    (section.block_states, section.biomes)
                })
                .unwrap_or_default();
            Some((
                mcrs_minecraft_chunk::VoxelPalette(blocks.unwrap_or_default()),
                mcrs_minecraft_chunk::VoxelPalette(biomes.unwrap_or_default()),
            ))
        })
        .collect()
}

pub fn saved_block_entities(
    chunk: &mcrs_minecraft_anvil::Chunk,
) -> Result<Vec<mcrs_minecraft_block_entity::GeneratedBlockEntity>, mcrs_minecraft_nbt::Error> {
    chunk
        .block_entities
        .iter()
        .filter(|compound| {
            compound
                .get_string("id")
                .and_then(mcrs_minecraft_block_entity::GeneratedBlockEntity::kind_of)
                .is_some()
        })
        .map(mcrs_minecraft_block_entity::GeneratedBlockEntity::from_compound)
        .collect()
}

pub fn chats(packets: &[PacketPayload]) -> Vec<Text> {
    packets
        .iter()
        .filter_map(|packet| match packet {
            PacketPayload::SystemChat(chat) => {
                Some(chat.content.to_text().unwrap().map(&ItemHoverMap).unwrap())
            }
            _ => None,
        })
        .collect()
}

pub fn chats_to(server: &mut PlayServer, anchor: Entity) -> Vec<Text> {
    let session = server.session_of(anchor).unwrap();
    let packets: Vec<PacketPayload> = server
        .ticks_all(2)
        .into_iter()
        .filter(|packet| matches!(&packet.target, PacketTarget::PlayerSet(set) if set.contains(&session)))
        .map(|packet| packet.data)
        .collect();
    chats(&packets)
}

pub fn reply(key: &'static str) -> Text {
    Text::translate(key, Vec::<Text>::new())
}
