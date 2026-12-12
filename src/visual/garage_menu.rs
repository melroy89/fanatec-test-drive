pub(super) mod showroom;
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
    Paint(coachwork::Paint),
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
    selected: Option<KeyCode>,
    items: Vec<(String, i32)>,
    index: usize,
    draft: i32,
    status: String,
    response_error: String,
    pub(super) page: Page,
    pub(super) clicked: Option<KeyCode>,
    pub(super) paint: Option<coachwork::Paint>,
}
pub(crate) const ACCENT: Color = Color::srgb(1., 0.79, 0.08);
pub(crate) const PANEL: Color = Color::srgba(0.10, 0.135, 0.17, 0.48);
const TILE: Color = Color::srgba(0.16, 0.205, 0.25, 0.62);
const PALE: Color = Color::srgb(0.755, 0.805, 0.86);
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
const RESPONSE: [(KeyCode, &str, &str); 8] = [
    (
        KeyCode::KeyA,
        "Static damping",
        "Sets the damper strength at rest and at speed. Lower it for a lighter wheel.",
    ),
    (
        KeyCode::KeyB,
        "Dynamic damping",
        "Adds resistance as speed rises. Lower it if fast corners feel heavy.",
    ),
    (
        KeyCode::KeyZ,
        "Steering dead zone",
        "Ignores movement either side of centre. Raise it just enough to remove unwanted steering at rest.",
    ),
    (
        KeyCode::KeyL,
        "Game steering lock",
        "Sets total steering travel from left to right. Match the base for a one-to-one response, or reduce the angle to reach full steering sooner.",
    ),
    (
        KeyCode::F9,
        "Throttle release dead zone",
        "Ignore this much initial throttle travel.",
    ),
    (
        KeyCode::F10,
        "Full throttle at",
        "Reach full throttle at this percentage of calibrated pedal travel.",
    ),
    (
        KeyCode::F11,
        "Brake release dead zone",
        "Ignore this much initial brake travel.",
    ),
    (
        KeyCode::F12,
        "Full brake at",
        "Lower this percentage to reach full braking with less pressure.",
    ),
];
const LOCKS: [u16; 11] = [0, 180, 270, 360, 540, 720, 900, 1080, 1440, 1800, 2520];
fn steps(key: KeyCode, s: &Session) -> (usize, usize) {
    match key {
        KeyCode::F9 | KeyCode::F11 => (
            s.pedal_ranges[usize::from(key == KeyCode::F11)].release as usize,
            20,
        ),
        KeyCode::F10 | KeyCode::F12 => (
            s.pedal_ranges[usize::from(key == KeyCode::F12)].full as usize - 25,
            75,
        ),
        KeyCode::KeyA => (s.damping[0] as usize / 10, 10),
        KeyCode::KeyB => (s.damping[1] as usize / 10, 10),
        KeyCode::KeyZ => (s.dead_degrees as usize, 20),
        _ => (
            LOCKS.iter().position(|v| *v == s.lock_degrees).unwrap_or(0),
            LOCKS.len() - 1,
        ),
    }
}
#[derive(Component)]
pub(super) struct RangeFill(KeyCode);
#[derive(Component)]
pub(super) struct Help;
fn row(
    parent: &mut ChildSpawnerCommands,
    font: &Handle<Font>,
    page: Option<Page>,
    action: Action,
    label: &str,
) {
    let tab = matches!(action, Action::Tab(_));
    let primary = matches!(action, Action::Key(KeyCode::F6 | KeyCode::KeyK));
    let start = matches!(action, Action::Key(KeyCode::F6));
    let drive = page == Some(Page::Drive);
    let response = matches!(action,Action::Key(key) if page==Some(Page::Response) && RESPONSE.iter().any(|r| r.0==key));
    let shortcut = match action {
        Action::Key(KeyCode::KeyG) => Some("G"),
        Action::Key(KeyCode::F3) => Some("F3"),
        Action::Key(KeyCode::F4) => Some("F4"),
        Action::Key(KeyCode::F5) => Some("F5"),
        Action::Key(KeyCode::KeyR) => Some("R"),
        Action::Key(KeyCode::KeyS) => Some("S"),
        Action::Key(KeyCode::KeyH) => Some("H"),
        Action::Key(KeyCode::KeyO) => Some("O"),
        Action::Key(KeyCode::KeyY) => Some("Y"),
        _ => None,
    };
    parent
        .spawn((
            Row(page, action),
            Node {
                min_height: px(if start {
                    70.
                } else if drive {
                    54.
                } else if tab || response {
                    48.
                } else {
                    43.
                }),
                padding: UiRect::axes(px(if tab { 9. } else { 16. }), px(6)),
                border: if tab {
                    UiRect::bottom(px(3))
                } else {
                    UiRect::default()
                },
                align_items: AlignItems::Center,
                column_gap: px(13),
                justify_content: if tab {
                    JustifyContent::Center
                } else {
                    JustifyContent::SpaceBetween
                },
                flex_grow: if tab { 1. } else { 0. },
                ..default()
            },
            BackgroundColor(if primary { ACCENT } else { TILE }),
            BorderColor::all(Color::NONE),
        ))
        .with_children(|c| {
            if let Some(key) = shortcut {
                showroom::keycap(c, font, key, PALE);
            }
            let size = if start {
                30.
            } else if drive {
                21.
            } else {
                19.
            };
            c.spawn((
                text(font, label, size, if primary { INK } else { Color::WHITE }),
                Node {
                    flex_grow: if tab { 0. } else { 1. },
                    ..default()
                },
                TextLayout::no_wrap(),
            ));
            if let Action::Key(key) = action
                && response
            {
                c.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(14),
                        right: px(14),
                        bottom: px(3),
                        height: px(3),
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.22, 0.26, 0.29)),
                ))
                .with_children(|track| {
                    track.spawn((
                        RangeFill(key),
                        Node {
                            height: percent(100),
                            ..default()
                        },
                        BackgroundColor(ACCENT),
                    ));
                });
            }
            if start {
                showroom::keycap(c, font, "F6", INK);
            } else if let Action::Key(key) = action
                && key != KeyCode::KeyG
            {
                c.spawn((
                    Value(action),
                    text(
                        font,
                        "",
                        if drive { 20. } else { 18. },
                        if primary { INK } else { PALE },
                    ),
                    TextLayout::justify(Justify::Right),
                ));
            }
        });
}

