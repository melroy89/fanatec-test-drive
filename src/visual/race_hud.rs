use super::*;

const WHITE: Color = Color::srgb(0.98, 0.985, 0.99);
const MUTED: Color = Color::srgb(0.78, 0.82, 0.87);
const BACK: Color = Color::srgba(0.035, 0.055, 0.075, 0.85);
const INK: Color = Color::srgb(0.038, 0.066, 0.095);
const SIGNAL: Color = garage_menu::ACCENT;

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
pub(super) struct RevSegment(u8);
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

fn cluster(c: &mut Commands, art: &Handle<Image>, font: &Handle<Font>, bold: &Handle<Font>) {
    c.spawn((
        Hud,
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
        // Quarter-thousand RPM subdivisions align with the artwork's engraved scale.
        for i in 0..32 {
            g.spawn((
                RevSegment(i),
                rect(31. + i as f32 * 8.75, 22., 6.5, 15.),
                UiTransform::from_rotation(Rot2::degrees(14.)),
                BackgroundColor(MUTED),
            ));
        }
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
        for (x, throttle, color) in [
            (50., true, Color::srgb(0.32, 0.94, 0.67)),
            (210., false, Color::srgb(1., 0.28, 0.18)),
        ] {
            g.spawn((
                rect(x, 146., 97., 5.),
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
    cluster(&mut c, &art, &font, &bold);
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
    mut segments: Query<(&RevSegment, &mut BackgroundColor)>,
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
    let fraction = if car.track.open_lane() {
        (station / LENGTH).clamp(0., 1.)
    } else {
        station.rem_euclid(LENGTH) / LENGTH
    };
    progress.width = px(295. * fraction as f32);
    for (segment, mut bg) in &mut segments {
        let color = if rpm.is_some_and(|v| v > f64::from(segment.0) * 250.) {
            if segment.0 >= 24 {
                Color::srgb(1., 0.26, 0.16)
            } else if segment.0 >= 19 {
                Color::srgb(1.0, 0.73, 0.20)
            } else {
                WHITE
            }
        } else {
            Color::srgba(0.69, 0.75, 0.78, 0.24)
        };
        if bg.0 != color {
            bg.0 = color;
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
