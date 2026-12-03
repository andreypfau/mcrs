use std::sync::Arc;
use std::time::Duration;

use bevy::platform::collections::HashMap;
use bevy::tasks::AsyncComputeTaskPool;
use mcrs_minecraft_block::definition::Blocks;

use super::*;
use crate::cave::CaveCull;
use crate::stream::{MeshPacing, StreamPlugin, refocus};
use crate::streaming::Streaming;
use mcrs_minecraft_chunk::PalettedContainer;
use mcrs_minecraft_mesh::SectionDraw;

fn budget() -> Budget {
    Budget {
        quads: 1 << 12,
        models: 1 << 12,
        faces: 1 << 16,
        groups: 1 << 12,
        sections: 1 << 8,
        upload: 0,
        upload_time: Duration::ZERO,
        tint_size: [512; 2],
    }
}

fn loader() -> Loader {
    Loader::new(&budget())
}

fn adopt(loader: &mut Loader, store: &mut ColumnStore, drawn: &mut Messages<SectionDrawn>) {
    let mut catalog = BlockCatalog::new();
    let mut tints = ColumnTints::new([512; 2]);
    let mut changes = Vec::new();
    store.drain_changes(&mut changes);
    catalog.cover(&mcrs_minecraft_engine_registries::test_corpus().0.0);
    loader.adopt(
        &changes,
        store,
        &mut catalog,
        &mut tints,
        &StreamFocus::default(),
        drawn,
    );
}

fn one_greedy_group(section: [i32; 3], slot: u32, quads: u32) -> SectionMesh {
    let mut draws = [Default::default(); DrawKind::COUNT];
    draws[0] = SectionDraw {
        group_count: 1,
        quad_count: quads,
    };
    SectionMesh {
        section,
        greedy: vec![[0; QUAD_WORDS]; quads as usize],
        faces: vec![[0; mcrs_minecraft_mesh::pack::FACE_WORDS]; 4],
        models: Vec::new(),
        groups: vec![Group {
            quad_base: 0,
            quad_count: quads,
            section: slot,
            face: 0,
            bounds: 0,
        }],
        draws,
        connectivity: mcrs_minecraft_mesh::OPEN,
    }
}

#[test]
fn two_sections_at_a_threshold_cannot_take_each_others_room() {
    let (near, far) = (100.0, 100.0 + HYSTERESIS + 1.0);
    assert!(
        worth_evicting(far, near),
        "the far one gives way to the near one"
    );
    assert!(!worth_evicting(near, far), "and never the other way round");

    for other in [100.0, 100.5, 100.0 + HYSTERESIS] {
        assert!(!worth_evicting(other, near));
        assert!(!worth_evicting(near, other));
    }
}

#[test]
fn one_draw_a_bucket_covers_every_section_placed_in_it() {
    let mut loader = loader();
    let mut drawn = Messages::<SectionDrawn>::default();
    let mut gpu = Gpu::default();

    for (slot, (at, quads)) in [([0, 0, 0], 3), ([1, 0, 0], 5)].into_iter().enumerate() {
        loader
            .place(
                one_greedy_group(at, slot as u32, quads),
                slot as u32,
                &mut drawn,
            )
            .unwrap_or_else(|_| panic!("the arena has room"));
    }
    gpu.flush(&mut loader, |_| {});
    assert_eq!(
        gpu.draws.len(),
        DrawKind::COUNT,
        "one draw a bucket, however many sections"
    );
    assert_eq!(gpu.draws[0].quad_count, 8);
    assert_eq!(
        gpu.drawn().iter().map(|g| g.quad_count).collect::<Vec<_>>(),
        [3, 5],
        "the blend order of a bucket runs across the sections in it"
    );

    loader.evict([0, 0, 0], &mut drawn);
    gpu.flush(&mut loader, |_| {});
    assert_eq!(gpu.draws[0].group_count, 1);
    assert_eq!(gpu.draws[0].quad_count, 5);
    assert_eq!(
        gpu.drawn().iter().map(|g| g.quad_count).collect::<Vec<_>>(),
        [5],
        "what the evicted section held is given back, not left as a hole"
    );
}

fn flushed(loader: &mut Loader, focus: &StreamFocus) -> Vec<Placement> {
    let uploads = Uploads::default();
    loader.flush_to(&uploads, focus);
    std::iter::from_fn(|| uploads.pop())
        .filter_map(|upload| match upload {
            Upload::Geometry(placement) => Some(placement),
            _ => None,
        })
        .collect()
}

#[derive(Default)]
struct Gpu {
    quads: HashMap<u64, [i32; 3]>,
    slots: HashMap<u32, [i32; 3]>,
    groups: HashMap<u64, Group>,
    draws: Vec<Draw>,
}

