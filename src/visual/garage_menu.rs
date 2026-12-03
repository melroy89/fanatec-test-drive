use super::*;
use bevy::ui::{UiGlobalTransform, UiScale};

#[derive(Clone, Copy, PartialEq, Default)]
pub(super) enum Page {
    #[default]
    Drive,
    Wheel,
    Signals,
    Response,
    Base,
    Data,
}
impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Drive => "Drive setup",
            Self::Signals => "Hardware inputs",
            Self::Wheel => "Wheel & pedals",
            Self::Response => "Game response",
            Self::Base => "Wheelbase tuning",
            Self::Data => "Telemetry",
        }
    }
}
#[derive(Component)]
pub(super) struct Panel;
#[derive(Component, Clone, Copy)]
enum Action {
    Tab(Page),
    Key(KeyCode),
}
#[derive(Component)]
pub(super) struct Row(Option<Page>, Action);
#[derive(Component)]
pub(super) struct Value(Action);
#[derive(Component)]
pub(super) struct Note;
#[derive(Component)]
pub(super) struct Heading;
#[derive(Resource, Default)]
pub(super) struct Menu {
    items: Vec<(String, i32)>,
    index: usize,
    draft: i32,
    status: String,
    page: Page,
    pub(super) clicked: Option<KeyCode>,
}
const GOLD: Color = Color::srgb(0.98, 0.77, 0.31);
const PANEL: Color = Color::srgba(0.052, 0.068, 0.077, 0.98);
const TILE: Color = Color::srgb(0.10, 0.125, 0.135);
const PALE: Color = Color::srgb(0.68, 0.73, 0.74);
const INK: Color = Color::srgb(0.07, 0.08, 0.08);
fn text(font: &Handle<Font>, s: &str, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(s),
        TextFont {
            font: font.clone().into(),
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
    )
}
fn row(
    parent: &mut ChildSpawnerCommands,
    font: &Handle<Font>,
    page: Option<Page>,
    action: Action,
    label: &str,
) {
    let tab = matches!(action, Action::Tab(_));
    let primary = matches!(action, Action::Key(KeyCode::F6 | KeyCode::KeyK));
    parent
        .spawn((
            Row(page, action),
            Node {
                min_height: px(if tab { 38. } else { 45. }),
                padding: UiRect::axes(px(14), px(6)),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                flex_grow: if tab { 1. } else { 0. },
                ..default()
            },
            BackgroundColor(if primary { GOLD } else { TILE }),
        ))
        .with_children(|c| {
            c.spawn(text(
                font,
                label,
                if tab { 17. } else { 20. },
                if primary { INK } else { Color::WHITE },
            ));
            if !tab {
                c.spawn((
                    Value(action),
                    text(font, "", 18., if primary { INK } else { PALE }),
                ));
            }
        });
}

