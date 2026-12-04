use super::*;

const WHITE: Color = Color::srgb(0.96, 0.97, 0.98);
const MUTED: Color = Color::srgb(0.77, 0.80, 0.83);
const BACK: Color = Color::srgba(0.035, 0.059, 0.10, 0.85);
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
}
#[derive(Component)]
pub(super) struct Needle;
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

pub(super) fn setup(
    mut c: Commands,
    assets: Res<AssetServer>,
    device: Res<bevy::render::renderer::RenderDevice>,
    mut materials: ResMut<Assets<super::performance::GraphMaterial>>,
) {
    let graphs = super::performance::Graphs::new(&device, &mut materials);
    let font = assets.load("alpine/BarlowSemiCondensed-SemiBold.ttf");
    c.spawn((
        Speed,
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
        let mut disk = rect(0., 0., 216., 216.);
        disk.border_radius = BorderRadius::MAX;
        g.spawn((disk, BackgroundColor(BACK)));
        // Zero through eight thousand RPM sweep clockwise from the lower left.
        for i in 0..=32 {
            let angle = -131. + i as f32 * 262. / 32.;
            let a = angle.to_radians();
            // The outer sweep remains readable in peripheral vision during a shift.
            let outer = 104.;
            g.spawn((
                RevSegment(i),
                rect(101. + outer * a.sin(), 106. - outer * a.cos(), 14., 4.),
                UiTransform::from_rotation(Rot2::degrees(angle)),
                BackgroundColor(MUTED),
            ));
            let major = i % 4 == 0;
            let length = if major { 13. } else { 6. };
            let r = 99. - length / 2.;
            g.spawn((
                rect(
                    107. + r * a.sin(),
                    108. - r * a.cos() - length / 2.,
                    2.,
                    length,
                ),
                UiTransform::from_rotation(Rot2::degrees(angle)),
                BackgroundColor(if i >= 28 {
                    Color::srgb(1., 0.27, 0.18)
                } else {
                    MUTED
                }),
            ));
            if major {
                g.spawn((
                    rect(96. + 78. * a.sin(), 99. - 78. * a.cos(), 24., 20.),
                    TextLayout::justify(Justify::Center),
                    label(&font, &(i / 4).to_string(), 13., MUTED),
                ));
            }
        }
        g.spawn((Needle, rect(0., 0., 216., 216.)))
            .with_children(|n| {
                n.spawn((rect(105., 7., 6., 22.), BackgroundColor(SIGNAL)));
            });
        for (field, top, size) in [(Field::Gear, 34., 62.), (Field::Velocity, 113., 39.)] {
            g.spawn((
                field,
                rect(0., top, 216., size + 14.),
                TextLayout::justify(Justify::Center),
                label(&font, "", size, WHITE),
            ));
        }
        g.spawn((
            Field::Rpm,
            rect(0., 187., 216., 20.),
            TextLayout::justify(Justify::Center),
            label(&font, "", 13., SIGNAL),
        ));
        for (index, (throttle, name, color)) in [
            (true, "THR", Color::srgb(0.31, 0.87, 0.52)),
            (false, "BRK", Color::srgb(1., 0.35, 0.25)),
        ]
        .into_iter()
        .enumerate()
        {
            let x = -100.;
            let y = 140. + 24. * index as f32;
            g.spawn((rect(x, y, 90., 21.), BackgroundColor(BACK)))
                .with_children(|row| {
                    row.spawn((rect(5., 1., 27., 18.), label(&font, name, 12., MUTED)));
                    row.spawn((
                        rect(34., 7., 50., 6.),
                        BackgroundColor(Color::srgb(0.26, 0.28, 0.29)),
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
                });
        }
        for (name, top) in [("GEAR", 99.), ("KM/H", 160.)] {
            g.spawn((
                rect(0., top, 216., 20.),
                TextLayout::justify(Justify::Center),
                label(&font, name, 13., MUTED),
            ));
        }
    });
    c.spawn((
        Hud,
        Node {
            position_type: PositionType::Absolute,
            left: px(28),
            top: px(28),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Start,
            ..default()
        },
    ))
    .with_children(|h| {
        h.spawn((
            Node {
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(BACK),
        ))
        .with_children(|row| {
            row.spawn((
                Field::Session,
                Node {
                    padding: UiRect::axes(px(12), px(6)),
                    ..default()
                },
                BackgroundColor(SIGNAL),
                label(&font, "", 17., Color::BLACK),
            ));
            row.spawn((
                Field::Clock,
                Node {
                    width: px(130),
                    ..default()
                },
                TextLayout::justify(Justify::Center),
                label(&font, "", 26., WHITE),
            ));
        });
        h.spawn((
            Field::Section,
            TextLayout::no_wrap(),
            Node {
                min_width: px(230),
                padding: UiRect::axes(px(12), px(5)),
                ..default()
            },
            BackgroundColor(BACK),
            label(&font, "", 18., WHITE),
        ));
        for field in [Field::Timing, Field::Delta] {
            h.spawn((
                field,
                Node {
                    padding: UiRect::axes(px(10), px(3)),
                    ..default()
                },
                BackgroundColor(BACK),
                label(&font, "", 17., WHITE),
            ));
        }
    });
    c.spawn((
        Hud,
        Node {
            position_type: PositionType::Absolute,
            top: px(28),
            right: px(28),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::End,
            row_gap: px(8),
            ..default()
        },
    ))
    .with_children(|h| {
        h.spawn((
            Field::Detail,
            Node {
                padding: UiRect::axes(px(10), px(5)),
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
    mut fields: Query<(&Field, &mut Text, &mut TextColor, &mut Node), Without<Pedal>>,
    mut segments: Query<(&RevSegment, &mut BackgroundColor)>,
    mut pedals: Query<(&Pedal, &mut Node)>,
    mut needle: Single<(&mut UiTransform, &mut Visibility), With<Needle>>,
) {
    if v.garage {
        return;
    }
    let car = &s.car;
    let station = displayed_station(&mut last_station, car.s);
    let rpm = car
        .dynamics
        .as_ref()
        .map(|d| d.engine_omega * 60. / std::f64::consts::TAU);
    let (rotation, visible) = &mut *needle;
    if let Some(value) = rpm {
        rotation.rotation = Rot2::degrees(-131. + 262. * (value / 8000.).clamp(0., 1.) as f32);
        **visible = Visibility::Inherited;
    } else {
        **visible = Visibility::Hidden;
    }
    for (segment, mut bg) in &mut segments {
        let color = if rpm.is_some_and(|v| v > 0. && v >= f64::from(segment.0) * 250.) {
            if segment.0 >= 24 {
                Color::srgb(1., 0.26, 0.16)
            } else if segment.0 >= 19 {
                Color::srgb(1.0, 0.73, 0.20)
            } else {
                WHITE
            }
        } else {
            Color::srgba(0.65, 0.68, 0.70, 0.24)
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
            Field::Gear => car.gear.to_string(),
            Field::Velocity => format!("{:.0}", car.speed_kmh()),
            Field::Clock => {
                let tenths = (if finished {
                    car.tick as f64 * DT
                } else {
                    instruments.elapsed(car)
                } * 10.)
                    .floor() as u64;
                format!(
                    "{:02}:{:02}.{}",
                    tenths / 600,
                    tenths / 10 % 60,
                    tenths % 10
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
                        (Track::Circuit, 5 | 6) => "Dry asphalt",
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
            Field::Detail => {
                use std::fmt::Write;
                let mode = if s.replay.is_some() {
                    "Replay"
                } else if s.pilot {
                    "Autopilot"
                } else {
                    "Drive"
                };
                let output = if s.armed {
                    "FFB on · F1"
                } else if s.opts.backend == Backend::Trace {
                    "FFB off"
                } else {
                    "FFB off · F1"
                };
                let mut line = format!("{mode}    {output}");
                if car.speed_kmh().abs() < 1. && s.replay.is_none() {
                    line.push_str("    R Recover    G Garage");
                }
                line.push_str(if s.opts.performance_panel {
                    "    ~ Hide FPS"
                } else {
                    "    ~ Show FPS"
                });
                if v.engineering {
                    let _ = write!(
                        line,
                        "\nSteering {:+.2}   Throttle {:.0}%   Brake {:.0}%   Yaw {:.2} rad/s\nTyres {:?}\nSlip {:.2?}   Effect {}   Gain {}%   Accepted {}\nBackend {:?}   Alignment clipped: {} ticks\n{}",
                        s.input.steer,
                        s.input.gas * 100.,
                        s.input.brake * 100.,
                        car.rate,
                        car.contacts,
                        car.slip,
                        s.prev.kind,
                        s.prev.gain,
                        s.calls + s.worker.as_ref().map_or(0, |w| w.stats().uploads),
                        s.opts.backend,
                        instruments.limited,
                        instruments.caption()
                    );
                }
                line
            }
        };
        if matches!(field, Field::Timing | Field::Delta) {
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
