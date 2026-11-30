#[derive(Clone, Debug, PartialEq, Hash)]
pub struct SlotStack<S> {
    pub slot: u8,
    pub stack: S,
}