// Maintain the same navigation position on all six pages.
const GARAGE_MARGIN: f32 = 44.;
const GARAGE_FRAME_HEIGHT: f32 = 1040.;
const PANEL_WIDTH: f32 = 738.;

pub(super) fn setup(mut c: Commands, assets: Res<AssetServer>) {
    let font = assets.load("alpine/BarlowSemiCondensed-SemiBold.ttf");
    let bold = assets.load("alpine/BarlowSemiCondensed-ExtraBoldItalic.ttf");
    let art = assets.load("alpine/hud.ktx2");
    showroom::setup(&mut c, &font, &bold, &art);
    c.spawn((
        Panel,
        GlobalZIndex(10),
        Node {
            position_type: PositionType::Absolute,
            left: px(GARAGE_MARGIN),
            top: px(GARAGE_MARGIN),
            width: px(PANEL_WIDTH),
            max_width: percent(94),
            row_gap: px(6),
            flex_direction: FlexDirection::Column,
            display: Display::None,
            ..default()
        },
    ))
    .with_children(|c| {
        c.spawn(Node {
            align_items: AlignItems::Center,
            column_gap: px(19),
            margin: UiRect::bottom(px(13)),
            ..default()
        })
        .with_children(|bar| {
            bar.spawn((
                graphic(&art, [359., 144., 516., 82.]),
                Node {
                    width: px(219),
                    height: px(35),
                    ..default()
                },
            ));
            bar.spawn((
                text(&font, "/    GARAGE", 21., ACCENT),
                Node {
                    flex_grow: 1.,
                    ..default()
                },
            ));
            row(bar, &font, None, Action::Key(KeyCode::KeyG), "Resume drive");
        });
        c.spawn((Heading, text(&bold, "DRIVE SETUP", 57., Color::WHITE)));
        c.spawn(Node {
            column_gap: px(4),
            margin: UiRect::bottom(px(14)),
            ..default()
        })
        .with_children(|nav| {
            for (p, name) in [
                (Page::Drive, "DRIVE"),
                (Page::Wheel, "WHEEL"),
                (Page::Signals, "INPUTS"),
                (Page::Response, "RESPONSE"),
                (Page::Base, "BASE"),
                (Page::Data, "DATA"),
            ] {
                row(nav, &font, None, Action::Tab(p), name);
            }
        });
        showroom::course(c, &font, &bold);
        for (key, label) in [
            (KeyCode::KeyR, "Road condition"),
            (KeyCode::F3, "Controller"),
            (KeyCode::F4, "Driving mode"),
            (KeyCode::F5, "Binding profile"),
        ] {
            row(c, &font, Some(Page::Drive), Action::Key(key), label);
        }
        c.spawn((
            Meters,
            Node {
                column_gap: px(10),
                margin: UiRect::bottom(px(8)),
                ..default()
            },
        ))
        .with_children(|c| {
            for (i, name) in ["Steering", "Throttle", "Brake", "Clutch", "Handbrake"]
                .into_iter()
                .enumerate()
            {
                c.spawn((
                    Node {
                        padding: UiRect::all(px(11)),
                        flex_grow: 1.,
                        flex_basis: px(0),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(6),
                        ..default()
                    },
                    BackgroundColor(TILE),
                ))
                .with_children(|meter| {
                    meter.spawn(text(&font, name, 17., PALE));
                    meter.spawn((Reading(i), text(&font, "", 28., Color::WHITE)));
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
                                BackgroundColor(ACCENT),
                            ));
                        });
                    if i != 0 {
                        meter.spawn((Peak(i - 1), text(&font, "", 15., PALE)));
                    }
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
        for (key, label, _) in RESPONSE {
            row(c, &font, Some(Page::Response), Action::Key(key), label);
        }
        for (page, controls) in [
            (
                Page::Drive,
                [
                    (KeyCode::KeyS, "Engine volume"),
                    (KeyCode::KeyH, "Rev gauge"),
                ],
            ),
            (
                Page::Drive,
                [(KeyCode::KeyO, "Rev LEDs"), (KeyCode::KeyY, "Gear display")],
            ),
            (
                Page::Wheel,
                [
                    (KeyCode::KeyQ, "Throttle axis"),
                    (KeyCode::F7, "Invert throttle"),
                ],
            ),
            (
                Page::Wheel,
                [(KeyCode::KeyW, "Brake axis"), (KeyCode::F8, "Invert brake")],
            ),
            (
                Page::Wheel,
                [
                    (KeyCode::KeyE, "Clutch axis"),
                    (KeyCode::KeyI, "Invert clutch"),
                ],
            ),
            (
                Page::Wheel,
                [
                    (KeyCode::KeyM, "Handbrake axis"),
                    (KeyCode::KeyN, "Invert handbrake"),
                ],
            ),
            (
                Page::Data,
                [
                    (KeyCode::Backquote, "Performance panel"),
                    (KeyCode::Digit0, "Panel detail"),
                ],
            ),
            (
                Page::Data,
                [(KeyCode::Digit1, "Steering"), (KeyCode::Digit2, "Throttle")],
            ),
            (
                Page::Data,
                [(KeyCode::Digit3, "Brake"), (KeyCode::Digit4, "Speed")],
            ),
            (
                Page::Data,
                [(KeyCode::Digit5, "Yaw"), (KeyCode::Digit6, "Slip")],
            ),
            (
                Page::Data,
                [(KeyCode::Digit7, "Force level"), (KeyCode::Digit8, "Gain")],
            ),
        ] {
            c.spawn((
                ControlPair(page),
                Node {
                    display: Display::Grid,
                    grid_template_columns: vec![GridTrack::fr(1.), GridTrack::fr(1.)],
                    column_gap: px(10),
                    ..default()
                },
            ))
            .with_children(|pair| {
                for (key, label) in controls {
                    row(pair, &font, Some(page), Action::Key(key), label);
                }
            });
        }
        for (page, key, label) in [
            (Page::Base, KeyCode::KeyJ, "Driver setting"),
            (Page::Base, KeyCode::Minus, "Decrease value"),
            (Page::Base, KeyCode::Equal, "Increase value"),
            (Page::Base, KeyCode::KeyV, "Apply to wheelbase"),
            (Page::Wheel, KeyCode::Backspace, "Reset pedal peaks"),
            (Page::Wheel, KeyCode::KeyK, "Calibrate steering & pedals"),
            (Page::Wheel, KeyCode::KeyP, "Bind shift paddles"),
            (Page::Wheel, KeyCode::Enter, "Capture position"),
            (Page::Response, KeyCode::KeyX, "Shift feel"),
            (Page::Response, KeyCode::BracketLeft, "Reduce force gain"),
            (Page::Response, KeyCode::BracketRight, "Increase force gain"),
            (Page::Response, KeyCode::KeyF, "Solo effect"),
            (Page::Data, KeyCode::KeyT, "Telemetry recording"),
            (Page::Data, KeyCode::Digit9, "Record performance"),
            (Page::Data, KeyCode::KeyU, "USB recording"),
        ] {
            row(c, &font, Some(page), Action::Key(key), label);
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
            &bold,
            Some(Page::Drive),
            Action::Key(KeyCode::F6),
            "START DRIVE",
        );
        c.spawn((
            Help,
            Node {
                margin: UiRect::top(px(10)),
                border: UiRect::left(px(2)),
                padding: UiRect::axes(px(12), px(3)),
                ..default()
            },
            BorderColor::all(ACCENT),
        ))
        .with_children(|rail| {
            rail.spawn((GuideText, text(&font, "", 17., PALE)));
        });
    });
}
#[derive(Component)]
pub(super) struct ControlPair(Page);
fn binding(view: &View) -> bool {
    view.wizard.is_some() || view.binding.is_some()
}
fn available(key: KeyCode, s: &Session, v: &View) -> bool {
    match key {
        KeyCode::KeyR => !s.opts.legacy_physics && !binding(v),
        KeyCode::KeyO => v.settings.as_ref().is_some_and(|s| s.has_rpm_leds),
        KeyCode::KeyY => v.settings.as_ref().is_some_and(|s| s.has_display),
        KeyCode::KeyK | KeyCode::KeyP => s.wheel.is_some() && !s.pilot && s.replay.is_none(),
        KeyCode::KeyN => {
            !binding(v) && s.opts.handbrake_axis.is_some() && !s.pilot && s.replay.is_none()
        }
        KeyCode::KeyI => {
            !binding(v) && s.opts.clutch_axis.is_some() && !s.pilot && s.replay.is_none()
        }
        KeyCode::Backspace
        | KeyCode::KeyM
        | KeyCode::KeyQ
        | KeyCode::KeyW
        | KeyCode::KeyE
        | KeyCode::F7
        | KeyCode::F8 => !binding(v) && s.wheel.is_some() && !s.pilot && s.replay.is_none(),
        KeyCode::Enter => binding(v),
        KeyCode::F6 | KeyCode::F2 | KeyCode::F3 | KeyCode::F4 | KeyCode::F5 => !binding(v),
        KeyCode::KeyT => true,
        KeyCode::KeyU => s.opts.device.is_some() || s.opts.wheel.is_some(),
        KeyCode::KeyX | KeyCode::BracketLeft | KeyCode::BracketRight | KeyCode::KeyF => {
            s.replay.is_none()
        }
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
        Option<&mut BorderColor>,
    )>,
) {
    menu.clicked = None;
    menu.paint = None;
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
    let mut set_step = None;
    if menu.page == Page::Response {
        let mut i = RESPONSE
            .iter()
            .position(|r| Some(r.0) == menu.selected)
            .unwrap_or(0);
        if k.just_pressed(KeyCode::ArrowDown) {
            i = (i + 1) % RESPONSE.len();
        }
        if k.just_pressed(KeyCode::ArrowUp) {
            i = (i + RESPONSE.len() - 1) % RESPONSE.len();
        }
        menu.selected = Some(RESPONSE[i].0);
        let (value, max) = steps(RESPONSE[i].0, &s);
        if k.just_pressed(KeyCode::ArrowLeft) {
            set_step = Some((RESPONSE[i].0, value.saturating_sub(1)));
        }
        if k.just_pressed(KeyCode::ArrowRight) {
            set_step = Some((RESPONSE[i].0, (value + 1).min(max)));
        }
    }
    let before = menu.page;
    let page = menu.page;
    for (row, node, tr, mut bg, border) in &mut rows {
        if row.0.is_some_and(|p| p != page) {
            continue;
        }
        let enabled = match row.1 {
            Action::Tab(_) => true,
            Action::Paint(_) => !binding(&v),
            Action::Key(key) => available(key, &s, &v),
        };
        let hover = enabled
            && w.physical_cursor_position()
                .is_some_and(|p| node.contains_point(*tr, p));
        let active = matches!(row.1,Action::Tab(p) if p==page)
            || matches!(row.1,Action::Key(key) if page==Page::Response && Some(key)==menu.selected);
        let tab = matches!(row.1, Action::Tab(_));
        if tab && let Some(mut border) = border {
            *border = BorderColor::all(if active {
                ACCENT
            } else {
                Color::srgba(0.63, 0.69, 0.77, 0.23)
            });
        }
        bg.0 = if let Action::Paint(paint) = row.1 {
            if v.paint == paint {
                ACCENT
            } else if hover {
                Color::WHITE
            } else {
                Color::NONE
            }
        } else if matches!(row.1, Action::Key(KeyCode::F6 | KeyCode::KeyK)) {
            if !enabled {
                Color::srgb(0.43, 0.46, 0.5)
            } else if hover {
                Color::srgb(1., 0.88, 0.36)
            } else {
                ACCENT
            }
        } else if active {
            Color::srgba(0.33, 0.30, 0.17, 0.78)
        } else if hover {
            Color::srgb(0.23, 0.29, 0.35)
        } else if tab {
            Color::NONE
        } else if enabled {
            TILE
        } else {
            PANEL
        };
        if hover && mouse.just_pressed(MouseButton::Left) {
            match row.1 {
                Action::Tab(p) => menu.page = p,
                Action::Paint(p) => menu.paint = Some(p),
                Action::Key(key)
                    if page == Page::Response && RESPONSE.iter().any(|r| r.0 == key) =>
                {
                    menu.selected = Some(key);
                    if let Some(local) = tr
                        .try_inverse()
                        .zip(w.physical_cursor_position())
                        .map(|(inv, p)| inv.transform_point2(p))
                    {
                        let margin = 14. / node.inverse_scale_factor();
                        let fraction = ((local.x + node.size().x / 2. - margin)
                            / (node.size().x - 2. * margin))
                            .clamp(0., 1.);
                        set_step =
                            Some((key, (fraction * steps(key, &s).1 as f32).round() as usize));
                    }
                }
                Action::Key(key) => menu.clicked = Some(key),
            }
        }
    }
    let clicked = menu.clicked;
    let pressed = |key| k.just_pressed(key) || clicked == Some(key);
    if menu.page == Page::Response
        && s.wheel.is_some()
        && s.replay.is_none()
        && (set_step.is_some() || RESPONSE.iter().any(|r| pressed(r.0)))
    {
        let (key, value) = set_step.unwrap_or_else(|| {
            let key = RESPONSE.iter().find(|r| pressed(r.0)).unwrap().0;
            let (n, max) = steps(key, &s);
            (key, (n + 1) % (max + 1))
        });
        menu.selected = Some(key);
        match key {
            KeyCode::F9 | KeyCode::F11 => {
                s.pedal_ranges[usize::from(key == KeyCode::F11)].release = value as u8
            }
            KeyCode::F10 | KeyCode::F12 => {
                s.pedal_ranges[usize::from(key == KeyCode::F12)].full = 25 + value as u8
            }
            KeyCode::KeyZ => s.dead_degrees = value as u16,
            KeyCode::KeyL => s.lock_degrees = LOCKS[value],
            _ => {
                let i = usize::from(key == KeyCode::KeyB);
                s.damping[i] = (value * 10) as u8;
                let tick = s.car.tick;
                let damping = s.damping;
                s.tape.damping_changes.insert(tick, damping);
            }
        }
        menu.response_error = drive_settings::save(&s)
            .err()
            .map(|e| format!("Profile could not be saved: {e}"))
            .unwrap_or_default();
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
    session: NonSend<Session>,
    menu: Res<Menu>,
    v: Res<View>,
    w: Single<&Window, With<PrimaryWindow>>,
    mut scale: ResMut<UiScale>,
    mut nodes: Query<
        (
            &mut Node,
            Option<&Panel>,
            Option<&Row>,
            Option<&ControlPair>,
            Option<&Hud>,
            Option<&race_hud::RevGauge>,
            Option<&StatusPanel>,
        ),
        Or<(
            With<Panel>,
            With<Row>,
            With<ControlPair>,
            With<Hud>,
            With<StatusPanel>,
        )>,
    >,
) {
    let target_scale = if v.garage {
        (w.height() / (GARAGE_FRAME_HEIGHT + 2. * GARAGE_MARGIN))
            .min(w.width() / 1730.)
            .clamp(0.42, 1.3)
    } else {
        (w.height() / 900.).min(w.width() / 1280.).clamp(0.55, 1.15)
    };
    // Avoid invalidating the UI layout on every driving frame.
    if scale.0 != target_scale {
        scale.0 = target_scale;
    }
    for (mut node, p, row, pair, h, gauge, status) in &mut nodes {
        let show = if p.is_some() {
            v.garage
        } else if h.is_some() || status.is_some() {
            !v.garage
                && gauge.is_none_or(|g| *g == v.rev_gauge)
                && (!v.clean || (status.is_some() && session.armed))
        } else if let Some(pair) = pair {
            menu.page == pair.0
        } else {
            row.unwrap().0.is_none_or(|p| p == menu.page)
                && (!matches!(row.unwrap().1, Action::Key(KeyCode::Enter)) || binding(&v))
        };
        let display = if !show {
            Display::None
        } else if pair.is_some() {
            Display::Grid
        } else {
            Display::Flex
        };
        if node.display != display {
            node.display = display;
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
    for (mut txt, value, head, note) in &mut texts {
        let mut val = if head.is_some() {
            menu.page.title().to_uppercase()
        } else if let Some(Value(Action::Key(key))) = value {
            match key {
                KeyCode::KeyH => v.rev_gauge.label().into(),
                KeyCode::KeyS => format!("{}%", v.engine_volume),
                KeyCode::KeyR if s.opts.legacy_physics => "Legacy physics".into(),
                KeyCode::F2 => set.value(*key).to_uppercase(),
                KeyCode::KeyO
                | KeyCode::KeyY
                | KeyCode::KeyR
                | KeyCode::F3
                | KeyCode::F4
                | KeyCode::F5 => set.value(*key),
                KeyCode::KeyQ | KeyCode::KeyW => format!(
                    "ABS {}",
                    drive_settings::pedal_setting(&s, if *key == KeyCode::KeyQ { 1 } else { 2 }).0
                ),
                KeyCode::KeyE => s
                    .opts
                    .clutch_axis
                    .map_or_else(|| "Unassigned".into(), |a| format!("ABS {a}")),
                KeyCode::KeyM => s
                    .opts
                    .handbrake_axis
                    .map_or_else(|| "Unassigned".into(), |a| format!("ABS {a}")),
                KeyCode::KeyN => if s.opts.handbrake_axis.is_none() {
                    "—"
                } else if s.handbrake_inverted {
                    "On"
                } else {
                    "Off"
                }
                .into(),
                KeyCode::Backspace => "Reset".into(),
                KeyCode::KeyI => if s.opts.clutch_axis.is_none() {
                    "—"
                } else if s.clutch_inverted {
                    "On"
                } else {
                    "Off"
                }
                .into(),
                KeyCode::F7 | KeyCode::F8 if s.wheel.is_some() => {
                    let (axis, invert) =
                        drive_settings::pedal_setting(&s, if *key == KeyCode::F7 { 1 } else { 2 });
                    format!("{} · ABS {axis}", if invert { "On" } else { "Off" })
                }
                KeyCode::F7 | KeyCode::F8 => "Select wheel".into(),
                KeyCode::F9 | KeyCode::F11 => format!(
                    "{}%",
                    s.pedal_ranges[usize::from(*key == KeyCode::F11)].release
                ),
                KeyCode::F10 | KeyCode::F12 => format!(
                    "{}%",
                    s.pedal_ranges[usize::from(*key == KeyCode::F12)].full
                ),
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
                KeyCode::KeyX => format!("{}%", s.opts.shift_feel),
                KeyCode::BracketLeft => "-10%".into(),
                KeyCode::BracketRight => "+10%".into(),
                KeyCode::KeyF => s
                    .opts
                    .solo
                    .map_or_else(|| "All".into(), |n| format!("Type {n}")),
                KeyCode::Backquote => if s.opts.performance_panel {
                    "On"
                } else {
                    "Off"
                }
                .into(),
                KeyCode::Digit0 => if s.opts.performance_details {
                    "Detailed"
                } else {
                    "Compact"
                }
                .into(),
                KeyCode::Digit9 => if s.opts.no_performance_telemetry {
                    "Off"
                } else {
                    "On"
                }
                .into(),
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
                        String::new()
                    } else {
                        v.logging_message.clone()
                    }
                }
                Page::Response => {
                    if !menu.response_error.is_empty() {
                        menu.response_error.clone()
                    } else if s.wheel.is_some() {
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
                        v.setup_message.clone()
                    }
                }
            }
        };
        if note.is_some() {
            let state = match (s.backend, s.resume_armed) {
                (Backend::Trace, _) => "FFB off",
                (_, true) => "FFB resumes on drive",
                (_, false) => "FFB disarmed",
            };
            if !val.is_empty() {
                val.push('\n');
            }
            val.push_str(&format!(
                "Active profile {} · {:?} · Gain {}% · {}",
                s.opts.profile, s.backend, s.opts.gain, state
            ));
        }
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
#[derive(Component)]
pub(super) struct Peak(usize);
pub(super) fn meters(
    s: NonSend<Session>,
    m: Res<Menu>,
    v: Res<View>,
    mut readings: Query<(&Reading, &mut Text)>,
    mut peaks: Query<(&Peak, &mut Text), Without<Reading>>,
    mut nodes: Query<(&mut Node, Option<&Fill>), Or<(With<Meters>, With<Fill>)>>,
) {
    if !v.garage || m.page != Page::Wheel || s.wheel.is_none() {
        for (mut node, fill) in &mut nodes {
            if fill.is_none() && node.display != Display::None {
                node.display = Display::None;
            }
        }
        return;
    }
    for (peak, mut label) in &mut peaks {
        let n = peak.0;
        let g = &s.garage_sample;
        let value = if n == 2 && s.opts.clutch_axis.is_none()
            || n == 3 && s.opts.handbrake_axis.is_none()
        {
            String::new()
        } else if n < 2 {
            format!(
                "Max {:.0}%\nInput {:.0}%\nMax in {:.0}%",
                100. * g.peaks[n],
                100. * g.calibrated[n],
                100. * g.input_peaks[n]
            )
        } else {
            format!("Max {:.0}%", 100. * g.peaks[n])
        };
        if label.0 != value {
            label.0 = value;
        }
    }
    for (reading, mut t) in &mut readings {
        let n = reading.0;
        let val = if n == 0 {
            format!(
                "{:+.0}°",
                s.garage_sample.mapped.steer
                    * f64::from(if s.lock_degrees == 0 {
                        s.physical_degrees
                    } else {
                        s.lock_degrees
                    })
                    / 2.
            )
        } else if (n == 3 && s.opts.clutch_axis.is_none())
            || (n == 4 && s.opts.handbrake_axis.is_none())
        {
            "—".into()
        } else {
            format!(
                "{:.0}%",
                [
                    s.garage_sample.mapped.gas,
                    s.garage_sample.mapped.brake,
                    s.garage_sample.mapped.clutch,
                    s.garage_sample.mapped.handbrake
                ][n - 1]
                    * 100.
            )
        };
        if t.0 != val {
            t.0 = val;
        }
    }
    for (mut node, fill) in &mut nodes {
        if let Some(fill) = fill {
            let value = [
                (s.garage_sample.mapped.steer + 1.) * 0.5,
                s.garage_sample.mapped.gas,
                s.garage_sample.mapped.brake,
                s.garage_sample.mapped.clutch,
                s.garage_sample.mapped.handbrake,
            ][fill.0];
            if fill.0 == 0 {
                node.position_type = PositionType::Absolute;
                node.left = percent((value.min(0.5) * 100.) as f32);
                node.width = percent(((value - 0.5).abs() * 100.).max(1.) as f32);
            } else {
                node.width = percent((value * 100.) as f32);
            }
        } else {
            node.display = Display::Flex;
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
    let _ = wheel;
    let axes: Vec<_> = s
        .garage_sample
        .axes
        .iter()
        .map(|(code, lo, hi, value)| (format!("ABS {code}    {lo}..{hi}"), value.to_string()))
        .collect();
    let names = s
        .garage_sample
        .buttons
        .iter()
        .map(|id| format!("{:?} ({id})", evdev::KeyCode(*id)))
        .collect::<Vec<_>>()
        .join(", ");
    let recent = &s.garage_sample.last_transition;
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
                recent
            } else {
                "Press a button or paddle"
            }
        )
    } else {
        format!(
            "Held   {}\nLast   {}",
            if names.is_empty() { "None" } else { &names },
            if recent.is_empty() { "—" } else { recent }
        )
    };
    if label.0 != display {
        label.0 = display;
    }
}

#[derive(Component)]
pub(super) struct GuideText;
pub(super) fn guide(
    menu: Res<Menu>,
    v: Res<View>,
    s: NonSend<Session>,
    mut caption: Single<&mut Text, With<GuideText>>,
    mut bars: Query<(&RangeFill, &mut Node)>,
) {
    if !v.garage {
        return;
    }
    let body=match menu.page{
        Page::Response=>{let (_,name,help)=RESPONSE.iter().find(|r|Some(r.0)==menu.selected).unwrap_or(&RESPONSE[0]);format!("{name}  ·  {help}\nClick a range to set its value. Use up/down to select and left/right to adjust.")},
        Page::Drive=>"Starting a new drive ends this session. Resume drive keeps the current course and conditions.".into(),
        Page::Wheel=>"Turn the wheel and press each pedal separately. Watch the meters before calibrating or binding your paddles.".into(),
        Page::Signals=>"Each channel shows its raw value and reported range. Move one physical control at a time to identify its axis.".into(),
        Page::Base=>"Changes take effect on the base when you apply them. The game then reads the value back from the driver.".into(),
        Page::Data=>"Choose which signals to log. USB recording requires a readable monitor for the selected wheel.".into()
    };
    if caption.0 != body {
        caption.0 = body;
    }
    for (bar, mut node) in &mut bars {
        let (n, max) = steps(bar.0, &s);
        node.width = percent(100. * n as f32 / max as f32);
    }
}
