use crate::AnvilError;
use crate::unforced::Unforced;

#[derive(Debug, Default)]
pub struct WrittenBatch {
    pub unforced: Unforced,
    pub failed_deletes: Vec<AnvilError>,
}
