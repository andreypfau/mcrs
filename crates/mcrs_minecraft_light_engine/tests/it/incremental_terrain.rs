const SECTIONS_Y: i32 = 5;
const COLUMNS: i32 = 3;

include!("incremental_terrain/cases.rs");

mod exhaustive {
    const SECTIONS_Y: i32 = 6;
    const COLUMNS: i32 = 5;

    include!("incremental_terrain/cases.rs");
}
