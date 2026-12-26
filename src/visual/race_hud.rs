use super::*;

use club::*;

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
    -135. + 270. * (rpm / 8000.).clamp(0., 1.) as f32
}

#[derive(Component)]
pub(super) enum Field {
    Rpm,
    Gear,
    Velocity,
    Clock,
    Session,
    Lap,
    Next,
    Shortcuts,
    Section,
    Timing,
    Delta,
    Detail,
    Status,
}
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
                        (3., CREAM.with_alpha(0.85)),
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

fn analog_cluster(c: &mut Commands, assets: &AssetServer, bold: &Handle<Font>) {
    c.spawn((
        Hud,
        RevGauge::Analog,
        ImageNode::new(assets.load("alpine/dial.png")),
        Node {
            position_type: PositionType::Absolute,
            right: px(45),
            bottom: px(43),
            width: px(376),
            height: px(336),
            ..default()
        },
    ))
    .with_children(|g| {
        // The vector dial has its pivot at (208, 166), with room on the left for the gear.
        g.spawn((
            Needle,
            ImageNode::new(assets.load("alpine/needle.png")),
            rect(106., 64., 204., 204.),
        ));
        g.spawn((
            Field::Velocity,
            rect(116., 176., 184., 96.),
            TextLayout::justify(Justify::Center),
            text(bold, "", 79., CREAM),
        ));
        g.spawn((
            Field::Gear,
            rect(10., 201., 100., 79.),
            TextLayout::justify(Justify::Center),
            text(bold, "", 65., PINE),
        ));
    });
}

fn digital_cluster(c: &mut Commands, font: &Handle<Font>, bold: &Handle<Font>) {
    c.spawn((
        Hud,
        RevGauge::Digital,
        Node {
            position_type: PositionType::Absolute,
            right: px(48),
            bottom: px(45),
            width: px(342),
            height: px(176),
            border_radius: BorderRadius::all(px(28)),
            ..default()
        },
        BackgroundColor(PINE),
    ))
    .with_children(|g| {
        shift_lights(g);
        g.spawn((
            Field::Velocity,
            rect(4., 39., 146., 100.),
            TextLayout::justify(Justify::Right),
            text(bold, "", 74., CREAM),
        ));
        g.spawn((
            Field::Rpm,
            rect(153., 60., 87., 26.),
            TextLayout::justify(Justify::Center),
            text(font, "", 18., CREAM),
        ));
        g.spawn((
            rect(153., 88., 87., 26.),
            TextLayout::justify(Justify::Center),
            text(bold, "KM/H", 16., GOLD),
        ));
        g.spawn((rounded(243., 48., 76., 76.), BackgroundColor(GOLD)));
        g.spawn((
            Field::Gear,
            rect(243., 51., 76., 70.),
            TextLayout::justify(Justify::Center),
            text(bold, "", 54., PINE),
        ));
        for (x, name) in [(22., "THR"), (183., "BRK")] {
            g.spawn((rect(x, 135., 40., 28.), text(font, name, 15., CREAM)));
        }
        pedals(g, 60., 221., 143., 95.);
    });
}

