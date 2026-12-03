#[rustfmt::skip]
pub mod density_function_keys;
#[rustfmt::skip]
pub mod density_function_type_keys;
#[rustfmt::skip]
pub mod registry_keys;
pub mod aquifer;
pub mod aquifer_cells;
pub mod aquifer_memory;
pub mod beta;
#[cfg(feature = "jit")]
mod block_jit;
pub mod bounds;
mod branch;
pub mod cell;
#[cfg(feature = "jit")]
mod cell_emitter;
#[cfg(feature = "jit")]
mod cell_frame;
#[cfg(feature = "jit")]
mod cell_geometry;
#[cfg(feature = "jit")]
mod cell_group;
#[cfg(feature = "jit")]
mod cell_jit;
#[cfg(feature = "jit")]
mod cell_lowering;
#[cfg(feature = "jit")]
mod cell_plan;
mod climate_plan;
pub mod column_bound;
pub mod compile;
#[cfg(feature = "jit")]
mod density_jit;
#[cfg(feature = "jit")]
mod jit_code;
#[cfg(feature = "jit")]
mod jit_scratch;
#[cfg(feature = "jit")]
mod lane_emitter;
pub mod node;
#[cfg(feature = "jit")]
mod node_graph;
#[cfg(feature = "jit")]
mod noise_plane;
#[cfg(feature = "jit")]
mod octave_kernel;
#[cfg(feature = "jit")]
mod pointwise;
pub mod program;
pub mod program_shape_error;
pub mod proto;
pub mod router;
pub mod router_key;
pub mod row_count_error;
#[cfg(feature = "jit")]
mod skip_guard;
mod window;
#[cfg(feature = "jit")]
mod y_octave_table;

#[cfg(feature = "jit")]
pub use density_jit::JitKernels;

pub const FAST_PROFILE: bool = cfg!(feature = "fast");

mcrs_minecraft_registries::resolve_as_is!(
    crate::proto::DensityFunctionHolder,
    crate::router::NoiseGeneratorSettings
);