impl Gpu {
    fn flush(&mut self, loader: &mut Loader, mut check: impl FnMut(&Self)) {
        for placement in flushed(loader, &StreamFocus::default()) {
            if let Some(desc) = placement.sections.1.first() {
                let first = placement.quads.0 / (QUAD_WORDS * 4) as u64;
                for quad in first..first + placement.quads.1.len() as u64 {
                    self.quads.insert(quad, desc.section);
                    self.check(&mut check);
                }
                let slot = placement.sections.0 / size_of::<SectionDesc>() as u64;
                self.slots.insert(slot as u32, desc.section);
                self.check(&mut check);
            }
            for (offset, records) in placement.groups {
                let first = offset / size_of::<Group>() as u64;
                for (at, record) in (first..).zip(records) {
                    self.land_record(at, record, &mut check);
                }
            }
            if let Some(draws) = placement.draws {
                self.draws = draws;
                self.check(&mut check);
            }
        }
    }

    fn land_record(&mut self, at: u64, record: Group, check: &mut impl FnMut(&Self)) {
        for word in 0..5 {
            let held = self.groups.entry(at).or_default();
            match word {
                0 => held.quad_base = record.quad_base,
                1 => held.quad_count = record.quad_count,
                2 => held.section = record.section,
                3 => held.face = record.face,
                _ => held.bounds = record.bounds,
            }
            self.check(check);
        }
    }

    fn check(&self, check: &mut impl FnMut(&Self)) {
        for group in self.drawn() {
            let section = self.slots.get(&group.section);
            for quad in group.quad_base..group.quad_base + group.quad_count {
                assert_eq!(
                    self.quads.get(&u64::from(quad)),
                    section,
                    "a drawn record reads only quads the mesh of its own section wrote"
                );
            }
        }
        check(self);
    }

    fn drawn(&self) -> Vec<Group> {
        let Some(greedy) = self.draws.first() else {
            return Vec::new();
        };
        (greedy.first_group..greedy.first_group + greedy.group_count)
            .filter_map(|index| self.groups.get(&u64::from(index)).copied())
            .filter(|group| group.quad_count != 0)
            .collect()
    }

    fn drawn_sections(&self) -> Vec<[i32; 3]> {
        self.drawn()
            .iter()
            .filter_map(|group| self.slots.get(&group.section).copied())
            .collect()
    }
}

fn blended_sections(loader: &Loader, bucket: usize) -> Vec<[i32; 3]> {
    loader.buckets[bucket]
        .groups
        .iter()
        .filter(|group| group.quad_count != 0)
        .map(|group| loader.owners[group.section as usize])
        .collect()
}

#[test]
fn blended_records_run_from_the_farthest_section_whatever_order_they_landed_in() {
    let blended_bucket = (0..DrawKind::COUNT).find(|&index| blended(index)).unwrap();
    let mut loader = loader();
    let mut drawn = Messages::<SectionDrawn>::default();
    let mut focus = refocus(&mut loader, StreamFocus::default(), Vec3::splat(8.0));

    let landed = [[1, 0, 0], [-3, 0, 0], [0, 0, 2], [3, 0, 0], [0, 1, 0]];
    for (slot, at) in landed.into_iter().enumerate() {
        let mut mesh = one_greedy_group(at, slot as u32, 1);
        mesh.draws.swap(0, blended_bucket);
        loader
            .place(mesh, slot as u32, &mut drawn)
            .unwrap_or_else(|_| panic!("the arena has room"));
    }
    flushed(&mut loader, &focus);
    assert_eq!(
        blended_sections(&loader, blended_bucket),
        [[-3, 0, 0], [3, 0, 0], [0, 0, 2], [0, 1, 0], [1, 0, 0]],
        "farthest first, and a tie in distance goes by position"
    );

    focus = refocus(&mut loader, focus, Vec3::new(4.0 * 16.0 + 8.0, 8.0, 8.0));
    flushed(&mut loader, &focus);
    assert_eq!(
        blended_sections(&loader, blended_bucket),
        [[-3, 0, 0], [0, 0, 2], [0, 1, 0], [1, 0, 0], [3, 0, 0]],
        "a camera in another section orders them again"
    );

    loader.evict([0, 1, 0], &mut drawn);
    flushed(&mut loader, &focus);
    assert_eq!(
        blended_sections(&loader, blended_bucket),
        [[-3, 0, 0], [0, 0, 2], [1, 0, 0], [3, 0, 0]],
        "an evicted section takes its own records with it and nobody else's"
    );
}