fn timing(c: &mut Commands, font: &Handle<Font>, bold: &Handle<Font>) {
    c.spawn((
        Hud,
        Node {
            position_type: PositionType::Absolute,
            left: px(48),
            top: px(48),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Start,
            row_gap: px(8),
            ..default()
        },
    ))
    .with_children(|clock| {
        clock
            .spawn((
                Node {
                    height: px(91),
                    min_width: px(356),
                    border_radius: BorderRadius::MAX,
                    align_items: AlignItems::Center,
                    padding: UiRect {
                        left: px(104),
                        right: px(32),
                        ..default()
                    },
                    ..default()
                },
                BackgroundColor(PINE),
            ))
            .with_children(|row| {
                row.spawn((
                    Node {
                        border: UiRect::all(px(2)),
                        ..rounded(6., 6., 79., 79.)
                    },
                    BorderColor::all(CREAM),
                ));
                row.spawn((rounded(11., 11., 69., 69.), BackgroundColor(GOLD)));
                row.spawn((
                    Field::Session,
                    rect(10., 16., 71., 24.),
                    TextLayout::justify(Justify::Center),
                    text(bold, "", 16., PINE),
                ));
                row.spawn((
                    Field::Lap,
                    rect(6., 34., 79., 43.),
                    TextLayout::justify(Justify::Center),
                    text(bold, "", 34., PINE),
                ));
                row.spawn((
                    Field::Clock,
                    TextLayout::no_wrap(),
                    text(bold, "", 52., CREAM),
                ));
            });
        clock
            .spawn(Node {
                column_gap: px(6),
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|times| {
                for (field, face, size) in [(Field::Timing, font, 21.), (Field::Delta, bold, 24.)] {
                    times.spawn((
                        field,
                        Node {
                            padding: UiRect::axes(px(18), px(6)),
                            border_radius: BorderRadius::MAX,
                            ..default()
                        },
                        TextLayout::no_wrap(),
                        BackgroundColor(PINE),
                        text(face, "", size, CREAM),
                    ));
                }
            });
    });
    c.spawn((
        Hud,
        Node {
            position_type: PositionType::Absolute,
            left: px(262),
            bottom: px(158),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Start,
            ..default()
        },
    ))
    .with_children(|area| {
        for (field, face, size, color) in [
            (Field::Section, bold, 23., CREAM),
            (Field::Next, font, 22., GOLD),
        ] {
            area.spawn((
                field,
                TextLayout::no_wrap(),
                text(face, "", size, color),
                TextShadow {
                    offset: Vec2::new(1.5, 2.),
                    color: PINE,
                },
            ));
        }
    });
}

pub(super) fn setup(
    mut c: Commands,
    assets: Res<AssetServer>,
    device: Res<bevy::render::renderer::RenderDevice>,
    mut materials: ResMut<Assets<super::performance::GraphMaterial>>,
) {
    let graphs = super::performance::Graphs::new(&device, &mut materials);
    let font = assets.load(LABEL);
    let bold = assets.load(DISPLAY);
    analog_cluster(&mut c, &assets, &bold);
    digital_cluster(&mut c, &font, &bold);
    timing(&mut c, &font, &bold);
    c.spawn((
        StatusPanel,
        Node {
            position_type: PositionType::Absolute,
            top: px(48),
            right: px(48),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::End,
            row_gap: px(8),
            ..default()
        },
    ))
    .with_children(|h| {
        h.spawn((
            Node {
                padding: UiRect::axes(px(13), px(7)),
                align_items: AlignItems::Center,
                column_gap: px(10),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(PINE.with_alpha(0.94)),
        ))
        .with_children(|status| {
            status.spawn((
                ImageNode::new(assets.load("alpine/wheel.png")),
                Node {
                    width: px(30),
                    height: px(30),
                    ..default()
                },
            ));
            status.spawn((Field::Status, text(&font, "", 21., CREAM)));
        });
        for (field, size, radius) in [(Field::Shortcuts, 20., 24.), (Field::Detail, 16., 12.)] {
            h.spawn((
                field,
                Node {
                    padding: UiRect::axes(px(20), px(9)),
                    border_radius: BorderRadius::all(px(radius)),
                    ..default()
                },
                BackgroundColor(PINE.with_alpha(0.94)),
                text(&font, "", size, CREAM),
            ));
        }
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
    mut fields: Query<(&Field, &mut Text, &mut TextColor, &mut Node), Without<Pedal>>,
    mut needle: Single<(&mut UiTransform, &mut Visibility), With<Needle>>,
    mut segments: Query<(&RevSegment, &mut Visibility), Without<Needle>>,
    mut pedals: Query<(&Pedal, &mut Node)>,
) {
    if v.title || v.garage || (v.clean && !s.armed) {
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
            Field::Session => if finished {
                "FINISH"
            } else if car.track.open_lane() {
                "RUN"
            } else {
                "LAP"
            }
            .into(),
            Field::Lap => {
                if car.track.open_lane() {
                    "01".into()
                } else {
                    format!("{:02}", station.div_euclid(LENGTH) as u64 + 1)
                }
            }
            Field::Next => {
                if finished {
                    "Enter or Esc to close".into()
                } else {
                    format!("›  {}", car.track.next_segment(station))
                }
            }
            Field::Section => {
                if finished {
                    format!("{:.0} m", car.metres)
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
                    current.to_uppercase()
                }
            }
            Field::Delta => {
                if let Some(delta) = instruments.delta(car) {
                    color.0 = if delta < 0. {
                        MINT
                    } else {
                        Color::srgb(1., 0.62, 0.49)
                    };
                    format!("{delta:+.2} s")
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
                let output = if s.armed {
                    "FFB ON  ·  F1"
                } else if s.backend == Backend::Trace {
                    "FFB OFF"
                } else {
                    "FFB OFF  ·  F1"
                };
                if s.replay.is_some() {
                    format!("REPLAY    /    {output}")
                } else if s.pilot {
                    format!("AUTOPILOT    /    {output}")
                } else {
                    output.to_owned()
                }
            }
            Field::Shortcuts => {
                if !v.clean && !finished && car.speed_kmh() < 1. && s.replay.is_none() {
                    let fps = if s.opts.performance_panel {
                        "Hide FPS"
                    } else {
                        "FPS"
                    };
                    format!("G   Garage      R   Recover      C   View      ~   {fps}")
                } else {
                    String::new()
                }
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
        if matches!(
            field,
            Field::Timing | Field::Delta | Field::Detail | Field::Shortcuts
        ) {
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
        assert_eq!(dial_angle(-100.), -135.);
        assert_eq!(dial_angle(0.), -135.);
        assert_eq!(dial_angle(4000.), 0.);
        assert_eq!(dial_angle(8000.), 135.);
        assert_eq!(dial_angle(9200.), 135.);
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
