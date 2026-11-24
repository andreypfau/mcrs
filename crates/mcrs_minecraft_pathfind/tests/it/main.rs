mod fixture;
mod ground;
mod path_types;
mod search;

#[global_allocator]
static ALLOCATOR: mcrs_test_alloc::CountingAllocator = mcrs_test_alloc::CountingAllocator;