pub(super) fn setup(mut c: Commands, assets: Res<AssetServer>) {
    let font = assets.load("alpine/BarlowSemiCondensed-SemiBold.ttf");
    c.spawn((
        Panel,
        GlobalZIndex(10),
        Node {
            position_type: PositionType::Absolute,
            left: px(28),
            top: px(28),
            width: px(598),
            max_width: percent(94),
            padding: UiRect::all(px(22)),
            row_gap: px(5),
            flex_direction: FlexDirection::Column,
            display: Display::None,
            ..default()
        },
        BackgroundColor(PANEL),
    ))
    .with_children(|c| {
        c.spawn((Node {
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            ..default()
        },))
            .with_children(|bar| {
                bar.spawn(text(&font, "GARAGE", 18., GOLD));
                row(
                    bar,
                    &font,
                    None,
                    Action::Key(KeyCode::KeyG),
                    "Return to drive",
                );
            });
        c.spawn((Heading, text(&font, "Drive setup", 46., Color::WHITE)));
        c.spawn(Node {
            column_gap: px(4),
            margin: UiRect::bottom(px(10)),
            ..default()
        })
        .with_children(|nav| {
            for (p, name) in [
                (Page::Drive, "Drive"),
                (Page::Wheel, "Wheel"),
                (Page::Signals, "Inputs"),
                (Page::Response, "Response"),
                (Page::Base, "Base"),
                (Page::Data, "Data"),
            ] {
                row(nav, &font, None, Action::Tab(p), name);
            }
        });
        c.spawn((
            Meters,
            Node {
                column_gap: px(10),
                margin: UiRect::bottom(px(8)),
                ..default()
            },
        ))
        .with_children(|c| {
            for (i, name) in ["Steering", "Throttle", "Brake"].into_iter().enumerate() {
                c.spawn((
                    Node {
                        padding: UiRect::all(px(14)),
                        width: percent(32.),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(6),
                        ..default()
                    },
                    BackgroundColor(TILE),
                ))
                .with_children(|meter| {
                    meter.spawn(text(&font, name, 17., PALE));
                    meter.spawn((Reading(i), text(&font, "", 38., Color::WHITE)));
                    meter
                        .spawn((
                            Node {
                                height: px(5),
                                width: percent(100),
                                ..default()
                            },
                            BackgroundColor(Color::srgb(0.24, 0.27, 0.28)),
                        ))
                        .with_children(|track| {
                            track.spawn((
                                Fill(i),
                                Node {
                                    height: percent(100),
                                    width: px(0),
                                    ..default()
                                },
                                BackgroundColor(GOLD),
                            ));
                        });
                });
            }
        });
        c.spawn((
            AxisGrid,
            Node {
                display: Display::None,
                flex_wrap: FlexWrap::Wrap,
                column_gap: px(5),
                row_gap: px(5),
                ..default()
            },
        ))
        .with_children(|grid| {
            for n in 0..64 {
                grid.spawn((
                    AxisCell(n),
                    Node {
                        width: percent(32.),
                        padding: UiRect::all(px(8)),
                        flex_direction: FlexDirection::Column,
                        ..default()
                    },
                    BackgroundColor(TILE),
                ))
                .with_children(|cell| {
                    cell.spawn((AxisName(n), text(&font, "", 15., PALE)));
                    cell.spawn((AxisReading(n), text(&font, "", 22., Color::WHITE)));
                });
            }
        });
        c.spawn((
            LiveInputs,
            text(&font, "", 17., Color::WHITE),
            Node {
                display: Display::None,
                ..default()
            },
        ));
        for (page, key, label) in [
            (Page::Drive, KeyCode::F2, "Course"),
            (Page::Drive, KeyCode::F3, "Controller"),
            (Page::Drive, KeyCode::F4, "Driving mode"),
            (Page::Drive, KeyCode::F5, "Binding profile"),
            (Page::Response, KeyCode::KeyA, "Static damping"),
            (Page::Response, KeyCode::KeyB, "Dynamic damping"),
            (Page::Base, KeyCode::KeyJ, "Driver setting"),
            (Page::Base, KeyCode::Minus, "Decrease value"),
            (Page::Base, KeyCode::Equal, "Increase value"),
            (Page::Base, KeyCode::KeyV, "Apply to wheelbase"),
            (Page::Response, KeyCode::KeyZ, "Steering dead zone"),
            (Page::Response, KeyCode::KeyL, "Game steering lock"),
            (Page::Wheel, KeyCode::KeyK, "Calibrate steering & pedals"),
            (Page::Wheel, KeyCode::KeyP, "Bind shift paddles"),
            (Page::Wheel, KeyCode::Enter, "Capture position"),
            (Page::Response, KeyCode::BracketLeft, "Reduce force gain"),
            (Page::Response, KeyCode::BracketRight, "Increase force gain"),
            (Page::Response, KeyCode::KeyF, "Solo effect"),
            (Page::Data, KeyCode::KeyT, "Telemetry recording"),
            (Page::Data, KeyCode::KeyU, "USB recording"),
        ] {
            row(c, &font, Some(page), Action::Key(key), label);
        }
        for (keys, labels) in [
            ([KeyCode::Digit1, KeyCode::Digit2], ["Steering", "Throttle"]),
            ([KeyCode::Digit3, KeyCode::Digit4], ["Brake", "Speed"]),
            ([KeyCode::Digit5, KeyCode::Digit6], ["Yaw", "Slip"]),
            ([KeyCode::Digit7, KeyCode::Digit8], ["Force level", "Gain"]),
        ] {
            c.spawn((
                ChannelPair,
                Node {
                    column_gap: px(4),
                    ..default()
                },
            ))
            .with_children(|pair| {
                for (key, label) in keys.into_iter().zip(labels) {
                    row(pair, &font, Some(Page::Data), Action::Key(key), label);
                }
            });
        }
        c.spawn((
            Note,
            text(&font, "", 17., PALE),
            Node {
                margin: UiRect::axes(px(0), px(8)),
                ..default()
            },
        ));
        row(
            c,
            &font,
            Some(Page::Drive),
            Action::Key(KeyCode::F6),
            "Start drive",
        );
    });
}
#[derive(Component)]
pub(super) struct ChannelPair;
fn binding(view: &View) -> bool {
    view.wizard.is_some() || view.binding.is_some()
}
fn available(key: KeyCode, s: &Session, v: &View) -> bool {
    match key {
        KeyCode::KeyK | KeyCode::KeyP => s.wheel.is_some() && !s.pilot && s.replay.is_none(),
        KeyCode::Enter => binding(v),
        KeyCode::F6 | KeyCode::F2 | KeyCode::F3 | KeyCode::F4 | KeyCode::F5 => !binding(v),
        KeyCode::KeyT => true,
        KeyCode::KeyU => s.opts.device.is_some() || s.opts.wheel.is_some(),
        KeyCode::BracketLeft | KeyCode::BracketRight | KeyCode::KeyF => s.replay.is_none(),
        _ => true,
    }
}
pub(super) fn interact(
    mut menu: ResMut<Menu>,
    mut s: NonSendMut<Session>,
    v: Res<View>,
    w: Single<&Window, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    k: Res<ButtonInput<KeyCode>>,
    mut rows: Query<(
        &Row,
        &ComputedNode,
        &UiGlobalTransform,
        &mut BackgroundColor,
    )>,
) {
    menu.clicked = None;
    if !v.garage {
        return;
    }
    if k.just_pressed(KeyCode::Tab) {
        menu.page = match menu.page {
            Page::Drive => Page::Wheel,
            Page::Wheel => Page::Signals,
            Page::Signals => Page::Response,
            Page::Response => Page::Base,
            Page::Base => Page::Data,
            Page::Data => Page::Drive,
        };
    }
    if k.just_pressed(KeyCode::KeyK) || k.just_pressed(KeyCode::KeyP) {
        menu.page = Page::Wheel;
    }
    let before = menu.page;
    let page = menu.page;
    for (row, node, tr, mut bg) in &mut rows {
        if row.0.is_some_and(|p| p != page) {
            continue;
        }
        let enabled = match row.1 {
            Action::Tab(_) => true,
            Action::Key(key) => available(key, &s, &v),
        };
        let hover = enabled
            && w.physical_cursor_position()
                .is_some_and(|p| node.contains_point(*tr, p));
        let active = matches!(row.1,Action::Tab(p) if p==page);
        bg.0 = if matches!(row.1, Action::Key(KeyCode::F6 | KeyCode::KeyK)) {
            if hover {
                Color::srgb(1., 0.87, 0.54)
            } else {
                GOLD
            }
        } else if hover || active {
            Color::srgb(0.23, 0.28, 0.29)
        } else if enabled {
            TILE
        } else {
            PANEL
        };
        if hover && mouse.just_pressed(MouseButton::Left) {
            match row.1 {
                Action::Tab(p) => menu.page = p,
                Action::Key(key) => menu.clicked = Some(key),
            }
        }
    }
    let clicked = menu.clicked;
    let pressed = |key| k.just_pressed(key) || clicked == Some(key);
    if menu.page == Page::Response
        && s.wheel.is_some()
        && s.replay.is_none()
        && (pressed(KeyCode::KeyZ)
            || pressed(KeyCode::KeyL)
            || pressed(KeyCode::KeyA)
            || pressed(KeyCode::KeyB))
    {
        for (i, key) in [KeyCode::KeyA, KeyCode::KeyB].into_iter().enumerate() {
            if pressed(key) {
                s.damping[i] = (s.damping[i] + 10) % 110;
                let tick = s.car.tick;
                let v = s.damping;
                s.tape.damping_changes.insert(tick, v);
            }
        }
        if pressed(KeyCode::KeyZ) {
            s.dead_degrees = (s.dead_degrees + 1) % 21;
        }
        if pressed(KeyCode::KeyL) {
            let locks = [0, 180, 270, 360, 540, 720, 900, 1080, 1440, 1800, 2520];
            let i = locks.iter().position(|v| *v == s.lock_degrees).unwrap_or(0);
            s.lock_degrees = locks[(i + 1) % locks.len()];
        }
        if let Err(e) = drive_settings::save(&s) {
            menu.status = e.to_string();
        }
    }
    if menu.page == Page::Base {
        let next = pressed(KeyCode::KeyJ);
        let minus = pressed(KeyCode::Minus);
        let plus = pressed(KeyCode::Equal);
        let apply = pressed(KeyCode::KeyV);
        if before != Page::Base
            || k.just_pressed(KeyCode::Tab)
            || next
            || apply
            || menu.items.is_empty() && menu.status.is_empty()
        {
            if apply {
                if let (Some(path), Some((name, _))) =
                    (s.opts.wheel.clone(), menu.items.get(menu.index))
                {
                    menu.status = match s
                        .disarm()
                        .and_then(|_| garage::tune(&path, name, menu.draft))
                    {
                        Ok(msg) => msg,
                        Err(e) => e.to_string(),
                    };
                }
            }
            menu.items = s
                .opts
                .wheel
                .as_deref()
                .and_then(|p| garage::root(p).ok())
                .map(|r| {
                    garage::snapshot(&r)
                        .tuning
                        .into_iter()
                        .filter_map(|(n, v)| Some((n, v.parse().ok()?)))
                        .collect()
                })
                .unwrap_or_default();
            if menu.items.is_empty() {
                menu.status = "No tuning settings exposed for the active wheel.".into();
            } else {
                menu.index = (menu.index + usize::from(next)) % menu.items.len();
                menu.draft = menu.items[menu.index].1;
            }
            if let Some(range) = s
                .opts
                .wheel
                .as_deref()
                .and_then(|p| garage::root(p).ok())
                .and_then(|r| fs::read_to_string(r.join("range")).ok())
                .and_then(|v| v.trim().parse::<u16>().ok())
                .filter(|v| *v >= 90)
            {
                s.physical_degrees = range;
            }
        }
        if let Some((name, _)) = menu.items.get(menu.index) {
            if let Some((lo, hi, step)) = garage::bounds(name) {
                let step = if name == "SEN" { 10 } else { step };
                menu.draft =
                    (menu.draft + step * (i32::from(plus) - i32::from(minus))).clamp(lo, hi);
            }
        }
    }
}
pub(super) fn layout(
    menu: Res<Menu>,
    v: Res<View>,
    w: Single<&Window, With<PrimaryWindow>>,
    mut scale: ResMut<UiScale>,
    mut nodes: Query<
        (
            &mut Node,
            Option<&Panel>,
            Option<&Row>,
            Option<&ChannelPair>,
            Option<&Hud>,
            Option<&Speed>,
        ),
        Or<(
            With<Panel>,
            With<Row>,
            With<ChannelPair>,
            With<Hud>,
            With<Speed>,
        )>,
    >,
) {
    scale.0 = if v.garage {
        (w.height() / 770.).min(w.width() / 664.).clamp(0.42, 1.3)
    } else {
        1.
    };
    for (mut node, p, row, pair, h, speed) in &mut nodes {
        let show = if p.is_some() {
            v.garage
        } else if h.is_some() || speed.is_some() {
            !v.garage
        } else if pair.is_some() {
            menu.page == Page::Data
        } else {
            row.unwrap().0.is_none_or(|p| p == menu.page)
                && (!matches!(row.unwrap().1, Action::Key(KeyCode::Enter)) || binding(&v))
        };
        node.display = if show { Display::Flex } else { Display::None };
        if row.is_some_and(|r| {
            matches!(
                r.1,
                Action::Key(
                    KeyCode::Digit1
                        | KeyCode::Digit2
                        | KeyCode::Digit3
                        | KeyCode::Digit4
                        | KeyCode::Digit5
                        | KeyCode::Digit6
                        | KeyCode::Digit7
                        | KeyCode::Digit8
                )
            )
        }) {
            node.width = percent(49.5);
        }
    }
}
pub(super) fn labels(
    menu: Res<Menu>,
    v: Res<View>,
    s: NonSend<Session>,
    mut texts: Query<
        (&mut Text, Option<&Value>, Option<&Heading>, Option<&Note>),
        Or<(With<Value>, With<Heading>, With<Note>)>,
    >,
) {
    if !v.garage {
        return;
    }
    let Some(set) = &v.settings else { return };
    for (mut txt, value, head, _) in &mut texts {
        let val = if head.is_some() {
            menu.page.title().to_string()
        } else if let Some(Value(Action::Key(key))) = value {
            match key {
                KeyCode::F2 | KeyCode::F3 | KeyCode::F4 | KeyCode::F5 => set.value(*key),
                KeyCode::F6 => "F6".into(),
                KeyCode::KeyA => format!("{}%", s.damping[0]),
                KeyCode::KeyB => format!("{}%", s.damping[1]),
                KeyCode::KeyZ => format!("{}° each side", s.dead_degrees),
                KeyCode::KeyL => {
                    if s.lock_degrees == 0 {
                        format!("Match base · {}°", s.physical_degrees)
                    } else {
                        format!("{}°", s.lock_degrees)
                    }
                }
                KeyCode::KeyJ => menu
                    .items
                    .get(menu.index)
                    .map(|(name, _)| {
                        format!(
                            "{}  {}",
                            name,
                            match name.as_str() {
                                "FF" => "Force strength (%)",
                                "SEN" => "Rotation (degrees)",
                                "NDP" => "Natural damping",
                                "NFR" => "Natural friction",
                                "NIN" => "Natural inertia",
                                "INT" => "Interpolation",
                                "FUL" => "FullForce",
                                "FFS" => "Force scaling",
                                "brF" => "Brake force",
                                "SPR" => "Spring strength",
                                "DPR" => "Damper strength",
                                "FEI" => "Force intensity",
                                "SLOT" => "Tuning preset",
                                "FOR" => "Force strength",
                                "BLI" => "Brake indicator",
                                "SHO" => "Vibration",
                                "DRI" => "Drift mode",
                                "ACP" => "Analogue paddles",
                                _ => "",
                            }
                        )
                    })
                    .unwrap_or_default(),
                KeyCode::Minus | KeyCode::Equal => menu.draft.to_string(),
                KeyCode::KeyV => menu
                    .items
                    .get(menu.index)
                    .map(|(_, v)| format!("Current {}   /   Set {}", v, menu.draft))
                    .unwrap_or_default(),
                KeyCode::KeyG => String::new(),
                KeyCode::KeyK => "K".into(),
                KeyCode::KeyP => "P".into(),
                KeyCode::Enter => "Enter".into(),
                KeyCode::BracketLeft => "-10%".into(),
                KeyCode::BracketRight => "+10%".into(),
                KeyCode::KeyF => s
                    .opts
                    .solo
                    .map_or_else(|| "All".into(), |n| format!("Type {n}")),
                KeyCode::KeyT => if s.opts.telemetry { "On" } else { "Off" }.into(),
                KeyCode::KeyU => if s.capture.is_some() { "On" } else { "Off" }.into(),
                other => [
                    KeyCode::Digit1,
                    KeyCode::Digit2,
                    KeyCode::Digit3,
                    KeyCode::Digit4,
                    KeyCode::Digit5,
                    KeyCode::Digit6,
                    KeyCode::Digit7,
                    KeyCode::Digit8,
                ]
                .iter()
                .position(|k| k == other)
                .map(|n| {
                    if s.opts
                        .channels
                        .as_ref()
                        .is_none_or(|ch| ch.contains(&report::CHANNELS[n]))
                    {
                        "On"
                    } else {
                        "Off"
                    }
                })
                .unwrap_or("")
                .into(),
            }
        } else {
            match menu.page {
                Page::Drive => {
                    if v.logging_message.is_empty() {
                        "Starting a drive finishes the current session.".into()
                    } else {
                        v.logging_message.clone()
                    }
                }
                Page::Response => {
                    if s.wheel.is_some() {
                        format!(
                            "Game profile {} · Physical steering travel {}°",
                            s.opts.profile, s.physical_degrees
                        )
                    } else {
                        "Select a wheel to configure its response.".into()
                    }
                }
                Page::Base => format!(
                    "{}\nApply writes this setting to the physical base and checks its readback.",
                    menu.status
                ),
                Page::Data => {
                    if !v.logging_message.is_empty() {
                        v.logging_message.clone()
                    } else {
                        s.opts.out.as_ref().map_or_else(
                            || "Start recording to create a session folder.".into(),
                            |p| format!("Recording directory  {}", p.display()),
                        )
                    }
                }
                Page::Signals => "Raw values reported by the active wheel.".into(),
                Page::Wheel => {
                    if let Some(w) = &v.wizard {
                        w.prompt().to_owned()
                    } else if let Some(b) = &v.binding {
                        if b.is_empty() {
                            "Hold the downshift paddle."
                        } else {
                            "Hold the upshift paddle."
                        }
                        .into()
                    } else if s.wheel.is_none() || s.pilot || s.replay.is_some() {
                        "Start a manual drive with a wheel to map its controls.".into()
                    } else {
                        if v.setup_message.is_empty() {
                            format!(
                                "Profile {}    ·    {}    ·    Feedback {}",
                                s.opts.profile,
                                s.wheel.as_ref().and_then(|w| w.0.name()).unwrap_or("Wheel"),
                                if s.armed { "on" } else { "off" }
                            )
                        } else {
                            v.setup_message.clone()
                        }
                    }
                }
            }
        };
        if txt.0 != val {
            txt.0 = val;
        }
    }
}

