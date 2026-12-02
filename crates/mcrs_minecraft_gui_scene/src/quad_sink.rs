use crate::gui_quad::GuiQuad;

pub trait QuadSink: Extend<GuiQuad> {
    fn push(&mut self, quad: GuiQuad);

    fn written(&self) -> usize;

    fn since_mut(&mut self, start: usize) -> &mut [GuiQuad];
}

impl QuadSink for Vec<GuiQuad> {
    fn push(&mut self, quad: GuiQuad) {
        Vec::push(self, quad);
    }

    fn written(&self) -> usize {
        self.len()
    }

    fn since_mut(&mut self, start: usize) -> &mut [GuiQuad] {
        self.get_mut(start..).unwrap_or_default()
    }
}

pub struct QuadWriter<'a> {
    quads: &'a mut Vec<GuiQuad>,
}

impl<'a> QuadWriter<'a> {
    pub(crate) fn new(quads: &'a mut Vec<GuiQuad>) -> Self {
        Self { quads }
    }
}

impl Extend<GuiQuad> for QuadWriter<'_> {
    fn extend<Quads: IntoIterator<Item = GuiQuad>>(&mut self, quads: Quads) {
        self.quads.extend(quads);
    }
}

impl QuadSink for QuadWriter<'_> {
    fn push(&mut self, quad: GuiQuad) {
        Vec::push(self.quads, quad);
    }

    fn written(&self) -> usize {
        self.quads.len()
    }

    fn since_mut(&mut self, start: usize) -> &mut [GuiQuad] {
        QuadSink::since_mut(self.quads, start)
    }
}