fn greedy_groups(section: [i32; 3], slot: u32, counts: [u32; 3]) -> SectionMesh {
    let mut draws = [SectionDraw::default(); DrawKind::COUNT];
    for (index, count) in counts.iter().enumerate() {
        draws[index * 2] = SectionDraw {
            group_count: *count,
            quad_count: *count,
        };
    }
    let total = counts.iter().sum::<u32>();
    SectionMesh {
        section,
        greedy: vec![[0; QUAD_WORDS]; total as usize],
        faces: vec![[0; mcrs_minecraft_mesh::pack::FACE_WORDS]; 4],
        models: Vec::new(),
        groups: (0..total)
            .map(|quad| Group {
                quad_base: quad,
                quad_count: 1,
                section: slot,
                face: 0,
                bounds: 0,
            })
            .collect(),
        draws,
        connectivity: mcrs_minecraft_mesh::OPEN,
    }
}

#[test]
fn buckets_growing_together_reach_every_record_the_arena_has_room_for() {
    let mut loader = Loader::new(&Budget {
        quads: 1 << 12,
        models: 1 << 12,
        faces: 1 << 14,
        groups: 1 << 13,
        sections: 1 << 10,
        upload: 0,
        upload_time: Duration::ZERO,
        tint_size: [512; 2],
    });
    let mut drawn = Messages::<SectionDrawn>::default();

    let counts = [1u32, 3, 2];
    let placed = 342u32;
    let mut draws = Vec::new();
    for index in 0..placed {
        loader
            .place(
                greedy_groups([index as i32, 0, 0], index, counts),
                index,
                &mut drawn,
            )
            .unwrap_or_else(|_| panic!("the arena has room"));
        draws = flushed(&mut loader, &StreamFocus::default())
            .into_iter()
            .find_map(|placement| placement.draws)
            .expect("a flush hands over the whole draw list");
    }

    assert_eq!(
        [
            draws[0].group_count,
            draws[2].group_count,
            draws[4].group_count
        ],
        counts.map(|count| count * placed),
        "every record placed is one the draw reaches"
    );
}

#[test]
fn the_queue_serves_the_nearest_section_first_wherever_the_camera_has_gone() {
    let mut sections = Sections::default();
    let camera = [0, 0, 0];
    for at in [[40, 0, 0], [3, 0, 0], [12, 0, 0], [-7, 0, 0]] {
        sections.enqueue(at, camera);
    }
    sections.dequeue([3, 0, 0]);
    assert_eq!(sections.pop_nearest(camera), Some([-7, 0, 0]));
    assert_eq!(
        sections.pop_nearest([36, 0, 0]),
        Some([40, 0, 0]),
        "the camera moved past the step, so the order follows it"
    );
    assert_eq!(sections.pop_nearest([36, 0, 0]), Some([12, 0, 0]));
    assert_eq!(sections.pop_nearest([36, 0, 0]), None);
    assert_eq!(sections.queued(), 0);
}

#[test]
fn a_section_waiting_for_room_is_queued_again_but_one_being_meshed_is_not() {
    let mut sections = Sections::default();
    let (waiting, meshing) = ([1, 0, 0], [2, 0, 0]);
    sections.defer(waiting);
    sections.start_meshing(meshing);

    sections.enqueue(meshing, [0; 3]);
    sections.requeue_deferred([0; 3]);
    assert_eq!(sections.work(waiting), Work::Queued);
    assert!(sections.is_meshing(meshing));
    assert_eq!(sections.queued(), 1);
    assert_eq!(sections.pop_nearest([0; 3]), Some(waiting));
    assert_eq!(sections.pop_nearest([0; 3]), None);
}

#[test]
fn columns_the_server_takes_back_or_completes_reach_the_loader() {
    a_section_is_queued_when_the_last_of_its_neighbours_arrives_not_when_it_does();
    a_mesh_read_out_of_a_column_the_server_took_back_is_thrown_away();
    a_column_taken_back_before_it_is_adopted_leaves_the_section_count_where_it_was();
}

