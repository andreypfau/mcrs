use std::sync::Arc;

use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, IoTaskPool, Task, futures::check_ready};
use mcrs_minecraft_block::definition::{BlockDefinitions, Blocks};
use mcrs_minecraft_client_gui::inflate_zip::inflate_zip;
use mcrs_minecraft_font::{ClientLanguage, Font, FontOptions};
use mcrs_minecraft_gui_atlas::StitchRequests;
use mcrs_minecraft_mesh::block::BlockInfo;
use mcrs_minecraft_model::atlas::SpriteArray;
use mcrs_minecraft_model::block_catalog::{self, Catalog};
use mcrs_minecraft_model::item_model_bake::{ItemModels, bake_all as bake_items};
use mcrs_minecraft_model::resource_set::{PackLoadError, ResourceSet};
use mcrs_minecraft_render::{
    Animation, AtlasUpdate, STILL, SpriteEntry, SpriteUpload, Upload, Uploads,
};

#[derive(Resource)]
pub struct BlockCatalog {
    pack: PackLoad,
    catalog: Option<Catalog>,
    blocks: Arc<Vec<BlockInfo>>,
    baked: Vec<bool>,
    to_bake: Vec<u16>,
    baking: Option<Task<Baked>>,
    foreign_states: bool,
    failures: usize,
    sprites: usize,
    sent: Vec<u32>,
    items_baked: bool,
}

enum PackLoad {
    Pending,
    Loading(Task<Result<ResourceSet, PackLoadError>>),
    Ready(Arc<ResourceSet>),
}

struct Baked {
    catalog: Catalog,
    blocks: Vec<BlockInfo>,
    sprites: Option<Upload>,
    items: Option<ItemModels>,
}

pub fn load_gui_atlas(
    catalog: Res<BlockCatalog>,
    requests: Res<StitchRequests>,
    mut commands: Commands,
) {
    if let Some(pack) = catalog.pack()
        && let Err(reason) = load_gui(pack, &requests, commands.reborrow())
    {
        panic!("cannot load the GUI: {reason}");
    }
}

fn load_gui(
    pack: &ResourceSet,
    requests: &StitchRequests,
    mut commands: Commands,
) -> Result<(), String> {
    let pack = pack.files();
    let loaded = Font::load(pack, FontOptions::default(), inflate_zip).map_err(|failure| {
        for notice in &failure.notices {
            warn!("{notice}");
        }
        format!("the font: {}", failure.error)
    })?;
    for notice in &loaded.notices {
        warn!("{notice}");
    }
    let font = loaded.font;
    mcrs_minecraft_gui_atlas::load_gui_atlas(pack, &font, requests, commands.reborrow())
        .map_err(|error| error.to_string())?;
    let language =
        ClientLanguage::load(pack).map_err(|error| format!("the translations: {error}"))?;
    commands.insert_resource(font);
    commands.insert_resource(language);
    Ok(())
}

impl BlockCatalog {
    pub fn pack(&self) -> Option<&Arc<ResourceSet>> {
        match &self.pack {
            PackLoad::Ready(pack) => Some(pack),
            _ => None,
        }
    }

    pub(crate) fn new() -> Self {
        Self {
            pack: PackLoad::Pending,
            catalog: Some(block_catalog::empty()),
            blocks: Arc::new(Vec::new()),
            baked: Vec::new(),
            to_bake: Vec::new(),
            baking: None,
            foreign_states: false,
            failures: 0,
            sprites: 0,
            sent: Vec::new(),
            items_baked: false,
        }
    }

    #[must_use]
    pub(crate) fn idle(&self) -> bool {
        self.to_bake.is_empty() && self.baking.is_none()
    }

    #[must_use]
    pub(crate) fn shared_blocks(&self) -> Arc<Vec<BlockInfo>> {
        self.blocks.clone()
    }

    #[cfg(test)]
    pub(crate) fn catch_up(&mut self) {
        self.blocks = Arc::new(vec![BlockInfo::default()]);
        self.to_bake.clear();
    }

    #[cfg(test)]
    pub(crate) fn ready_pack(&mut self, pack: Arc<ResourceSet>) {
        self.pack = PackLoad::Ready(pack);
    }

    pub(crate) fn caught_up(&self) -> bool {
        self.to_bake.is_empty() && self.baking.is_none() && !self.blocks.is_empty()
    }

    pub(crate) fn cover(&mut self, definitions: &BlockDefinitions) {
        if self.baked.len() < definitions.state_count() {
            self.baked.resize(definitions.state_count(), false);
        }
    }

    pub(crate) fn owe(&mut self, state: u16) {
        match self.baked.get_mut(state as usize) {
            Some(true) => {}
            Some(seen) => {
                *seen = true;
                self.to_bake.push(state);
            }
            None if self.foreign_states => {}
            None => {
                self.foreign_states = true;
                error!(
                    state,
                    "the server names block states this corpus has no \
                     definition for; they are drawn as air"
                );
            }
        }
    }

