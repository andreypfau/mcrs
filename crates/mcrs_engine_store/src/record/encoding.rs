#[derive(Debug)]
pub enum Encoding<E, Err> {
    Done(Result<E, Err>),
    Started,
}
