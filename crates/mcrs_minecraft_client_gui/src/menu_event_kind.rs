use mcrs_minecraft_client_widget::WidgetEvent;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MenuEventKind {
    Widget(WidgetEvent),
    CloseRequested,
    Confirmed,
}
