use crate::widget_kind::WidgetKind;
use crate::widgets::{Drag, Widgets};

impl Widgets {
    pub fn adopt_values(&mut self, built: &Self) {
        let dragged = if self.drag == Drag::Widget {
            self.focused
        } else {
            None
        };
        for (index, widget) in self.widgets.iter_mut().enumerate() {
            let Some(source) = built.get(widget.id()) else {
                continue;
            };
            match (&mut widget.kind, &source.kind) {
                (WidgetKind::Checkbox { selected }, WidgetKind::Checkbox { selected: built }) => {
                    *selected = *built;
                }
                (WidgetKind::CycleButton(cycle), WidgetKind::CycleButton(built)) => {
                    *cycle = *built;
                }
                (WidgetKind::Slider(slider), WidgetKind::Slider(built))
                    if dragged != Some(index) =>
                {
                    slider.adopt(built);
                }
                _ => {}
            }
        }
    }
}