fn a_section_is_queued_when_the_last_of_its_neighbours_arrives_not_when_it_does() {
    let extent = Extent {
        min_section_y: 0,
        sections: 1,
    };
    let stone = || stone_column(1);

    let mut loader = loader();
    let mut drawn = Messages::<SectionDrawn>::default();
    let mut store = ColumnStore::default();
    store.enter(extent);

    let mut order: Vec<ColumnPos> = (-1..=1)
        .flat_map(|x| (-1..=1).map(move |z| ColumnPos::new(x, z)))
        .collect();
    let last = order.pop().expect("nine columns");
    for pos in &order {
        store.insert(*pos, stone());
    }
    adopt(&mut loader, &mut store, &mut drawn);
    assert_eq!(
        loader.sections.queued(),
        0,
        "no column is surrounded yet, so nothing is meshable"
    );

    store.insert(last, stone());
    adopt(&mut loader, &mut store, &mut drawn);
    assert!(
        loader.sections.work([0, 0, 0]) == Work::Queued,
        "the centre column arrived first; only its last neighbour makes it meshable"
    );
    assert_ne!(
        last,
        ColumnPos::new(0, 0),
        "the arrival that unblocked the centre was a neighbour, not the centre itself"
    );

    assert_eq!(
        loader.take_wanted(8, &store, &StreamFocus::default()),
        vec![[0, 0, 0]]
    );
    assert!(
        loader
            .take_wanted(8, &store, &StreamFocus::default())
            .is_empty(),
        "a section handed out once is not handed out again"
    );
}

fn relit_fixture(meshes: usize) -> (Loader, ColumnStore) {
    use mcrs_minecraft_client_world::column::Column;
    use mcrs_minecraft_client_world::extent::Extent;
    use mcrs_minecraft_client_world::section::Section;

    let stone = mcrs_voxel::BlockStateId::checked(1, 2).expect("a state past air");
    let mut store = ColumnStore::default();
    store.enter(Extent {
        min_section_y: 0,
        sections: 1,
    });
    for x in -1..=1 {
        for z in -1..=1 {
            let section = Section {
                blocks: Box::new([stone; mcrs_minecraft_mesh::SECTION_VOLUME]),
                biomes: PalettedContainer::Homogeneous(0),
                states: vec![stone],
            };
            store.insert(ColumnPos::new(x, z), Column::unlit(0, vec![Some(section)]));
        }
    }
    let loader = Loader::new(&Budget {
        quads: 4 * meshes,
        models: 1 << 12,
        faces: 1 << 16,
        groups: 1 << 12,
        sections: 1 << 8,
        upload: 0,
        upload_time: Duration::ZERO,
        tint_size: [512; 2],
    });
    (loader, store)
}

fn land_mesh(loader: &mut Loader, at: [i32; 3], drawn: &mut Messages<SectionDrawn>) -> u32 {
    let slot = loader.take_slot().expect("a free slot");
    loader.sections.dequeue(at);
    loader.land(
        one_greedy_group(at, slot, 3),
        slot,
        &StreamFocus::default(),
        drawn,
    );
    slot
}

#[test]
fn no_frame_draws_a_hole_or_foreign_quads_where_a_relit_section_is_replaced() {
    let (mut loader, mut store) = relit_fixture(4);
    let mut drawn = Messages::<SectionDrawn>::default();
    let mut gpu = Gpu::default();
    adopt(&mut loader, &mut store, &mut drawn);
    let (relit, far) = ([0, 0, 0], [40, 0, 0]);
    let mut slot = land_mesh(&mut loader, relit, &mut drawn);
    for at in [far, [1, 0, 0], [-1, 0, 0]] {
        land_mesh(&mut loader, at, &mut drawn);
    }
    gpu.flush(&mut loader, |_| {});

    for _ in 0..2 {
        loader.stale.insert(relit);
        loader.remesh_stale(&store, &StreamFocus::default(), &mut drawn);
        assert!(
            loader.sections.work(relit) == Work::Queued,
            "the section is meshed again"
        );
        let old = slot;
        slot = land_mesh(&mut loader, relit, &mut drawn);
        gpu.flush(&mut loader, |gpu| {
            assert!(
                gpu.drawn_sections().contains(&relit),
                "the relit section is drawn after every word that lands"
            );
        });
        assert_eq!(
            gpu.drawn_sections()
                .iter()
                .filter(|&&at| at == relit)
                .count(),
            1,
            "the new mesh takes the place of the old one"
        );
        assert!(
            loader.free_slots.contains(&old),
            "and the old mesh gives its slot back"
        );
    }
    assert!(!gpu.drawn_sections().contains(&far));
    assert_eq!(
        loader.quads.held(),
        3 * 4,
        "the old mesh gives its room back"
    );
}

#[test]
fn a_relit_section_in_a_full_arena_takes_the_room_of_the_mesh_it_replaces() {
    let (mut loader, mut store) = relit_fixture(1);
    let mut drawn = Messages::<SectionDrawn>::default();
    let mut gpu = Gpu::default();
    adopt(&mut loader, &mut store, &mut drawn);
    let relit = [0, 0, 0];
    land_mesh(&mut loader, relit, &mut drawn);
    gpu.flush(&mut loader, |_| {});

    loader.stale.insert(relit);
    loader.remesh_stale(&store, &StreamFocus::default(), &mut drawn);
    let new = land_mesh(&mut loader, relit, &mut drawn);
    gpu.flush(&mut loader, |_| {});
    assert_eq!(
        loader.sections.resident(relit).map(|held| held.slot),
        Some(new),
        "the new mesh is placed rather than left waiting for room nobody gives back"
    );
    assert_eq!(gpu.drawn_sections(), [relit]);
}

