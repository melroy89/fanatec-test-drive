use super::*;

const WHITE: Color = Color::srgb(0.98, 0.985, 0.99);
const MUTED: Color = Color::srgb(0.78, 0.82, 0.87);
const BACK: Color = Color::srgba(0.035, 0.055, 0.075, 0.85);
const INK: Color = Color::srgb(0.038, 0.066, 0.095);
const SIGNAL: Color = garage_menu::ACCENT;

#[derive(Component, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum RevGauge {
    Digital,
    #[default]
    Analog,
}

impl RevGauge {
    pub fn load() -> Self {
        Self::from_preference(preferences::read("rev-gauge").as_deref())
    }

    fn from_preference(saved: Option<&str>) -> Self {
        match saved {
            Some("Digital") => Self::Digital,
            Some("Analog") => Self::Analog,
            _ => Self::default(),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Digital => "Digital",
            Self::Analog => "Analog",
        }
    }

    pub fn toggle(&mut self) -> anyhow::Result<()> {
        *self = match self {
            Self::Digital => Self::Analog,
            Self::Analog => Self::Digital,
        };
        preferences::write("rev-gauge", self.label())
    }
}

#[derive(Component)]
pub(super) struct Needle;

fn dial_angle(rpm: f64) -> f32 {
    -131. + 262. * (rpm / 8000.).clamp(0., 1.) as f32
}

#[derive(Component)]
pub(super) enum Field {
    Rpm,
    Gear,
    Velocity,
    Clock,
    Session,
    Section,
    Timing,
    Delta,
    Detail,
    Status,
}
#[derive(Component)]
pub(super) struct Progress;
#[derive(Component)]
pub(super) struct RevSegment(u16);

fn rounded(x: f32, y: f32, width: f32, height: f32) -> Node {
    Node {
        border_radius: BorderRadius::MAX,
        ..rect(x, y, width, height)
    }
}

fn shift_lights(g: &mut ChildSpawnerCommands) {
    // Keep every layer on the strip's centreline, even at fractional HUD scales.
    const HEIGHT: f32 = 18.;
    g.spawn((
        bevy::ui::LayoutConfig {
            use_rounding: false,
        },
        rounded(28., 21., 286., HEIGHT),
        BackgroundColor(Color::srgb(0.018, 0.028, 0.042)),
    ))
    .with_children(|strip| {
        for i in 0..16 {
            // Two lenses per 1,000 RPM division, with a 3 px inset at each end.
            let x = 3. + (i as f32 + 0.5) * 17.5;
            let lens =
                |radius: f32| rounded(x - radius, HEIGHT / 2. - radius, 2. * radius, 2. * radius);
            let tint = match i {
                0..=7 => Color::srgb(0.04, 1., 0.55),
                8..=11 => Color::srgb(1., 0.67, 0.06),
                _ => Color::srgb(1., 0.1, 0.18),
            };
            strip.spawn((lens(6.), BackgroundColor(tint.with_alpha(0.2))));
            strip
                .spawn((
                    RevSegment(i * 500),
                    Visibility::Hidden,
                    lens(11.),
                    BackgroundColor(tint.with_alpha(0.07)),
                ))
                .with_children(|led| {
                    for (radius, color) in [
                        (8., tint.with_alpha(0.21)),
                        (6., tint),
                        (3., WHITE.with_alpha(0.85)),
                    ] {
                        led.spawn((
                            rounded(11. - radius, 11. - radius, 2. * radius, 2. * radius),
                            BackgroundColor(color),
                        ));
                    }
                });
        }
    });
}
#[derive(Component)]
pub(super) struct Pedal(bool);

fn label(font: &Handle<Font>, value: &str, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(value),
        TextFont {
            font: font.clone().into(),
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
    )
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(x),
        top: px(y),
        width: px(w),
        height: px(h),
        ..default()
    }
}

