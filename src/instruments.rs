//! Live instruments use simulation time and centreline position, independent of render rate.
use super::*;
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::collections::VecDeque;

#[derive(Default)]
struct LapClock {
    progress: TimingProgress,
    splits: Vec<f64>,
    best: Vec<f64>,
    start: f64,
}
impl LapClock {
    fn advance(&mut self, before: f64, after: f64, tick: u64) {
        if TimingProgress::skipped_gate(before, after) {
            self.progress.advance(before, after, true);
            self.splits.clear();
            self.start = tick as f64 * DT;
            return;
        }
        let Some((start, end)) = self.progress.advance(before, after, false) else {
            return;
        };
        for marker in start.floor() as i64 + 1..=end.floor() as i64 {
            let time = (tick as f64 - 1. + (marker as f64 - before) / (after - before)) * DT;
            if (marker as f64) <= self.progress.valid_from {
                if marker as f64 == self.progress.valid_from {
                    self.start = time;
                }
                continue;
            }
            self.splits.push(time - self.start);
            if marker % LENGTH as i64 == 0 {
                if self.best.is_empty() || self.splits.last() < self.best.last() {
                    self.best.clone_from(&self.splits);
                }
                self.splits.clear();
                self.start = time;
            }
        }
    }
    fn delta(&self, position: f64, tick: u64) -> Option<f64> {
        if position < self.progress.valid_from
            || (position / LENGTH).floor() < (self.progress.furthest / LENGTH).floor()
        {
            return None;
        }
        let local = position.rem_euclid(LENGTH);
        let marker = local.floor() as usize;
        let left = if marker == 0 {
            0.
        } else {
            *self.best.get(marker - 1)?
        };
        let right = self.best.get(marker)?;
        Some(tick as f64 * DT - self.start - (left + (right - left) * local.fract()))
    }
}