    fn poll_pack(&mut self, assets: &AssetServer) -> Option<Arc<ResourceSet>> {
        match &mut self.pack {
            PackLoad::Pending => {
                let assets = assets.clone();
                self.pack = PackLoad::Loading(
                    IoTaskPool::get().spawn(async move { ResourceSet::load(&assets).await }),
                );
                None
            }
            PackLoad::Loading(task) => {
                let pack = check_ready(task)?
                    .unwrap_or_else(|reason| panic!("cannot read the resource pack: {reason}"));
                info!(files = pack.len(), "read the resource pack");
                for error in pack.block_entity_models().errors() {
                    warn!("block entity content error: {error}");
                }
                let pack = Arc::new(pack);
                self.pack = PackLoad::Ready(pack.clone());
                Some(pack)
            }
            PackLoad::Ready(pack) => Some(pack.clone()),
        }
    }

    fn start_baking(
        &mut self,
        pack: &Arc<ResourceSet>,
        definitions: &Blocks,
        pool: &'static AsyncComputeTaskPool,
    ) {
        let Some(mut catalog) = self.catalog.take() else {
            return;
        };
        let states = std::mem::take(&mut self.to_bake);
        let known = self.sprites;
        let sent = self.sent.clone();
        let definitions = definitions.clone();
        let pack = pack.clone();
        let bake_items_too = !self.items_baked;
        self.items_baked = true;
        self.baking = Some(pool.spawn(async move {
            block_catalog::extend(&pack, &mut catalog, &definitions, &states);
            let items = bake_items_too.then(|| {
                let started = bevy::platform::time::Instant::now();
                let items = bake_items(&pack, &mut catalog.sprites)
                    .unwrap_or_else(|reason| panic!("cannot bake the item models: {reason}"));
                info!(items = items.by_id.len(), elapsed = ?started.elapsed(), "baked the item models");
                items
            });
            let blocks = catalog.blocks.clone();
            let sprites = (catalog.sprites.len() != known).then(|| {
                let sprites = &catalog.sprites;
                Upload::Sprites(SpriteUpload {
                    atlases: sprites
                        .arrays()
                        .iter()
                        .enumerate()
                        .map(|(index, array)| {
                            let first = sent.get(index).copied().unwrap_or(0);
                            AtlasUpdate {
                                size: array.size,
                                layers: array.layers(),
                                first,
                                mips: array.mips(first as usize),
                            }
                        })
                        .collect(),
                    table_from: known as u32,
                    table: sprites.table()[known..]
                        .iter()
                        .map(|sprite| SpriteEntry {
                            array_layer: u32::from(sprite.array) << 16 | u32::from(sprite.layer),
                            animation: sprite.animation.map_or(STILL, u32::from),
                        })
                        .collect(),
                    animations: sprites
                        .animations()
                        .iter()
                        .map(|animation| Animation {
                            first_layer: u32::from(animation.first_layer),
                            count: animation.count,
                            frametime: animation.frametime,
                            interpolate: u32::from(animation.interpolate),
                        })
                        .collect(),
                })
            });
            Baked {
                catalog,
                blocks,
                sprites,
                items,
            }
        }));
    }

    fn publish(&mut self, baked: Baked, uploads: &Uploads) -> Option<ItemModels> {
        if let Some(sprites) = baked.sprites {
            self.sprites = baked.catalog.sprites.len();
            self.sent = baked
                .catalog
                .sprites
                .arrays()
                .iter()
                .map(SpriteArray::layers)
                .collect();
            uploads.push(sprites);
        }
        for failure in &baked.catalog.failures[self.failures..] {
            warn!("no model for {failure}");
        }
        self.failures = baked.catalog.failures.len();
        self.catalog = Some(baked.catalog);
        self.blocks = Arc::new(baked.blocks);
        baked.items
    }
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "allocates only on the frame that starts a bake for new block states or publishes its result"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(2))]
pub(crate) fn bake_catalog(
    mut catalog: ResMut<BlockCatalog>,
    uploads: Res<Uploads>,
    assets: Res<AssetServer>,
    definitions: Res<Blocks>,
    mut commands: Commands,
) {
    let catalog = &mut *catalog;
    let pack = catalog.poll_pack(&assets);
    if let Some(task) = catalog.baking.as_mut()
        && let Some(baked) = check_ready(task)
    {
        catalog.baking = None;
        if let Some(items) = catalog.publish(baked, &uploads) {
            commands.insert_resource(items);
        }
    }
    if let Some(pack) = pack
        && catalog.baking.is_none()
        && (!catalog.to_bake.is_empty() || !catalog.items_baked)
    {
        catalog.start_baking(&pack, &definitions, AsyncComputeTaskPool::get());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_section_is_meshed_before_the_catalog_reaches_the_states_it_holds() {
        let mut catalog = BlockCatalog::new();
        assert!(!catalog.caught_up(), "nothing has been baked yet");

        catalog.blocks = Arc::new(vec![BlockInfo::default()]);
        assert!(catalog.caught_up());

        catalog.to_bake.push(7);
        assert!(
            !catalog.caught_up(),
            "a state the catalog still owes holds the mesher back"
        );
    }
}