fn pedals(g: &mut ChildSpawnerCommands, left: f32, right: f32, y: f32, width: f32) {
    for (x, throttle, color) in [
        (left, true, Color::srgb(0.32, 0.94, 0.67)),
        (right, false, Color::srgb(1., 0.28, 0.18)),
    ] {
        g.spawn((
            rect(x, y, width, 5.),
            BackgroundColor(Color::srgba(0.68, 0.75, 0.83, 0.27)),
        ))
        .with_children(|track| {
            track.spawn((
                Pedal(throttle),
                Node {
                    height: percent(100),
                    width: px(0),
                    ..default()
                },
                BackgroundColor(color),
            ));
        });
    }
}

fn analog_cluster(c: &mut Commands, font: &Handle<Font>) {
    c.spawn((
        Hud,
        RevGauge::Analog,
        Node {
            position_type: PositionType::Absolute,
            right: px(32),
            bottom: px(28),
            width: px(216),
            height: px(216),
            ..default()
        },
    ))
    .with_children(|g| {
        let mut disk = rounded(0., 0., 216., 216.);
        disk.border = UiRect::all(px(1));
        g.spawn((
            disk,
            BackgroundColor(BACK),
            BorderColor::all(MUTED.with_alpha(0.54)),
        ));
        g.spawn((
            rounded(15., 15., 186., 186.),
            BackgroundColor(INK.with_alpha(0.42)),
        ));
        // Rotate around the same pivot as the needle, including on fractional UI scales.
        for i in 0..=32 {
            let rpm = i * 250;
            let angle = dial_angle(f64::from(rpm));
            let major = i % 4 == 0;
            let redline = rpm >= 7000;
            let color = if redline {
                Color::srgb(1., 0.23, 0.16)
            } else {
                WHITE
            };
            let (width, length) = if major { (3., 15.) } else { (2., 8.) };
            let tick = || rounded(108. - width / 2., 6., width, length);
            g.spawn((
                rect(0., 0., 216., 216.),
                UiTransform::from_rotation(Rot2::degrees(angle)),
            ))
            .with_children(|mark| {
                let alpha = if redline || major { 0.78 } else { 0.36 };
                mark.spawn((tick(), BackgroundColor(color.with_alpha(alpha))));
                mark.spawn((
                    RevSegment(rpm),
                    Visibility::Hidden,
                    tick(),
                    BackgroundColor(color),
                ));
            });
            if major {
                let a = angle.to_radians();
                g.spawn((
                    rect(96. + 76. * a.sin(), 99. - 76. * a.cos(), 24., 20.),
                    TextLayout::justify(Justify::Center),
                    label(
                        font,
                        &(i / 4).to_string(),
                        13.,
                        if redline { color } else { MUTED },
                    ),
                ));
            }
        }
        g.spawn((Needle, rect(0., 0., 216., 216.)))
            .with_children(|n| {
                n.spawn((rounded(105., 4., 6., 22.), BackgroundColor(SIGNAL)));
            });
        for (field, top, size) in [(Field::Gear, 34., 62.), (Field::Velocity, 113., 39.)] {
            g.spawn((
                field,
                rect(0., top, 216., size + 14.),
                TextLayout::justify(Justify::Center),
                label(font, "", size, WHITE),
            ));
        }
        g.spawn((
            Field::Rpm,
            rect(0., 189., 216., 20.),
            TextLayout::justify(Justify::Center),
            label(font, "", 13., SIGNAL),
        ));
        pedals(g, 58., 112., 181., 46.);
        for (name, top) in [("GEAR", 99.), ("KM/H", 160.)] {
            g.spawn((
                rect(0., top, 216., 20.),
                TextLayout::justify(Justify::Center),
                label(font, name, 13., MUTED),
            ));
        }
    });
}