fn a_mesh_read_out_of_a_column_the_server_took_back_is_thrown_away() {
    let stone = || stone_column(1);

    let mut loader = loader();
    let mut drawn = Messages::<SectionDrawn>::default();
    let mut store = ColumnStore::default();
    store.enter(Extent {
        min_section_y: 0,
        sections: 1,
    });
    for x in -1..=1 {
        for z in -1..=1 {
            store.insert(ColumnPos::new(x, z), stone());
        }
    }
    adopt(&mut loader, &mut store, &mut drawn);

    let centre = [0, 0, 0];
    let slot = loader.take_slot().expect("a free slot");
    loader.sections.dequeue(centre);
    loader.sections.start_meshing(centre);

    store.remove(ColumnPos::new(0, 0));
    adopt(&mut loader, &mut store, &mut drawn);
    assert!(
        loader.discard_orphan(centre, slot, &store, &StreamFocus::default()),
        "the mesh was read out of a column nobody holds any more"
    );
    assert!(
        loader.sections.resident(centre).is_none(),
        "so it is not drawn"
    );
    assert_eq!(loader.free_slots, vec![slot], "and its slot goes back");
    assert!(
        loader.sections.work(centre) != Work::Queued,
        "with the column gone there is nothing to mesh again"
    );

    loader.sections.start_meshing(centre);
    store.insert(ColumnPos::new(0, 0), stone());
    store.remove(ColumnPos::new(0, 0));
    store.insert(ColumnPos::new(0, 0), stone());
    adopt(&mut loader, &mut store, &mut drawn);
    assert!(
        loader.sections.work(centre) != Work::Queued,
        "the arrival cannot queue a section a task still holds"
    );
    assert!(loader.discard_orphan(centre, slot, &store, &StreamFocus::default()));
    assert!(
        loader.sections.work(centre) == Work::Queued,
        "the column is back, so the section is meshed again out of what it holds now"
    );
}

fn a_column_taken_back_before_it_is_adopted_leaves_the_section_count_where_it_was() {
    use mcrs_minecraft_client_world::column::Column;
    use mcrs_minecraft_client_world::extent::Extent;
    use mcrs_minecraft_client_world::section::Section;

    let mut loader = loader();
    let mut drawn = Messages::<SectionDrawn>::default();
    let mut store = ColumnStore::default();
    store.enter(Extent {
        min_section_y: 0,
        sections: 1,
    });

    let pos = ColumnPos::new(0, 0);
    store.insert(
        pos,
        Column::unlit(
            0,
            vec![Some(Section {
                blocks: Box::new(
                    [mcrs_voxel::BlockStateId::checked(1, 2).expect("a state past air");
                        mcrs_minecraft_mesh::SECTION_VOLUME],
                ),
                biomes: PalettedContainer::Homogeneous(0),
                states: vec![mcrs_voxel::BlockStateId::checked(1, 2).expect("a state past air")],
            })],
        ),
    );
    store.remove(pos);
    adopt(&mut loader, &mut store, &mut drawn);

    assert_eq!(
        loader.sections_total, 0,
        "a column the server took back before the frame that adopts it counts for as much \
         on the way out as it did on the way in"
    );
}

#[test]
fn a_column_wraps_into_the_tint_window_wherever_it_is() {
    let tints = ColumnTints::new([512; 2]);
    assert_eq!(tints.corner(ColumnPos::new(0, 0)), [0, 0]);
    assert_eq!(tints.corner(ColumnPos::new(31, 1)), [496, 16]);
    assert_eq!(tints.corner(ColumnPos::new(32, 0)), [0, 0]);
    assert_eq!(tints.corner(ColumnPos::new(-1, -33)), [496, 496]);
    assert_eq!(tints.corner(ColumnPos::new(1_000_000, 0)), [0, 0]);
}

#[test]
fn a_column_that_arrives_before_the_camera_is_kept_for_the_mesher() {
    let mut app = App::new();
    app.add_plugins(StreamPlugin::new(
        Arc::new(budget()),
        Uploads::default(),
        MeshPacing {
            per_frame: 1,
            in_flight: 1,
        },
    ))
    .init_resource::<ColumnStore>()
    .insert_resource(Blocks(Arc::clone(
        &mcrs_minecraft_engine_registries::test_corpus().0.0,
    )))
    .add_message::<ColumnChange>()
    .add_message::<mcrs_minecraft_network::client::ConnectionEnded>();
    let pos = ColumnPos::new(2, 3);
    app.world_mut().write_message(ColumnChange::Arrived(
        pos,
        Arc::new(mcrs_minecraft_client_world::column::Column::unlit(
            0,
            Vec::new(),
        )),
    ));
    for _ in 0..3 {
        app.update();
    }
    app.world_mut()
        .spawn((Camera3d::default(), GlobalTransform::default()));
    app.update();

    assert_eq!(app.world().resource::<Loader>().columns, 1);
}

