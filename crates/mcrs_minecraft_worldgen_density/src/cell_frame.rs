use std::mem;

#[repr(C)]
pub(crate) struct CellFrame {
    pub(crate) perms: *const u8,
    pub(crate) offsets: *const f64,
    pub(crate) gradients: *const f32,
    pub(crate) y_inputs: *const f32,
    pub(crate) xz_inputs: *const f32,
    pub(crate) scratch: *mut f32,
    pub(crate) out: *mut f32,
    pub(crate) y_octaves: *const u32,
    pub(crate) columns: i64,
    pub(crate) first_group: i64,
    pub(crate) end_group: i64,
    pub(crate) column_xz: *const f64,
    pub(crate) pitch: i64,
    pub(crate) octaves: *const u64,
}

impl CellFrame {
    pub(crate) const PERMS: i32 = field(mem::offset_of!(CellFrame, perms));
    pub(crate) const OFFSETS: i32 = field(mem::offset_of!(CellFrame, offsets));
    pub(crate) const GRADIENTS: i32 = field(mem::offset_of!(CellFrame, gradients));
    pub(crate) const Y_INPUTS: i32 = field(mem::offset_of!(CellFrame, y_inputs));
    pub(crate) const XZ_INPUTS: i32 = field(mem::offset_of!(CellFrame, xz_inputs));
    pub(crate) const SCRATCH: i32 = field(mem::offset_of!(CellFrame, scratch));
    pub(crate) const OUT: i32 = field(mem::offset_of!(CellFrame, out));
    pub(crate) const Y_OCTAVES: i32 = field(mem::offset_of!(CellFrame, y_octaves));
    pub(crate) const COLUMNS: i32 = field(mem::offset_of!(CellFrame, columns));
    pub(crate) const FIRST_GROUP: i32 = field(mem::offset_of!(CellFrame, first_group));
    pub(crate) const END_GROUP: i32 = field(mem::offset_of!(CellFrame, end_group));
    pub(crate) const COLUMN_XZ: i32 = field(mem::offset_of!(CellFrame, column_xz));
    pub(crate) const PITCH: i32 = field(mem::offset_of!(CellFrame, pitch));
    pub(crate) const OCTAVES: i32 = field(mem::offset_of!(CellFrame, octaves));
}

const fn field(offset: usize) -> i32 {
    offset as i32
}