fn digital_cluster(
    c: &mut Commands,
    art: &Handle<Image>,
    font: &Handle<Font>,
    bold: &Handle<Font>,
) {
    c.spawn((
        Hud,
        RevGauge::Digital,
        graphic(art, [0., 0., 328., 168.]),
        Node {
            position_type: PositionType::Absolute,
            right: px(32),
            bottom: px(30),
            width: px(328),
            height: px(168),
            ..default()
        },
    ))
    .with_children(|g| {
        shift_lights(g);
        g.spawn((
            Field::Gear,
            rect(235., 43., 79., 72.),
            TextLayout::justify(Justify::Center),
            label(bold, "", 56., INK),
        ));
        g.spawn((
            Field::Velocity,
            rect(8., 33., 128., 105.),
            TextLayout::justify(Justify::Right),
            label(bold, "", 79., WHITE),
        ));
        g.spawn((
            Field::Rpm,
            rect(136., 56., 84., 24.),
            TextLayout::justify(Justify::Center),
            label(font, "", 15., MUTED),
        ));
        pedals(g, 50., 210., 146., 97.);
    });
}

pub(super) fn setup(
    mut c: Commands,
    assets: Res<AssetServer>,
    device: Res<bevy::render::renderer::RenderDevice>,
    mut materials: ResMut<Assets<super::performance::GraphMaterial>>,
) {
    let graphs = super::performance::Graphs::new(&device, &mut materials);
    let font = assets.load("alpine/BarlowSemiCondensed-SemiBold.ttf");
    let bold = assets.load("alpine/BarlowSemiCondensed-ExtraBoldItalic.ttf");
    let art = assets.load("alpine/hud.ktx2");
    analog_cluster(&mut c, &font);
    digital_cluster(&mut c, &art, &font, &bold);
    c.spawn((
        Hud,
        Node {
            position_type: PositionType::Absolute,
            left: px(31),
            top: px(30),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Start,
            row_gap: px(3),
            ..default()
        },
    ))
    .with_children(|h| {
        h.spawn((
            graphic(&art, [0., 184., 336., 92.]),
            Node {
                width: px(336),
                height: px(92),
                ..default()
            },
        ))
        .with_children(|row| {
            row.spawn((
                Field::Session,
                rect(0., 8., 94., 39.),
                TextLayout::justify(Justify::Center),
                label(&bold, "", 24., INK),
            ));
            row.spawn((
                Field::Clock,
                rect(103., 1., 172., 51.),
                TextLayout::justify(Justify::Center),
                label(&bold, "", 37., WHITE),
            ));
            row.spawn((Progress, rect(0., 51., 0., 3.), BackgroundColor(SIGNAL)));
            row.spawn((
                Field::Section,
                rect(12., 61., 316., 31.),
                TextLayout::no_wrap(),
                label(&font, "", 18., WHITE),
            ));
        });
        for field in [Field::Timing, Field::Delta] {
            h.spawn((
                field,
                Node {
                    padding: UiRect::axes(px(12), px(4)),
                    ..default()
                },
                TextLayout::no_wrap(),
                BackgroundColor(BACK),
                label(&font, "", 17., WHITE),
            ));
        }
    });
    c.spawn((
        StatusPanel,
        Node {
            position_type: PositionType::Absolute,
            top: px(30),
            right: px(32),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::End,
            row_gap: px(6),
            ..default()
        },
    ))
    .with_children(|h| {
        h.spawn((
            Field::Status,
            Node {
                padding: UiRect::axes(px(13), px(7)),
                border: UiRect::right(px(3)),
                ..default()
            },
            BorderColor::all(SIGNAL),
            BackgroundColor(BACK),
            label(&font, "", 15., WHITE),
        ));
        h.spawn((
            Field::Detail,
            Node {
                padding: UiRect::axes(px(12), px(7)),
                ..default()
            },
            BackgroundColor(BACK),
            label(&font, "", 15., MUTED),
        ));
        super::performance::spawn(h, &font, &graphs);
    });
    c.insert_resource(graphs);
}

// Chassis settling can move the projected station across the timing line at rest.
// Retain the last displayed position until travel exceeds the distance tolerance.
fn displayed_station(previous: &mut f64, station: f64) -> f64 {
    if (station - *previous).abs() >= 0.75 {
        *previous = station;
    }
    *previous
}