#[test]
fn a_section_the_loader_lays_and_evicts_reaches_the_cave() {
    let mut app = App::new();
    app.add_plugins(StreamPlugin::new(
        Arc::new(budget()),
        Uploads::default(),
        MeshPacing {
            per_frame: 1,
            in_flight: 1,
        },
    ))
    .insert_resource(CaveCull::new(1 << 8, true))
    .add_message::<mcrs_minecraft_network::client::ConnectionEnded>();
    let at = [1, 0, 1];
    let draw = |app: &mut App, step: fn(&mut Loader, &mut Messages<SectionDrawn>)| {
        app.world_mut()
            .resource_scope(|world, mut loader: Mut<Loader>| {
                step(
                    &mut loader,
                    &mut world.resource_mut::<Messages<SectionDrawn>>(),
                );
            });
        app.update();
        app.world_mut().resource_mut::<CaveCull>().walked_slot(at)
    };

    let laid = draw(&mut app, |loader, drawn| {
        loader
            .place(one_greedy_group([1, 0, 1], 5, 1), 5, drawn)
            .unwrap_or_else(|_| panic!("the arena has room"));
    });
    assert_eq!(laid, Some(5), "the cave lays the section the loader placed");

    let forgotten = draw(&mut app, |loader, drawn| loader.evict([1, 0, 1], drawn));
    assert_eq!(
        forgotten,
        Some(NO_SLOT),
        "and forgets it when the loader evicts it"
    );
}

fn stream_app(budget: Budget, pacing: MeshPacing) -> App {
    let mut app = App::new();
    app.add_plugins((
        bevy::app::TaskPoolPlugin::default(),
        StreamPlugin::new(Arc::new(budget), Uploads::default(), pacing),
    ))
    .init_resource::<ColumnStore>()
    .insert_resource(Blocks(Arc::clone(
        &mcrs_minecraft_engine_registries::test_corpus().0.0,
    )))
    .insert_resource(CaveCull::new(1 << 8, true))
    .add_message::<ColumnChange>()
    .add_message::<mcrs_minecraft_network::client::ConnectionEnded>();
    app.world_mut().spawn((
        Camera3d::default(),
        GlobalTransform::from_translation(Vec3::splat(8.0)),
    ));
    app.update();
    app
}

fn status(app: &mut App) -> Status {
    use bevy::ecs::system::RunSystemOnce;
    app.world_mut()
        .run_system_once(|streaming: Streaming| streaming.status())
        .expect("the stream resources exist")
}

fn stone_column(sections: usize) -> mcrs_minecraft_client_world::column::Column {
    use mcrs_minecraft_client_world::column::Column;
    use mcrs_minecraft_client_world::section::Section;

    let stone = mcrs_voxel::BlockStateId::checked(1, 2).expect("a state past air");
    let section = || {
        Some(Section {
            blocks: Box::new([stone; mcrs_minecraft_mesh::SECTION_VOLUME]),
            biomes: PalettedContainer::Homogeneous(0),
            states: vec![stone],
        })
    };
    Column::unlit(0, (0..sections).map(|_| section()).collect())
}

fn insert_columns(app: &mut App, columns: impl IntoIterator<Item = ColumnPos>, sections: usize) {
    let mut changes = Vec::new();
    let mut store = app.world_mut().resource_mut::<ColumnStore>();
    if store.extent().is_none() {
        store.enter(Extent {
            min_section_y: 0,
            sections,
        });
    }
    for pos in columns {
        store.insert(pos, stone_column(sections));
    }
    store.drain_changes(&mut changes);
    app.world_mut().write_message_batch(changes);
    app.update();
}

fn around_origin() -> impl Iterator<Item = ColumnPos> {
    (-1..=1).flat_map(|x| (-1..=1).map(move |z| ColumnPos::new(x, z)))
}

fn catch_up_catalog(app: &mut App) {
    app.world_mut().resource_mut::<BlockCatalog>().catch_up();
}

