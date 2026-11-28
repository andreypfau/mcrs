use mcrs_minecraft_region_disk::column_ticks::ColumnTicks;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakenTicks {
    pub ticks: ColumnTicks,
    pub changed: bool,
}