#[derive(Component)]
pub(super) struct Meters;
#[derive(Component)]
pub(super) struct Fill(usize);
#[derive(Component)]
pub(super) struct Reading(usize);
pub(super) fn meters(
    s: NonSend<Session>,
    m: Res<Menu>,
    v: Res<View>,
    mut readings: Query<(&Reading, &mut Text)>,
    mut nodes: Query<(&mut Node, Option<&Fill>), Or<(With<Meters>, With<Fill>)>>,
) {
    for (reading, mut t) in &mut readings {
        let n = reading.0;
        let val = if n == 0 {
            format!(
                "{:+.0}°",
                s.input.steer
                    * f64::from(if s.lock_degrees == 0 {
                        s.physical_degrees
                    } else {
                        s.lock_degrees
                    })
                    / 2.
            )
        } else {
            format!("{:.0}%", [s.input.gas, s.input.brake][n - 1] * 100.)
        };
        if t.0 != val {
            t.0 = val;
        }
    }
    for (mut node, fill) in &mut nodes {
        if let Some(fill) = fill {
            let value = [(s.input.steer + 1.) * 0.5, s.input.gas, s.input.brake][fill.0];
            if fill.0 == 0 {
                node.position_type = PositionType::Absolute;
                node.left = percent((value.min(0.5) * 100.) as f32);
                node.width = percent(((value - 0.5).abs() * 100.).max(1.) as f32);
            } else {
                node.width = percent((value * 100.) as f32);
            }
        } else {
            node.display = if m.page == Page::Wheel && v.garage && s.wheel.is_some() {
                Display::Flex
            } else {
                Display::None
            };
        }
    }
}

