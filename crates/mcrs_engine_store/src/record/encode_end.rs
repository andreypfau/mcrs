use mcrs_engine_link::TaskEnd;

pub struct EncodeEnd<E, Err> {
    end: TaskEnd<Result<E, Err>>,
}

impl<E, Err> EncodeEnd<E, Err> {
    pub(crate) fn new(end: TaskEnd<Result<E, Err>>) -> Self {
        Self { end }
    }

    pub fn finish(self, encoded: Result<E, Err>) {
        self.end.finish(encoded);
    }
}