fn start_mesh(app: &mut App, at: [i32; 3]) -> u32 {
    let mut loader = app.world_mut().resource_mut::<Loader>();
    let slot = loader.take_slot().expect("a free slot");
    loader.sections.start_meshing(at);
    let mesh = one_greedy_group(at, slot, 3);
    let task = AsyncComputeTaskPool::get().spawn(async move { (mesh, Scratch::default()) });
    loader.meshing.push((at, slot, task));
    slot
}

fn finish_meshes(app: &App) {
    let loader = app.world().resource::<Loader>();
    while !loader.meshing.iter().all(|(_, _, task)| task.is_finished()) {
        std::thread::yield_now();
    }
}

fn resident(app: &App, at: [i32; 3]) -> bool {
    app.world()
        .resource::<Loader>()
        .sections
        .resident(at)
        .is_some()
}

fn waits_for_room(app: &App, at: [i32; 3]) -> bool {
    app.world().resource::<Loader>().sections.work(at) == Work::Deferred
}

fn room_for_one_mesh() -> Budget {
    Budget {
        quads: 4,
        ..budget()
    }
}

const ONE_AT_A_TIME: MeshPacing = MeshPacing {
    per_frame: 1,
    in_flight: 1,
};

const FAR: [i32; 3] = [40, 0, 0];
const NEAR: [i32; 3] = [0, 0, 0];

fn land_far_then_near(app: &mut App) {
    for at in [FAR, NEAR] {
        start_mesh(app, at);
        finish_meshes(app);
        app.update();
    }
}

#[test]
fn a_mesh_with_no_room_takes_the_place_of_the_farthest_resident_in_the_frame_it_lands() {
    let mut app = stream_app(room_for_one_mesh(), ONE_AT_A_TIME);
    land_far_then_near(&mut app);

    assert!(
        resident(&app, NEAR),
        "the near mesh is placed in the frame it lands"
    );
    assert!(!resident(&app, FAR), "in the room of the far one");
    assert_eq!(status(&mut app).evicted, 1);
    assert!(
        waits_for_room(&app, FAR),
        "the far section waits for room to come back"
    );
}

#[test]
fn a_section_that_waited_for_room_is_queued_again_when_the_anchor_moves() {
    let mut app = stream_app(room_for_one_mesh(), ONE_AT_A_TIME);
    land_far_then_near(&mut app);
    let move_camera = |app: &mut App, x: f32| {
        let mut camera = app
            .world_mut()
            .query_filtered::<&mut GlobalTransform, With<Camera3d>>();
        *camera.single_mut(app.world_mut()).expect("one camera") =
            GlobalTransform::from_translation(Vec3::new(x, 8.0, 8.0));
        app.update();
        status(app).queued
    };

    assert_eq!(
        move_camera(&mut app, 8.0 + HYSTERESIS - 1.0),
        0,
        "a camera inside the hysteresis keeps the anchor"
    );
    assert_eq!(
        move_camera(&mut app, 8.0 + HYSTERESIS + 1.0),
        1,
        "a camera past it moves the anchor and queues the section that waited"
    );
}

#[test]
fn a_section_laid_and_evicted_in_one_frame_reaches_the_cave_in_that_order() {
    let mut app = stream_app(room_for_one_mesh(), ONE_AT_A_TIME);
    let far = start_mesh(&mut app, FAR);
    let near = start_mesh(&mut app, NEAR);
    finish_meshes(&app);
    app.update();

    let told: Vec<SectionDrawn> = {
        let messages = app.world().resource::<Messages<SectionDrawn>>();
        messages.get_cursor().read(messages).copied().collect()
    };
    assert_eq!(
        told,
        [
            SectionDrawn::Laid {
                section: FAR,
                slot: far,
                connectivity: mcrs_minecraft_mesh::OPEN,
            },
            SectionDrawn::Forgotten { section: FAR },
            SectionDrawn::Laid {
                section: NEAR,
                slot: near,
                connectivity: mcrs_minecraft_mesh::OPEN,
            },
        ]
    );
    let mut cave = app.world_mut().resource_mut::<CaveCull>();
    assert_eq!(
        [cave.walked_slot(FAR), cave.walked_slot(NEAR)],
        [Some(NO_SLOT), Some(near)],
        "the cave forgets the section the stream laid and evicted, and draws the one in its place"
    );
}

#[test]
fn a_column_sent_again_ends_with_its_sections_queued() {
    let mut app = stream_app(budget(), ONE_AT_A_TIME);
    insert_columns(&mut app, around_origin(), 1);
    assert_eq!(status(&mut app).queued, 1, "only the centre is surrounded");
    start_mesh(&mut app, NEAR);
    finish_meshes(&app);
    app.update();
    assert!(
        resident(&app, NEAR),
        "the centre is drawn before it is sent again"
    );

    insert_columns(&mut app, [ColumnPos::new(0, 0)], 1);
    let after = status(&mut app);
    assert!(
        !resident(&app, NEAR),
        "the mesh of the column it replaced is gone"
    );
    assert_eq!(
        after.queued, 1,
        "and the section of the column sent again is meshed again"
    );
    assert_eq!(after.columns, 9);
}