#[derive(Component)]
pub(super) struct LiveInputs;
#[derive(Component)]
pub(super) struct AxisGrid;
#[derive(Component)]
pub(super) struct AxisCell(usize);
#[derive(Component)]
pub(super) struct AxisName(usize);
#[derive(Component)]
pub(super) struct AxisReading(usize);
pub(super) fn live_inputs(
    s: NonSend<Session>,
    menu: Res<Menu>,
    view: Res<View>,
    mut last: Local<Vec<u16>>,
    mut recent: Local<String>,
    mut panel: Single<(&mut Node, &mut Text), With<LiveInputs>>,
    mut grid: Single<&mut Node, (With<AxisGrid>, Without<LiveInputs>, Without<AxisCell>)>,
    mut cells: Query<(&AxisCell, &mut Node), Without<LiveInputs>>,
    mut axis_text: Query<
        (&mut Text, Option<&AxisName>, Option<&AxisReading>),
        (Or<(With<AxisName>, With<AxisReading>)>, Without<LiveInputs>),
    >,
) {
    let (node, label) = &mut *panel;
    grid.display = if menu.page == Page::Signals && s.wheel.is_some() {
        Display::Flex
    } else {
        Display::None
    };
    let Some(wheel) = s
        .wheel
        .as_ref()
        .filter(|_| view.garage && matches!(menu.page, Page::Wheel | Page::Signals))
    else {
        node.display = Display::None;
        return;
    };
    node.display = Display::Flex;
    let device = &wheel.0;
    let (Ok(axes), Ok(keys)) = (device.get_absinfo(), device.get_key_state()) else {
        label.0 = "Wheel input unavailable".into();
        return;
    };
    let axes: Vec<_> = axes
        .map(|(code, info)| {
            let name = match code.0 {
                0 => "X".into(),
                1 => "Y".into(),
                2 => "Z".into(),
                3 => "RX".into(),
                4 => "RY".into(),
                5 => "RZ".into(),
                6 => "Throttle".into(),
                7 => "Rudder".into(),
                16 => "Hat X".into(),
                17 => "Hat Y".into(),
                n => format!("ABS {n}"),
            };
            (
                format!("{name}    {}..{}", info.minimum(), info.maximum()),
                format!("{}", info.value()),
            )
        })
        .collect();
    let held: Vec<_> = keys.iter().map(|k| k.0).collect();
    let button = |id: u16| format!("{:?} ({id})", evdev::KeyCode(id));
    for id in held.iter().filter(|id| !last.contains(id)) {
        *recent = format!("{} pressed", button(*id));
    }
    for id in last.iter().filter(|id| !held.contains(id)) {
        *recent = format!("{} released", button(*id));
    }
    let names = held
        .iter()
        .copied()
        .map(button)
        .collect::<Vec<_>>()
        .join(", ");
    *last = held;
    if menu.page == Page::Signals {
        for (c, mut node) in &mut cells {
            node.display = if c.0 < axes.len() {
                Display::Flex
            } else {
                Display::None
            };
        }
        for (mut t, name, value) in &mut axis_text {
            let val = if let Some(n) = name {
                axes.get(n.0).map(|a| &a.0)
            } else {
                axes.get(value.unwrap().0).map(|a| &a.1)
            };
            if let Some(val) = val
                && t.0 != *val
            {
                t.0.clone_from(val);
            }
        }
    }
    let display = if menu.page == Page::Wheel {
        format!(
            "BUTTON ACTIVITY\n{}",
            if !names.is_empty() {
                &names
            } else if !recent.is_empty() {
                &recent
            } else {
                "Press a button or paddle"
            }
        )
    } else {
        format!(
            "Held   {}\nLast   {}",
            if names.is_empty() { "None" } else { &names },
            if recent.is_empty() { "—" } else { &recent }
        )
    };
    if label.0 != display {
        label.0 = display;
    }
}