pub(super) fn update(
    s: NonSend<Session>,
    v: Res<View>,
    instruments: Res<Instruments>,
    mut last_station: Local<f64>,
    mut fields: Query<
        (&Field, &mut Text, &mut TextColor, &mut Node),
        (Without<Pedal>, Without<Progress>),
    >,
    mut needle: Single<(&mut UiTransform, &mut Visibility), With<Needle>>,
    mut segments: Query<(&RevSegment, &mut Visibility), Without<Needle>>,
    mut pedals: Query<(&Pedal, &mut Node)>,
    mut progress: Single<&mut Node, (With<Progress>, Without<Pedal>)>,
) {
    if v.garage || (v.clean && !s.armed) {
        return;
    }
    let car = &s.car;
    let station = displayed_station(&mut last_station, car.s);
    let rpm = car
        .dynamics
        .as_ref()
        .map(|d| d.engine_omega * 60. / std::f64::consts::TAU);
    if v.rev_gauge == RevGauge::Analog {
        let (rotation, visible) = &mut *needle;
        if let Some(value) = rpm {
            rotation.rotation = Rot2::degrees(dial_angle(value));
            **visible = Visibility::Inherited;
        } else {
            **visible = Visibility::Hidden;
        }
    }
    let fraction = if car.track.open_lane() {
        (station / LENGTH).clamp(0., 1.)
    } else {
        station.rem_euclid(LENGTH) / LENGTH
    };
    progress.width = px(295. * fraction as f32);
    for (segment, mut visible) in &mut segments {
        let state = if rpm.is_some_and(|v| v > f64::from(segment.0)) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visible != state {
            *visible = state;
        }
    }
    for (pedal, mut node) in &mut pedals {
        node.width = percent(100. * if pedal.0 { s.input.gas } else { s.input.brake } as f32);
    }
    let finished = player_finished_lane(&s);
    for (field, mut text, mut color, mut node) in &mut fields {
        let value = match field {
            Field::Rpm => rpm
                .map(|v| format!("{:.0} RPM", (v / 50.).round() * 50.))
                .unwrap_or_default(),
            Field::Gear => match displayed_gear(car) {
                -1 => "R".into(),
                0 => "N".into(),
                gear => gear.to_string(),
            },
            Field::Velocity => format!("{:.0}", car.speed_kmh()),
            Field::Clock => {
                let hundredths = (if finished {
                    car.tick as f64 * DT
                } else {
                    instruments.elapsed(car)
                } * 100.)
                    .floor() as u64;
                format!(
                    "{:02}:{:02}.{:02}",
                    hundredths / 6000,
                    hundredths / 100 % 60,
                    hundredths % 100
                )
            }
            Field::Session => {
                if finished {
                    "FINISH".into()
                } else if car.track.open_lane() {
                    "RUN".into()
                } else {
                    format!("LAP  {:02}", station.div_euclid(LENGTH) as u64 + 1)
                }
            }
            Field::Section => {
                if finished {
                    format!("{:.0} m    ·    Enter or Esc to close", car.metres)
                } else {
                    let current = match (car.track, section(station)) {
                        (Track::Circuit, 6)
                            if car.contacts.contains(&Surface::Ice)
                                && (car.contacts[0] != car.contacts[1]
                                    || car.contacts[2] != car.contacts[3]) =>
                        {
                            "Split grip / ice"
                        }
                        (Track::Circuit, 5 | 6) if car.contacts.contains(&Surface::Ice) => {
                            "Ice contact"
                        }
                        (Track::Circuit, 5) if station.rem_euclid(LENGTH) < 319. => "Ice ahead",
                        (Track::Circuit, 6) if station.rem_euclid(LENGTH) < 381. => {
                            "Split grip ahead"
                        }
                        (Track::Circuit, 5 | 6) => "Asphalt",
                        _ => car.track.segment(station),
                    };
                    format!("{current}   ›   {}", car.track.next_segment(station))
                }
            }
            Field::Delta => {
                if let Some(delta) = instruments.delta(car) {
                    color.0 = if delta < 0. {
                        Color::srgb(0.45, 0.94, 0.64)
                    } else {
                        Color::srgb(1., 0.62, 0.49)
                    };
                    format!("DELTA    {delta:+.2} s")
                } else {
                    String::new()
                }
            }
            Field::Timing => {
                use std::fmt::Write;
                let mut line = String::new();
                if let Some(&end) = s.sectors.last() {
                    let prev = s.sectors.iter().rev().nth(1).copied().unwrap_or(0);
                    let _ = write!(line, "Sector  {:.2} s", (end - prev) as f64 * DT);
                }
                if let Some(best) = s
                    .laps
                    .iter()
                    .zip(std::iter::once(&0).chain(s.laps.iter()))
                    .map(|(a, b)| a - b)
                    .min()
                {
                    let _ = write!(line, "    Best  {:.2} s", best as f64 * DT);
                }
                if let Some((g, _)) = &s.ghost {
                    let _ = write!(line, "    Ghost  {:+.1} m", car.metres - g.metres);
                }
                line.trim_start().to_owned()
            }
            Field::Status => {
                let mode = if s.replay.is_some() {
                    "REPLAY"
                } else if s.pilot {
                    "AUTOPILOT"
                } else {
                    "DRIVE"
                };
                let output = if s.armed {
                    "FFB ON  ·  F1"
                } else if s.backend == Backend::Trace {
                    "FFB OFF"
                } else {
                    "FFB OFF  ·  F1"
                };
                let mut line = format!("{mode}    /    {output}");
                if !v.clean && !finished {
                    if car.speed_kmh() < 1. && s.replay.is_none() {
                        line.push_str("      G  Garage     R  Recover     C  View");
                    }
                    line.push_str(if s.opts.performance_panel {
                        "     ~  Hide FPS"
                    } else {
                        "     ~  FPS"
                    });
                }
                line
            }
            Field::Detail => {
                use std::fmt::Write;
                let mut line = String::new();
                if v.engineering && !v.clean {
                    let _ = write!(
                        line,
                        "Steering {:+.2}   Throttle {:.0}%   Brake {:.0}%   Yaw {:.2} rad/s\nTyres {:?}\nSlip {:.2?}   Effect {}   Gain {}%   Accepted {}\nBackend {:?}   Alignment clipped: {} ticks\n{}",
                        s.input.steer,
                        s.input.gas * 100.,
                        s.input.brake * 100.,
                        car.rate,
                        car.contacts,
                        car.slip,
                        s.prev.kind,
                        s.prev.gain,
                        s.calls + s.worker.as_ref().map_or(0, |w| w.stats().uploads),
                        s.backend,
                        instruments.limited,
                        instruments.caption()
                    );
                }
                line
            }
        };
        if matches!(field, Field::Timing | Field::Delta | Field::Detail) {
            node.display = if value.is_empty() {
                Display::None
            } else {
                Display::Flex
            };
        }
        if text.0 != value {
            text.0 = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rev_gauge_defaults_to_analog_and_respects_saved_choices() {
        assert!(RevGauge::from_preference(None) == RevGauge::Analog);
        for gauge in [RevGauge::Digital, RevGauge::Analog] {
            assert!(RevGauge::from_preference(Some(gauge.label())) == gauge);
        }
    }

    #[test]
    fn needle_matches_dial_and_stops_at_the_end_marks() {
        assert_eq!(dial_angle(-100.), -131.);
        assert_eq!(dial_angle(0.), -131.);
        assert_eq!(dial_angle(4000.), 0.);
        assert_eq!(dial_angle(8000.), 131.);
        assert_eq!(dial_angle(9200.), 131.);
    }

    #[test]
    fn settling_on_grid_keeps_the_start_sector_until_the_car_moves() {
        let mut station = 0.;
        for distance in [-0.01, 0.004, -0.003, 0.05] {
            assert_eq!(
                Track::Circuit.segment(displayed_station(&mut station, distance)),
                "Start straight"
            );
        }
        assert_eq!(displayed_station(&mut station, 61.), 61.);
        assert_eq!(displayed_station(&mut station, 0.), 0.);
        assert_eq!(
            Track::Circuit.segment(displayed_station(&mut station, -2.)),
            "Braking zone"
        );
    }
}