#[test]
fn a_section_held_back_by_the_slots_or_the_pacing_is_admitted_in_the_frame_room_frees() {
    let one_slot = Budget {
        sections: 1,
        ..budget()
    };
    let plenty = MeshPacing {
        per_frame: 4,
        in_flight: 4,
    };
    for (case, budget, pacing) in [
        ("one slot", one_slot, plenty),
        ("one in flight", budget(), ONE_AT_A_TIME),
    ] {
        let mut app = stream_app(budget, pacing);
        insert_columns(&mut app, around_origin(), 2);
        catch_up_catalog(&mut app);
        app.update();
        let first = status(&mut app);
        assert_eq!(
            [first.meshing, first.queued],
            [1, 1],
            "{case}: one section is admitted and the other waits"
        );

        finish_meshes(&app);
        app.update();
        let second = status(&mut app);
        assert_eq!(
            [second.meshing, second.queued, second.sections],
            [1, 0, 1],
            "{case}: the frame that collects the first mesh admits the second"
        );
    }
}

#[test]
fn a_section_waits_while_the_upload_backlog_passes_four_frames_of_budget() {
    let budget = Budget {
        upload: 16,
        ..budget()
    };
    let mut app = stream_app(budget, ONE_AT_A_TIME);
    app.world().resource::<Uploads>().push(Upload::Tints {
        origin: [0, 0],
        size: 1,
        data: vec![0; 65],
    });
    insert_columns(&mut app, around_origin(), 1);
    catch_up_catalog(&mut app);
    app.update();
    let held = status(&mut app);
    assert_eq!(
        [held.meshing, held.queued],
        [0, 1],
        "65 bytes wait against a limit of 64, so nothing is admitted"
    );

    let drained = app.world().resource::<Uploads>().pop();
    assert!(drained.is_some(), "the tint upload is still waiting");
    app.update();
    assert_eq!(
        status(&mut app).meshing,
        1,
        "the frame after the backlog drains admits the section"
    );
}

mod exhaustive {
    use super::*;

    #[test]
    fn a_bucket_the_arena_cannot_rebuild_beside_its_block_stops_sending_itself_again() {
        let mut loader = Loader::new(&Budget {
            quads: 1 << 13,
            models: 1 << 12,
            faces: 1 << 16,
            groups: 1 << 12,
            sections: 1 << 13,
            upload: 0,
            upload_time: Duration::ZERO,
            tint_size: [512; 2],
        });
        let mut drawn = Messages::<SectionDrawn>::default();

        let mut last = Vec::new();
        for index in 0..3000u32 {
            loader
                .place(
                    one_greedy_group([index as i32, 0, 0], index, 1),
                    index,
                    &mut drawn,
                )
                .unwrap_or_else(|_| panic!("the arena has room"));
            last = flushed(&mut loader, &StreamFocus::default());
        }

        let draws = last
            .iter()
            .find_map(|placement| placement.draws.as_ref())
            .expect("a flush hands over the whole draw list");
        assert_eq!(
            draws[0].group_count,
            1 << 11,
            "a bucket past what the arena can give it draws what its block holds"
        );
        assert!(
            last.iter().all(|placement| placement.groups.is_empty()),
            "and stops packing and sending itself again for the room that is not coming"
        );
    }
}

#[test]
fn the_terrain_around_the_focus_is_meshed_while_far_columns_still_stream() {
    let mut app = stream_app(budget(), ONE_AT_A_TIME);
    let meshed = |app: &App| {
        let world = app.world();
        world.resource::<Loader>().meshed_around(
            world.resource::<ColumnStore>(),
            ColumnPos::new(0, 0),
            0,
        )
    };
    insert_columns(&mut app, around_origin(), 1);
    catch_up_catalog(&mut app);
    assert!(!meshed(&app), "the centre section is queued, not meshed");
    for _ in 0..100 {
        if meshed(&app) {
            break;
        }
        finish_meshes(&app);
        app.update();
    }
    assert!(meshed(&app), "the centre section is meshed");

    let far = around_origin().map(|pos| ColumnPos::new(pos.x + 20, pos.z));
    insert_columns(&mut app, far, 1);
    let far_work = status(&mut app);
    assert!(
        far_work.queued + far_work.meshing > 0,
        "a far section waits for its mesh"
    );
    assert!(
        meshed(&app),
        "work on far columns does not take back the terrain around the focus"
    );
}
