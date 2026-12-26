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
    node.display = if view.engineering && !view.garage && !view.clean {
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

mod map;
pub(crate) use map::{CourseMaps, CourseProgress, course_name, road_name, setup_map, update_map};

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
