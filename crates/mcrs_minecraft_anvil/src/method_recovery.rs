use crate::record_method::RecordMethod;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MethodRecovery {
    pub stub: RecordMethod,
    pub selected: RecordMethod,
}
