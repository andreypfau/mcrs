mod dense_world;
mod fixture;
mod ground;
mod path_types;
mod search;
mod search_sweep;
mod search_sweep_digests;

#[global_allocator]
static ALLOCATOR: mcrs_test_alloc::CountingAllocator = mcrs_test_alloc::CountingAllocator;
