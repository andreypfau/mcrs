use bevy_app::App;
use bevy_ecs::prelude::*;
use bevy_input::ButtonInput;
use bevy_input::keyboard::KeyCode;
use mcrs_minecraft_gui_screen::EscapeRule;
use mcrs_minecraft_gui_screen::GuiScreenPlugin;
use mcrs_minecraft_gui_screen::ScreenEntry;
use mcrs_minecraft_gui_screen::ScreenReplace;
use mcrs_minecraft_gui_screen::ScreenStack;
use mcrs_minecraft_gui_screen::TopScreen;

struct Fixture {
    app: App,
    screens: Vec<Entity>,
}

impl Fixture {
    fn with_three_screens() -> Self {
        let mut app = App::new();
        app.add_plugins(GuiScreenPlugin)
            .init_resource::<ButtonInput<KeyCode>>();
        let screens = (0..3)
            .map(|_| app.world_mut().spawn(ScreenEntry::default()).id())
            .collect();
        Self { app, screens }
    }

    fn open(&mut self, entry: impl Bundle) {
        let screen = self.app.world_mut().spawn(entry).id();
        self.screens.push(screen);
    }

    fn stack(&self) -> Vec<Option<Entity>> {
        self.app
            .world()
            .resource::<ScreenStack>()
            .iter()
            .map(Some)
            .collect()
    }

    fn alive(&self) -> Vec<Option<Entity>> {
        let world = self.app.world();
        self.screens
            .iter()
            .copied()
            .filter(|&screen| world.get_entity(screen).is_ok())
            .map(Some)
            .collect()
    }

    fn entries(&self) -> Vec<Option<Entity>> {
        let world = self.app.world();
        self.screens
            .iter()
            .copied()
            .filter(|&screen| world.get::<ScreenEntry>(screen).is_some())
            .map(Some)
            .collect()
    }

    fn top_markers(&mut self) -> Vec<Option<Entity>> {
        let world = self.app.world_mut();
        let mut marked = world.query_filtered::<Entity, With<TopScreen>>();
        marked.iter(world).map(Some).collect()
    }

    fn entities(&self, labels: &[usize]) -> Vec<Option<Entity>> {
        labels
            .iter()
            .map(|&label| self.screens.get(label).copied())
            .collect()
    }

    fn assert_state(&mut self, case: &str, stack: &[usize], alive: &[usize]) {
        assert_eq!(self.stack(), self.entities(stack), "{case}: stack");
        assert_eq!(self.alive(), self.entities(alive), "{case}: alive");
        let mut stacked = stack.to_vec();
        stacked.sort_unstable();
        assert_eq!(
            self.entries(),
            self.entities(&stacked),
            "{case}: ScreenEntry"
        );
        let top = self.entities(stack.last().map(core::slice::from_ref).unwrap_or_default());
        assert_eq!(self.top_markers(), top, "{case}: TopScreen");
    }
}

#[test]
fn open_with_each_replace_mode() {
    enum Mode {
        None,
        Top,
        All,
        At(usize),
        AtOutside,
    }
    let all: &[usize] = &[0, 1, 2, 3];
    let cases: [(&str, Mode, &[usize]); 6] = [
        ("none", Mode::None, &[0, 1, 2, 3]),
        ("top", Mode::Top, &[0, 1, 3]),
        ("all", Mode::All, &[3]),
        ("at middle", Mode::At(1), &[0, 3, 2]),
        ("at top", Mode::At(2), &[0, 1, 3]),
        ("at outside the stack", Mode::AtOutside, &[0, 1, 2, 3]),
    ];
    for (case, mode, stack) in cases {
        let mut fixture = Fixture::with_three_screens();
        let replace = match mode {
            Mode::None => ScreenReplace::None,
            Mode::Top => ScreenReplace::Top,
            Mode::All => ScreenReplace::All,
            Mode::At(label) => ScreenReplace::At(fixture.screens[label]),
            Mode::AtOutside => ScreenReplace::At(fixture.app.world_mut().spawn_empty().id()),
        };
        fixture.open(ScreenEntry { replace });
        fixture.assert_state(case, stack, all);
    }
}

#[test]
fn close_from_any_position() {
    enum Close {
        Despawn,
        RemoveEntry,
    }
    let cases: [(&str, usize, Close, &[usize], &[usize]); 3] = [
        ("despawn middle", 1, Close::Despawn, &[0, 2], &[0, 2]),
        ("despawn top", 2, Close::Despawn, &[0, 1], &[0, 1]),
        (
            "remove entry of top",
            2,
            Close::RemoveEntry,
            &[0, 1],
            &[0, 1, 2],
        ),
    ];
    for (case, label, close, stack, alive) in cases {
        let mut fixture = Fixture::with_three_screens();
        let screen = fixture.screens[label];
        let world = fixture.app.world_mut();
        match close {
            Close::Despawn => {
                world.despawn(screen);
            }
            Close::RemoveEntry => {
                world.entity_mut(screen).remove::<ScreenEntry>();
            }
        }
        fixture.assert_state(case, stack, alive);
    }
}

#[test]
fn escape_closes_the_top_screen_unless_it_refuses() {
    enum Escape {
        Pressed,
        Released,
    }
    let cases: [(&str, EscapeRule, Escape, &[usize], &[usize]); 3] = [
        (
            "close",
            EscapeRule::Close,
            Escape::Pressed,
            &[0, 1, 2],
            &[0, 1, 2, 3],
        ),
        (
            "refuse",
            EscapeRule::Refuse,
            Escape::Pressed,
            &[0, 1, 2, 3],
            &[0, 1, 2, 3],
        ),
        (
            "no key",
            EscapeRule::Close,
            Escape::Released,
            &[0, 1, 2, 3],
            &[0, 1, 2, 3],
        ),
    ];
    for (case, rule, escape, stack, alive) in cases {
        let mut fixture = Fixture::with_three_screens();
        fixture.open((ScreenEntry::default(), rule));
        if let Escape::Pressed = escape {
            fixture
                .app
                .world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Escape);
        }
        fixture.app.update();
        fixture.assert_state(case, stack, alive);
    }
}

#[test]
fn a_replaced_screen_of_an_owning_kind_despawns_and_a_borrowed_one_stays() {
    #[derive(Component)]
    struct Owned;
    let mut fixture = Fixture::with_three_screens();
    fixture
        .app
        .add_observer(mcrs_minecraft_gui_screen::despawn_without_entry::<Owned>);
    let owned = fixture.screens[1];
    fixture.app.world_mut().entity_mut(owned).insert(Owned);
    fixture.open(ScreenEntry {
        replace: ScreenReplace::All,
    });
    fixture.assert_state("all", &[3], &[0, 2, 3]);
}