struct Sample {
    time: f64,
    metres: f64,
    values: [f64; 8],
}
#[derive(Resource, Default)]
pub(super) struct Instruments {
    clock: LapClock,
    samples: VecDeque<Sample>,
    pub(super) by_distance: bool,
    pub(super) channel: usize,
    pub(super) limited: u64,
}
const CHANNELS: [(&str, f64, f64); 8] = [
    ("Steering", -1., 1.),
    ("Throttle", 0., 1.),
    ("Brake", 0., 1.),
    ("Speed (km/h)", 0., 180.),
    ("Yaw (rad/s)", -3., 3.),
    ("Front left slip (rad)", -1., 1.),
    ("Requested level", -384., 384.),
    ("Effect gain (%)", 0., 100.),
];
impl Instruments {
    pub(super) fn new(session: &Session) -> Self {
        let mut result = Self::default();
        if let Some((car, inputs)) = &session.ghost {
            let mut reference = car.clone();
            let mut clock = LapClock::default();
            let mut simulation = session.ghost_simulation.as_ref().map(|s| {
                physics::Simulator::with_geometry(car.track, s.config, s.geometry_version())
            });
            for input in inputs {
                let before = reference.s;
                if let Some(sim) = &mut simulation {
                    sim.tick(&mut reference, *input);
                } else {
                    reference.step(*input);
                }
                clock.advance(before, reference.s, reference.tick);
            }
            result.clock.best = clock.best;
        }
        result
    }
    pub(super) fn restart(&mut self) {
        self.clock.progress = Default::default();
        self.clock.start = 0.;
        self.clock.splits.clear();
        self.samples.clear();
        self.limited = 0;
    }
    pub(super) fn record(&mut self, s: &Session) {
        if s.recovered {
            self.clock.progress.advance(s.previous.s, s.car.s, true);
            self.clock.start = s.car.tick as f64 * DT;
            self.clock.splits.clear();
        } else {
            self.clock.advance(s.previous.s, s.car.s, s.car.tick);
        }
        if s.opts.scenario == Scenario::Lap
            && s.prev.kind == 1
            && s.prev.gain > 0
            && s.car.alignment_clipped
        {
            self.limited += 1;
        }
        if s.car.tick % 4 != 0 {
            return;
        }
        if self.samples.len() == 3600 {
            self.samples.pop_front();
        }
        self.samples.push_back(Sample {
            time: s.car.tick as f64 * DT,
            metres: s.car.metres,
            values: [
                s.input.steer,
                s.input.gas,
                s.input.brake,
                s.car.speed_kmh(),
                s.car.rate,
                s.car.slip[0],
                s.prev.level as f64,
                s.prev.gain as f64,
            ],
        });
    }
    pub(super) fn delta(&self, c: &Car) -> Option<f64> {
        self.clock.delta(c.s, c.tick)
    }
    pub(super) fn elapsed(&self, c: &Car) -> f64 {
        c.tick as f64 * DT - self.clock.start
    }
    pub(super) fn caption(&self) -> String {
        let (name, lo, hi) = CHANNELS[self.channel];
        format!(
            "{name}  [{lo} … {hi}]    {}    H channel   D axis",
            if self.by_distance {
                "last 100 m"
            } else {
                "last 10 s"
            }
        )
    }
}
const W: usize = 440;
const H: usize = 84;
#[derive(Component)]
pub(super) struct Graph;
pub(super) fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let img = Image::new_fill(
        Extent3d {
            width: W as u32,
            height: H as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[16, 30, 34, 245],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    commands.spawn((
        Graph,
        ImageNode::new(images.add(img)),
        Node {
            position_type: PositionType::Absolute,
            left: px(18),
            bottom: px(58),
            width: px(W as f32),
            height: px(H as f32),
            display: Display::None,
            ..default()
        },
    ));
}
pub(super) fn graph(
    i: Res<Instruments>,
    view: Res<super::visual::View>,
    mut nodes: Query<(&ImageNode, &mut Node), With<Graph>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Ok((img, mut node)) = nodes.single_mut() else {
        return;
    };
    node.display = if view.engineering && !view.garage {
        Display::Flex
    } else {
        Display::None
    };
    if node.display == Display::None || !(i.is_changed() || view.is_changed()) {
        return;
    }
    let Some(mut image) = images.get_mut(&img.image) else {
        return;
    };
    let Some(data) = image.data.as_mut() else {
        return;
    };
    for (n, p) in data.chunks_exact_mut(4).enumerate() {
        p.copy_from_slice(if n % W % 44 == 0 || n / W % 21 == 0 {
            &[50, 70, 72, 255]
        } else {
            &[16, 30, 34, 245]
        });
    }
    let Some(last) = i.samples.back() else { return };
    let axis = |v: &Sample| if i.by_distance { v.metres } else { v.time };
    let span = if i.by_distance { 100. } else { 10. };
    let start = axis(last) - span;
    let (_, lo, hi) = CHANNELS[i.channel];
    let mut previous = None;
    for s in i.samples.iter().rev().take_while(|s| axis(s) >= start) {
        let x = ((axis(s) - start) / span * (W - 1) as f64).round() as i32;
        let y = (((hi - s.values[i.channel]) / (hi - lo)).clamp(0., 1.) * (H - 1) as f64).round()
            as i32;
        let (a, b): (i32, i32) = previous.unwrap_or((x, y));
        let steps = (x - a).abs().max((y - b).abs()).max(1);
        for n in 0..=steps {
            let index =
                ((b + (y - b) * n / steps) as usize * W + (a + (x - a) * n / steps) as usize) * 4;
            data[index..index + 4].copy_from_slice(&[99, 235, 205, 255]);
        }
        previous = Some((x, y));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reverse_recrossing_does_not_duplicate_a_split_or_start_a_lap() {
        let mut clock = LapClock::default();
        for (tick, (before, after)) in [(0., -0.5), (-0.5, 1.2), (1.2, 0.8), (0.8, 2.)]
            .into_iter()
            .enumerate()
        {
            clock.advance(before, after, tick as u64 + 1);
        }
        assert_eq!(clock.start, 0.);
        assert_eq!(clock.splits.len(), 2);
        for n in 3..=480 {
            clock.advance((n - 1) as f64, n as f64, n + 2);
        }
        assert_eq!(clock.best.len(), 480);
        assert!(clock.delta(479.9, 484).is_none());
    }
    #[test]
    fn delta_compares_equal_positions_and_resets_at_finish() {
        let mut c = LapClock::default();
        for n in 1..=480 {
            c.advance((n - 1) as f64, n as f64, n);
        }
        assert_eq!(c.delta(480., 480), Some(0.));
        assert!((c.delta(481.5, 484).unwrap() - 2.5 * DT).abs() < 1e-10);
    }
}

/// Project the same centreline used by the tyres, including straight and legacy layouts.
#[derive(Resource)]
pub(super) struct CourseMap {
    origin: Vec2,
    scale: f32,
}
#[derive(Component)]
pub(super) struct MapPanel;
#[derive(Component)]
pub(super) struct MapDot;

const MAP_SIZE: u32 = 172;

pub(super) fn setup_map(
    mut c: Commands,
    session: NonSend<Session>,
    assets: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
) {
    const SIZE: u32 = MAP_SIZE;
    let track = session.car.track;
    let points: Vec<_> = (0..=960)
        .map(|i| {
            let [x, z] = point(track, i as f64 / 2.);
            Vec2::new(x as f32, -z as f32)
        })
        .collect();
    let min = points
        .iter()
        .copied()
        .fold(Vec2::splat(f32::INFINITY), Vec2::min);
    let max = points
        .iter()
        .copied()
        .fold(Vec2::splat(f32::NEG_INFINITY), Vec2::max);
    let scale = (SIZE - 16) as f32 / (max - min).max_element();
    let origin = Vec2::splat(SIZE as f32 / 2.) - (min + max) * 0.5 * scale;
    let mut image = Image::new_fill(
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    let data = image.data.as_mut().unwrap();
    // Dark outline keeps the route visible over snow, grass and bodywork.
    for (radius, color) in [(3, [19, 28, 30, 225]), (1, [232, 235, 222, 255])] {
        for p in &points {
            let centre = (origin + *p * scale).round().as_ivec2();
            for dy in -radius..=radius {
                for dx in -radius..=radius {
                    let x = centre.x.saturating_add(dx);
                    let y = centre.y.saturating_add(dy);
                    if dx * dx + dy * dy <= radius * radius
                        && (0..SIZE as i32).contains(&x)
                        && (0..SIZE as i32).contains(&y)
                    {
                        let i = 4 * (y as usize * SIZE as usize + x as usize);
                        data[i..i + 4].copy_from_slice(&color);
                    }
                }
            }
        }
    }
    // Paint timing marks after the road so they remain visible on narrow courses.
    for i in 0..points.len() {
        let station = i as f64 / 2.;
        if i != 0
            && (i == points.len() - 1 || track.segment(station) == track.segment(station - 0.5))
        {
            continue;
        }
        let centre = (origin + points[i] * scale).round().as_ivec2();
        for y in -3i32..=3 {
            for x in -3i32..=3 {
                if x * x + y * y > 9 {
                    continue;
                }
                let pixel = ((centre.y + y) as usize * SIZE as usize + (centre.x + x) as usize) * 4;
                data[pixel..pixel + 4].copy_from_slice(if i == 0 {
                    &[125, 179, 255, 255]
                } else {
                    &[158, 189, 207, 255]
                });
            }
        }
    }
    let course = match track {
        Track::Circuit => "ALPINE CIRCUIT",
        Track::Classic => "CLASSIC CIRCUIT",
        Track::ClubOval => "CLUB OVAL",
        Track::Original => "ORIGINAL CIRCUIT",
        Track::Handling => "HANDLING COURSE",
        Track::Proving => "PROVING STRAIGHT",
    };
    c.spawn((
        MapPanel,
        Text::new(course),
        TextFont {
            font: assets
                .load("alpine/BarlowSemiCondensed-SemiBold.ttf")
                .into(),
            font_size: FontSize::Px(14.),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            left: px(34),
            bottom: px(18),
            padding: UiRect::axes(px(8), px(2)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.035, 0.059, 0.10, 0.80)),
    ));
    c.spawn((
        MapPanel,
        ImageNode::new(images.add(image)),
        Node {
            position_type: PositionType::Absolute,
            left: px(24),
            bottom: px(44),
            width: px(SIZE),
            height: px(SIZE),
            ..default()
        },
    ));
    let mut arrow = Image::new_fill(
        Extent3d {
            width: 40,
            height: 40,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    for (i, pixel) in arrow.data.as_mut().unwrap().chunks_exact_mut(4).enumerate() {
        let x = (i % 40) as f32 - 19.5;
        let y = (i / 40) as f32;
        if x.abs() < (y - 2.) * 0.49 && y < 28. + x.abs() * 0.43 {
            pixel.copy_from_slice(if x.abs() < (y - 9.) * 0.49 && y < 24. + x.abs() * 0.43 {
                &[125, 179, 255, 255]
            } else {
                &[28, 30, 30, 255]
            });
        }
    }
    c.spawn((
        MapDot,
        GlobalZIndex(2),
        ImageNode::new(images.add(arrow)),
        Node {
            position_type: PositionType::Absolute,
            width: px(20),
            height: px(20),
            ..default()
        },
    ));
    c.insert_resource(CourseMap { origin, scale });
}
pub(super) fn update_map(
    map: Res<CourseMap>,
    s: NonSend<Session>,
    view: Res<super::visual::View>,
    mut markers: Query<
        (&mut Node, &mut UiTransform, Option<&MapDot>),
        Or<(With<MapPanel>, With<MapDot>)>,
    >,
) {
    let [x, z] = world(s.car.track, s.car.s, s.car.x);
    let pixel = map.origin + Vec2::new(x as f32, -z as f32) * map.scale;
    for (mut node, mut transform, dot) in &mut markers {
        node.display = if view.engineering || view.garage {
            Display::None
        } else {
            Display::Flex
        };
        if dot.is_some() {
            transform.rotation =
                Rot2::radians((direction(s.car.track, s.car.s) + s.car.yaw) as f32);
            node.left = px(24. + pixel.x - 10.);
            node.bottom = px(44. + MAP_SIZE as f32 - pixel.y - 10.);
        }
    }
}
