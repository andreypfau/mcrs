use bevy::prelude::*;
use mcrs_minecraft_block::definition::{BlockDefinitions, BlockEntry, BlockStateFlags};
use mcrs_voxel::{BlockPos, BlockStateId};

const MENU_BLOCKS: [&str; 21] = [
    "minecraft:crafting_table",
    "minecraft:cartography_table",
    "minecraft:smithing_table",
    "minecraft:loom",
    "minecraft:stonecutter",
    "minecraft:grindstone",
    "minecraft:anvil",
    "minecraft:chipped_anvil",
    "minecraft:damaged_anvil",
    "minecraft:enchanting_table",
    "minecraft:furnace",
    "minecraft:smoker",
    "minecraft:blast_furnace",
    "minecraft:brewing_stand",
    "minecraft:beacon",
    "minecraft:barrel",
    "minecraft:dispenser",
    "minecraft:dropper",
    "minecraft:hopper",
    "minecraft:crafter",
    "minecraft:shulker_box",
];
const PORTALS: [&str; 3] = [
    "minecraft:nether_portal",
    "minecraft:end_portal",
    "minecraft:end_gateway",
];
const CHESTS: [&str; 2] = ["minecraft:chest", "minecraft:trapped_chest"];
const SHULKER_BOX_SUFFIX: &str = "_shulker_box";
const COPPER_CHEST_SUFFIX: &str = "copper_chest";
const LECTERN: &str = "minecraft:lectern";
const HAS_BOOK: &str = "has_book";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SpectatorBlock {
    #[default]
    Other,
    Target,
    Chest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BlockRole {
    Other,
    Target,
    Chest,
    Lectern,
}

#[derive(Resource, Debug, Default)]
pub(crate) struct SpectatorBlocks(Vec<SpectatorBlock>);

impl SpectatorBlocks {
    pub(crate) fn of(definitions: &BlockDefinitions) -> Self {
        let mut states = vec![SpectatorBlock::Other; definitions.state_count()];
        for entry in definitions.blocks() {
            let role = block_role(entry.identifier.as_str());
            for offset in 0..entry.state_count {
                let Some(state) = entry.state_at(offset) else {
                    continue;
                };
                if let Some(slot) = states.get_mut(state.index()) {
                    *slot = state_role(entry, state, role);
                }
            }
        }
        SpectatorBlocks(states)
    }

    pub(crate) fn is_target(
        &self,
        definitions: &BlockDefinitions,
        pos: BlockPos,
        block_at: impl Fn(BlockPos) -> BlockStateId,
    ) -> bool {
        match self
            .0
            .get(block_at(pos).index())
            .copied()
            .unwrap_or_default()
        {
            SpectatorBlock::Other => false,
            SpectatorBlock::Target => true,
            SpectatorBlock::Chest => !definitions
                .state(block_at(pos.offset(0, 1, 0)))
                .flags
                .contains(BlockStateFlags::REDSTONE_CONDUCTOR),
        }
    }
}

fn block_role(id: &str) -> BlockRole {
    if MENU_BLOCKS.contains(&id) || PORTALS.contains(&id) || id.ends_with(SHULKER_BOX_SUFFIX) {
        BlockRole::Target
    } else if CHESTS.contains(&id) || id.ends_with(COPPER_CHEST_SUFFIX) {
        BlockRole::Chest
    } else if id == LECTERN {
        BlockRole::Lectern
    } else {
        BlockRole::Other
    }
}

fn state_role(entry: &BlockEntry, state: BlockStateId, role: BlockRole) -> SpectatorBlock {
    match role {
        BlockRole::Other => SpectatorBlock::Other,
        BlockRole::Target => SpectatorBlock::Target,
        BlockRole::Chest => SpectatorBlock::Chest,
        BlockRole::Lectern => {
            if entry
                .value_of(state, HAS_BOOK)
                .is_some_and(|value| value.renders_to("true"))
            {
                SpectatorBlock::Target
            } else {
                SpectatorBlock::Other
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use mcrs_minecraft_block::block_keys::Block;
    use mcrs_minecraft_block::definition::build_block_definitions;

    use super::*;

    const CORPUS: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/mcrs/block_definition"
    );

    fn definitions() -> BlockDefinitions {
        let names: Vec<&str> = Block::ALL
            .iter()
            .map(|block| block.as_static_str())
            .collect();
        let mut files: Vec<(String, Vec<u8>)> = std::fs::read_dir(CORPUS)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "json")
            })
            .map(|path| (path.display().to_string(), std::fs::read(&path).unwrap()))
            .collect();
        files.sort();
        build_block_definitions(&names, files).unwrap().0
    }

    #[test]
    fn chr_show_002_the_spectator_target_blocks() {
        let definitions = definitions();
        let table = SpectatorBlocks::of(&definitions);
        let default = |name: &str| {
            definitions
                .default_state(&format!("minecraft:{name}"))
                .unwrap()
        };
        let lectern = definitions.block("minecraft:lectern").unwrap();
        let with_book = lectern
            .with_text(lectern.default_state_id, HAS_BOOK, "true")
            .unwrap();
        let without_book = lectern
            .with_text(lectern.default_state_id, HAS_BOOK, "false")
            .unwrap();
        let at = BlockPos::new(0, 0, 0);
        let cases = [
            ("crafting table", default("crafting_table"), "air", true),
            (
                "a coloured shulker box",
                default("red_shulker_box"),
                "stone",
                true,
            ),
            ("a lectern with a book", with_book, "air", true),
            ("a lectern without a book", without_book, "air", false),
            ("nether portal", default("nether_portal"), "air", true),
            ("a free chest", default("chest"), "air", true),
            ("a chest under glass", default("chest"), "glass", true),
            ("a chest under stone", default("chest"), "stone", false),
            ("a free copper chest", default("copper_chest"), "air", true),
            (
                "a copper chest under stone",
                default("copper_chest"),
                "stone",
                false,
            ),
            ("ender chest", default("ender_chest"), "air", false),
            ("fletching table", default("fletching_table"), "air", false),
            ("stone", default("stone"), "air", false),
        ];
        for (name, state, above, expected) in cases {
            let above = default(above);
            let block_at = |pos: BlockPos| if pos == at { state } else { above };
            assert_eq!(
                table.is_target(&definitions, at, block_at),
                expected,
                "{name}"
            );
        }
    }
}
