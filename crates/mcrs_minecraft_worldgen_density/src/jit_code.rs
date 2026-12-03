use cranelift_codegen::settings::{self, Configurable};
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::FuncId;
use std::mem;

#[derive(Clone, Copy)]
pub(crate) enum OptLevel {
    None,
    Speed,
}

impl OptLevel {
    fn name(self) -> &'static str {
        match self {
            OptLevel::None => "none",
            OptLevel::Speed => "speed",
        }
    }
}

pub(crate) fn jit_module(opt_level: OptLevel) -> Option<JITModule> {
    let mut flags = settings::builder();
    flags.set("opt_level", opt_level.name()).ok()?;
    flags.set("enable_verifier", "false").ok()?;
    let isa = cranelift_native::builder()
        .ok()?
        .finish(settings::Flags::new(flags))
        .ok()?;
    let fused_multiply_add = isa
        .isa_flags()
        .iter()
        .find(|flag| flag.name == "has_fma")
        .is_none_or(|flag| flag.as_bool().unwrap_or(false));
    if !fused_multiply_add {
        return None;
    }
    Some(JITModule::new(JITBuilder::with_isa(
        isa,
        cranelift_module::default_libcall_names(),
    )))
}

pub(crate) struct JitCode<F> {
    module: Option<JITModule>,
    entry: F,
}

impl<F: Copy> JitCode<F> {
    pub(crate) unsafe fn finalize(mut module: JITModule, entry: FuncId) -> Option<Self> {
        module.finalize_definitions().ok()?;
        let address = module.get_finalized_function(entry);
        if mem::size_of::<F>() != mem::size_of::<*const u8>() {
            return None;
        }
        // SAFETY: the caller names in `F` the function pointer type of the signature that `entry`
        // was defined with, and the check above makes the sizes equal.
        let entry = unsafe { mem::transmute_copy::<*const u8, F>(&address) };
        Some(Self {
            module: Some(module),
            entry,
        })
    }

    pub(crate) fn entry(&self) -> F {
        self.entry
    }
}

impl<F> Drop for JitCode<F> {
    fn drop(&mut self) {
        if let Some(module) = self.module.take() {
            // SAFETY: `entry` is the only way to reach the code, it is private to this value and
            // dies with it, so nothing calls into the memory after it is freed here.
            unsafe { module.free_memory() };
        }
    }
}

// SAFETY: a shared reference reads only `entry`. The module, which is not `Sync`, is touched only
// by `drop`, which holds the value exclusively.
unsafe impl<F: Sync> Sync for JitCode<F> {}
