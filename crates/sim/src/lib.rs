pub mod geometry;
pub mod physics;
pub mod scenery;
pub mod transforms;
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;
pub const HZ: u32 = 120;
pub const DT: f64 = 1. / 120.;
pub const LENGTH: f64 = 480.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize, clap::ValueEnum)]
pub enum Track {
    #[default]
    #[serde(rename = "AlpineCircuit")]
    Circuit,
    // Preserve the serialized track and state hashes used by first-generation recordings.
    #[serde(rename = "Circuit")]
    Original,
    Proving,
    Handling,
    #[serde(rename = "Classic")]
    ClubOval,
    #[serde(rename = "ClassicRoadCircuit")]
    Classic,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Surface {
    Asphalt,
    Cobbles,
    Kerb,
    Ice,
    Grass,
    Air,
    Object,
}
pub fn section(s: f64) -> usize {
    (s.rem_euclid(LENGTH) / 60.) as usize
}
pub fn label(s: f64) -> &'static str {
    [
        "Start straight",
        "Sweeper",
        "Cobblestones",
        "Slalom",
        "Kerb lane",
        "Ice",
        "Split grip",
        "Braking zone",
    ][section(s)]
}
/// Open handling lane in metres. Integrate constant signed curvature on each arc.
fn handling_point(s: f64) -> [f64; 2] {
    let (mut x, mut z, mut heading) = (0., 0., 0_f64);
    let mut remaining = s;
    for (length, curvature) in [
        (42., 0.),
        (32. * TAU / 4., -1. / 32.),
        (34., 0.),
        (32. * TAU / 4., 1. / 32.),
        (66., 0.),
        (22. * TAU / 2., -1. / 22.),
    ] {
        let run = remaining.min(length);
        let end = heading + curvature * run;
        if curvature == 0. {
            x += run * heading.sin();
            z += run * heading.cos();
        } else {
            x += (heading.cos() - end.cos()) / curvature;
            z += (end.sin() - heading.sin()) / curvature;
        }
        if remaining <= length {
            return [x, z];
        }
        remaining -= length;
        heading = end;
    }
    [x + remaining * heading.sin(), z + remaining * heading.cos()]
}
// Two mirrored halves. Stations measure metres along both straights and arcs.
pub const CLASSIC_STRAIGHT: f64 = 80.;
const CLASSIC_RADIUS: f64 = 44.;
const CLASSIC_TURN: f64 = CLASSIC_RADIUS * std::f64::consts::FRAC_PI_2;
const CLASSIC_LINK: f64 = LENGTH / 2. - CLASSIC_STRAIGHT - 2. * CLASSIC_TURN;

fn oval_point(s: f64) -> [f64; 2] {
    let lap = s.rem_euclid(LENGTH);
    let at = lap % (LENGTH / 2.);
    let bend = at - CLASSIC_STRAIGHT;
    let [x, z] = if bend <= 0. {
        [0., at]
    } else if bend < CLASSIC_TURN {
        let (sin, cos) = (bend / CLASSIC_RADIUS).sin_cos();
        [
            CLASSIC_RADIUS * (1. - cos),
            CLASSIC_STRAIGHT + CLASSIC_RADIUS * sin,
        ]
    } else if bend < CLASSIC_TURN + CLASSIC_LINK {
        [
            CLASSIC_RADIUS + bend - CLASSIC_TURN,
            CLASSIC_STRAIGHT + CLASSIC_RADIUS,
        ]
    } else {
        let (sin, cos) = ((bend - CLASSIC_TURN - CLASSIC_LINK) / CLASSIC_RADIUS).sin_cos();
        [
            CLASSIC_RADIUS + CLASSIC_LINK + CLASSIC_RADIUS * sin,
            CLASSIC_STRAIGHT + CLASSIC_RADIUS * cos,
        ]
    };
    if lap < LENGTH / 2. {
        [x, z]
    } else {
        [2. * CLASSIC_RADIUS + CLASSIC_LINK - x, CLASSIC_STRAIGHT - z]
    }
}

fn oval_sections() -> [(f64, &'static str); 8] {
    let half = LENGTH / 2.;
    [
        (0., "Pit straight"),
        (CLASSIC_STRAIGHT, "Turn one"),
        (CLASSIC_STRAIGHT + CLASSIC_TURN, "North link"),
        (half - CLASSIC_TURN, "Turn two"),
        (half, "Back straight"),
        (half + CLASSIC_STRAIGHT, "Turn three"),
        (half + CLASSIC_STRAIGHT + CLASSIC_TURN, "South link"),
        (LENGTH - CLASSIC_TURN, "Final turn"),
    ]
}

impl Track {
    pub fn has_slalom(self) -> bool {
        !matches!(self, Self::Classic | Self::ClubOval | Self::Handling)
    }
    pub fn open_lane(self) -> bool {
        matches!(self, Self::Proving | Self::Handling)
    }
    fn handling_segments() -> [(f64, &'static str); 7] {
        let turn = 32. * TAU / 4.;
        [
            (0., "Approach"),
            (42., "Left arc / 32 m"),
            (42. + turn, "Crossover"),
            (76. + turn, "Right arc / 32 m"),
            (76. + 2. * turn, "Hairpin approach"),
            (142. + 2. * turn, "Hairpin / 22 m"),
            (142. + 2. * turn + 22. * TAU / 2., "Return straight"),
        ]
    }
    fn closed_sections(self) -> [(f64, &'static str); 8] {
        if self == Self::ClubOval {
            return oval_sections();
        }
        [
            (0., "Pit straight"),
            (40., "North sweeper"),
            (120., "Ridge esses"),
            (185., "Carousel"),
            (260., "Back run"),
            (304., "Valley left"),
            (354., "South double apex"),
            (435., "Home stretch"),
        ]
    }
    pub fn segment(self, s: f64) -> &'static str {
        if matches!(self, Track::Classic | Track::ClubOval) {
            self.closed_sections()
                .into_iter()
                .rev()
                .find(|(start, _)| s.rem_euclid(LENGTH) >= *start)
                .map_or("Pit straight", |(_, name)| name)
        } else if self == Track::Handling {
            Self::handling_segments()
                .into_iter()
                .rev()
                .find(|(start, _)| s >= *start)
                .map_or("Approach", |(_, name)| name)
        } else {
            label(s)
        }
    }
    pub fn next_segment(self, s: f64) -> &'static str {
        if matches!(self, Track::Classic | Track::ClubOval) {
            return self
                .closed_sections()
                .into_iter()
                .find(|(start, _)| *start > s.rem_euclid(LENGTH))
                .map_or("Pit straight", |(_, name)| name);
        }
        if self == Track::Handling {
            return Self::handling_segments()
                .into_iter()
                .find(|(start, _)| *start > s)
                .map_or("Finish", |(_, name)| name);
        }
        if self.open_lane() && s >= LENGTH - 60. {
            return "Finish";
        }
        label(s + 60.)
    }
}
// A closed Catmull–Rom centreline. The metric converts world travel to track parameter.
pub fn point(t: Track, s: f64) -> [f64; 2] {
    if t == Track::ClubOval {
        return oval_point(s);
    }
    if t == Track::Handling {
        return handling_point(s);
    }
    if t == Track::Proving {
        return [0., s];
    }
    let knots: &[[f64; 2]] = if t == Track::Classic {
        &[
            [0., 0.],
            [0., 115.],
            [0., 216.],
            [96., 286.],
            [202., 281.],
            [276., 218.],
            [343., 163.],
            [432., 163.],
            [504., 101.],
            [502., 7.],
            [432., -60.],
            [329., -79.],
            [238., -62.],
            [161., -118.],
            [101., -199.],
            [22., -211.],
            [-29., -142.],
            [0., -77.],
        ]
    } else if t == Track::Circuit {
        &[
            [0., 0.],
            [2., 46.],
            [26., 88.],
            [69., 97.],
            [105., 73.],
            [111., 40.],
            [103., 7.],
            [102., -27.],
            [81., -61.],
            [43., -70.],
            [12., -52.],
        ]
    } else {
        &[
            [0., 0.],
            [0., 60.],
            [25., 90.],
            [55., 82.],
            [64., 50.],
            [86., 30.],
            [70., -24.],
            [29., -48.],
            [0., -60.],
            [0., -28.],
        ]
    };
    let f = s.rem_euclid(LENGTH) * knots.len() as f64 / LENGTH;
    let i = f.floor() as usize;
    let u = f.fract();
    let n = knots.len();
    let sample = |j: usize| {
        let a = knots[(i + n - 1) % n][j];
        let b = knots[i % n][j];
        let c = knots[(i + 1) % n][j];
        let d = knots[(i + 2) % n][j];
        0.5 * ((2. * b)
            + (-a + c) * u
            + (2. * a - 5. * b + 4. * c - d) * u * u
            + (-a + 3. * b - 3. * c + d) * u * u * u)
    };
    [sample(0), sample(1)]
}
pub fn direction(t: Track, s: f64) -> f64 {
    let [x, z] = point(t, s - 0.01);
    let [u, v] = point(t, s + 0.01);
    (u - x).atan2(v - z)
}
pub fn world(t: Track, s: f64, x: f64) -> [f64; 2] {
    let [a, b] = point(t, s);
    let h = direction(t, s);
    [a + x * h.cos(), b - x * h.sin()]
}
fn wrap(a: f64) -> f64 {
    (a + std::f64::consts::PI).rem_euclid(TAU) - std::f64::consts::PI
}
pub fn surface(track: Track, s: f64, x: f64) -> Surface {
    if x.abs() > 5.5 {
        return Surface::Grass;
    }
    if matches!(track, Track::Classic | Track::ClubOval) {
        let ice = if track == Track::Classic {
            14.0..16.0
        } else {
            266.0..274.0
        };
        return if x < -2.7 && ice.contains(&s.rem_euclid(LENGTH)) {
            Surface::Ice
        } else {
            Surface::Asphalt
        };
    }
    if track == Track::Handling {
        return Surface::Asphalt;
    }
    match section(s) {
        2 => Surface::Cobbles,
        4 if x.abs() > 2.7 => Surface::Kerb,
        5 if track != Track::Circuit || (319.0..333.).contains(&s.rem_euclid(LENGTH)) => {
            Surface::Ice
        }
        6 if x > 0.
            && (track != Track::Circuit || (381.0..399.).contains(&s.rem_euclid(LENGTH))) =>
        {
            Surface::Ice
        }
        _ => Surface::Asphalt,
    }
}
impl Surface {
    fn grip(self) -> f64 {
        match self {
            Self::Ice => 0.17,
            Self::Cobbles => 0.73,
            Self::Grass => 0.48,
            _ => 1.,
        }
    }
}
fn zero(v: &f64) -> bool {
    *v == 0.
}
#[derive(Clone, Copy, Default, Serialize, Deserialize, Debug)]
pub struct Input {
    pub steer: f64,
    pub gas: f64,
    pub brake: f64,
    pub shift: i8,
    #[serde(default, skip_serializing_if = "zero")]
    pub clutch: f64,
    #[serde(default, skip_serializing_if = "zero")]
    pub handbrake: f64,
}
#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Effect {
    pub kind: u8,
    pub coeff: i16,
    pub level: i16,
    pub period: u16,
    pub gain: u8,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Car {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamics: Option<physics::VehicleState>,
    pub tick: u64,
    pub s: f64,
    pub x: f64,
    pub yaw: f64,
    pub rate: f64,
    pub speed: f64,
    pub lateral: f64,
    pub slip: [f64; 4],
    pub contacts: [Surface; 4],
    pub gear: u8,
    pub track: Track,
    pub manual: bool,
    pub metres: f64,
    #[serde(skip)]
    pub alignment_clipped: bool,
}
impl Car {
    /// Speedometer reading from signed longitudinal velocity.
    pub fn speed_kmh(&self) -> f64 {
        self.speed.abs() * 3.6
    }

    pub fn new(track: Track) -> Self {
        Self {
            dynamics: None,
            tick: 0,
            s: 0.,
            x: 0.,
            yaw: 0.,
            rate: 0.,
            speed: 0.,
            lateral: 0.,
            slip: [0.; 4],
            contacts: [Surface::Asphalt; 4],
            gear: 1,
            track,
            manual: false,
            metres: 0.,
            alignment_clipped: false,
        }
    }
    fn curve(&self, at: f64) -> f64 {
        wrap(direction(self.track, at + 0.5) - direction(self.track, at - 0.5)) / self.metric(at)
    }
    fn metric(&self, at: f64) -> f64 {
        let a = point(self.track, at - 0.5);
        let b = point(self.track, at + 0.5);
        (b[0] - a[0]).hypot(b[1] - a[1])
    }
    pub fn pilot(&self) -> Input {
        let target = match section(self.s) {
            _ if !self.track.has_slalom() => 0.,
            4 => 3.1,
            3 => 1.3 * (self.s * 0.12).sin(),
            _ => 0.,
        };
        let slow = if self.track == Track::Handling {
            (234.0..314.).contains(&self.s)
        } else if self.track == Track::Circuit {
            let at = self.s.rem_euclid(LENGTH);
            (312.0..334.).contains(&at) || (374.0..400.).contains(&at)
        } else {
            matches!(section(self.s), 5 | 6)
        };
        let curvature = self.curve(self.s);
        let v = if self.track == Track::Classic {
            // Target 5 m/s² lateral acceleration and brake before a tightening bend.
            let upcoming = self.curve(self.s + 6.);
            (5.0 / curvature.abs().max(upcoming.abs()).max(0.001))
                .sqrt()
                .clamp(12., 23.)
        } else if self.track == Track::ClubOval {
            14.
        } else if slow {
            7.
        } else {
            11.
        };
        Input {
            steer: ((curvature * 2.6).atan() / 0.48 + (target - self.x) * 0.13
                - self.yaw * 1.7
                - self.lateral * 0.03)
                .clamp(-1., 1.),
            gas: ((v - self.speed) * 0.5).clamp(0., 1.),
            brake: ((self.speed - v) * 0.25).clamp(0., 1.),
            shift: 0,
            ..Default::default()
        }
    }
    pub fn step(&mut self, i: Input) -> Effect {
        let steer = i.steer.clamp(-1., 1.) * 0.48;
        let mut fy = 0.;
        let mut fx = 0.;
        let mut moment = 0.;
        let mut front = 0.;
        for (n, (z, x)) in [(1.3, -0.8), (1.3, 0.8), (-1.3, -0.8), (-1.3, 0.8)]
            .into_iter()
            .enumerate()
        {
            let mat = surface(
                self.track,
                self.s + (z * self.yaw.cos() - x * self.yaw.sin()) / self.metric(self.s),
                self.x + x * self.yaw.cos() + z * self.yaw.sin(),
            );
            self.contacts[n] = mat;
            let angle = if n < 2 { steer } else { 0. };
            let slip = angle - (self.lateral + self.rate * z).atan2(self.speed.max(1.));
            self.slip[n] = slip;
            let load = 1_200. * 9.81 / 4.;
            let limit = load * mat.grip();
            let drive =
                ((1700. - 70. * self.gear as f64) * i.gas - 4200. * i.brake).clamp(-limit, limit);
            let side = (slip * 12_000.).clamp(
                -(limit * limit - drive * drive).max(0.).sqrt(),
                (limit * limit - drive * drive).max(0.).sqrt(),
            ) * self.speed.min(1.);
            fy += side;
            fx += drive;
            moment += z * side - x * drive;
            if n < 2 {
                front += side
            }
        }
        let curvature = self.curve(self.s);
        let metric = self.metric(self.s);
        self.speed = (self.speed
            + DT * (fx / 1200. - 0.09 * self.speed - 0.004 * self.speed.powi(2)))
        .clamp(0., 50.);
        self.rate += (moment / 1900. - self.rate * 1.8) * DT;
        self.lateral += (fy / 1200. - self.rate * self.speed - self.lateral * 1.4) * DT;
        let travel = (self.speed * self.yaw.cos() - self.lateral * self.yaw.sin()).max(0.) * DT;
        self.metres += travel;
        self.s += travel / metric;
        self.yaw = wrap(self.yaw + self.rate * DT - curvature * travel);
        self.x = (self.x + DT * (self.speed * self.yaw.sin() + self.lateral * self.yaw.cos()))
            .clamp(-16., 16.);
        if i.shift != 0 {
            self.manual = true
        }
        self.gear = if !self.manual {
            (1. + self.speed / 7.).min(6.) as u8
        } else {
            (self.gear as i8 + i.shift).clamp(1, 6) as u8
        };
        self.tick += 1;
        let kerbs = self
            .contacts
            .iter()
            .filter(|s| **s == Surface::Kerb)
            .count();
        let cobbles = self
            .contacts
            .iter()
            .filter(|s| **s == Surface::Cobbles)
            .count();
        let rough = kerbs + cobbles > 0;
        self.alignment_clipped = !rough && (front * 0.05).abs() > 384.;
        if rough {
            // Physical feature spacing sets passage frequency. Partial contact reduces amplitude.
            let (spacing, level) = if kerbs > 0 {
                (0.65, 160 + kerbs * 50)
            } else {
                (0.22, 60 + cobbles * 35)
            };
            Effect {
                kind: 4,
                coeff: 0,
                level: if self.speed > 0.2 { level as i16 } else { 0 },
                period: (1000. * spacing / self.speed.max(0.1)).clamp(20., 1000.) as u16,
                gain: 100,
            }
        } else {
            Effect {
                kind: 1,
                coeff: 0,
                level: (-front * 0.05).clamp(-384., 384.) as i16,
                period: 0,
                gain: 100,
            }
        }
    }
}
pub fn bench(tick: u64) -> Effect {
    let n = tick / 60;
    Effect {
        kind: [9, 10, 11, 8, 1, 3, 4, 5, 6, 7][(n / 6 % 10) as usize],
        coeff: 3277,
        level: 240,
        period: 75,
        gain: [0, 50, 50, 100, 50, 0][(n % 6) as usize],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handling_lane_has_clear_runoff_between_separate_sections() {
        for a in 0..=LENGTH as usize {
            let [x, z] = handling_point(a as f64);
            for b in a + 25..=LENGTH as usize {
                let [bx, bz] = handling_point(b as f64);
                assert!((x - bx).hypot(z - bz) > 16., "stations {a} and {b} overlap");
            }
        }
    }

    #[test]
    fn handling_lane_integrates_two_quarter_turns_and_a_hairpin() {
        let turn = 32. * TAU / 4.;
        let hairpin = 22. * TAU / 2.;
        for (s, expected) in [
            (42., [0., 42.]),
            (42. + turn, [-32., 74.]),
            (76. + turn, [-66., 74.]),
            (76. + 2. * turn, [-98., 106.]),
            (142. + 2. * turn, [-98., 172.]),
            (142. + 2. * turn + hairpin, [-142., 172.]),
            (152. + 2. * turn + hairpin, [-142., 162.]),
        ] {
            let [x, z] = point(Track::Handling, s);
            assert!((x - expected[0]).hypot(z - expected[1]) < 1e-8);
        }
    }

    #[test]
    fn alpine_ice_has_dry_approaches_and_recovery() {
        for offset in [0., LENGTH] {
            for at in [318., 334., 380., 400.] {
                assert_eq!(surface(Track::Circuit, offset + at, 1.), Surface::Asphalt);
            }
            assert_eq!(surface(Track::Circuit, offset + 325., -1.), Surface::Ice);
            assert_eq!(surface(Track::Circuit, offset + 390., 1.), Surface::Ice);
            assert_eq!(
                surface(Track::Circuit, offset + 390., -1.),
                Surface::Asphalt
            );
        }
    }
    #[test]
    fn club_oval_has_sweeping_turns_and_a_dry_driving_line() {
        let track = Track::ClubOval;
        let mut icy_edge_metres = 0.;
        for n in 0..960 {
            let at = (n as f64 + 0.5) * 0.5;
            let curvature = wrap(direction(track, at + 0.25) - direction(track, at - 0.25)) / 0.5;
            assert!(curvature.abs() <= 1. / 43.9, "tight turn at {at}");
            for x in [-2.7, 0., 2.7, 5.] {
                assert_eq!(surface(track, at, x), Surface::Asphalt);
            }
            if surface(track, at, -5.) == Surface::Ice {
                icy_edge_metres += 0.5;
                assert_eq!(track.segment(at), "Back straight");
                assert!(curvature.abs() < 1e-8);
            }
        }
        assert_eq!(icy_edge_metres, 8.);
    }

    #[test]
    fn classic_links_left_and_right_turns_on_a_dry_line() {
        let car = Car::new(Track::Classic);
        let mut turns = Vec::new();
        let mut length = 0.;
        for n in 0..4800 {
            let at = n as f64 / 10.;
            let curvature = car.curve(at);
            assert!(curvature.abs() < 1. / 24., "tight bend at {at}");
            if curvature.abs() > 1. / 125. && turns.last() != Some(&curvature.signum()) {
                turns.push(curvature.signum());
            }
            length += car.metric(at) * 0.1;
            for x in [-2., 0., 2.] {
                assert_eq!(surface(car.track, at, x), Surface::Asphalt);
            }
        }
        assert!(turns.len() >= 5);
        assert!((1700.0..1760.).contains(&length));
    }

    #[test]
    fn alpine_corners_have_room_for_both_road_edges() {
        for n in 0..4800 {
            let at = n as f64 / 10.;
            let a = point(Track::Circuit, at - 0.1);
            let b = point(Track::Circuit, at + 0.1);
            let distance = (b[0] - a[0]).hypot(b[1] - a[1]);
            let angle =
                wrap(direction(Track::Circuit, at + 0.1) - direction(Track::Circuit, at - 0.1))
                    .abs();
            assert!(angle < distance / 25., "tight bend at {at}");
        }
    }
    #[test]
    fn lap_exercises_all_surfaces_and_stays_on_course() {
        let mut car = Car::new(Track::Circuit);
        let mut visited = [false; 4];
        for _ in 0..18000 {
            let input = car.pilot();
            car.step(input);
            for c in car.contacts {
                match c {
                    Surface::Asphalt => visited[0] = true,
                    Surface::Cobbles => visited[1] = true,
                    Surface::Kerb => visited[2] = true,
                    Surface::Ice => visited[3] = true,
                    Surface::Grass | Surface::Air | Surface::Object => {}
                }
            }
            assert!(car.x.abs() < 5.5);
            if car.s >= LENGTH {
                break;
            }
        }
        assert!(car.s >= LENGTH && visited == [true; 4]);
    }
    #[test]
    fn texture_frequency_tracks_speed_and_surface() {
        let sample = |s, x, speed| {
            let mut car = Car::new(Track::Proving);
            car.s = s;
            car.x = x;
            car.speed = speed;
            car.step(Input::default())
        };
        let slow = sample(150., 0., 4.);
        let fast = sample(150., 0., 8.);
        let kerb = sample(265., 2.8, 8.);
        assert!((i32::from(slow.period) - 2 * i32::from(fast.period)).abs() <= 1);
        assert!(kerb.period > fast.period && kerb.level > fast.level);
        assert_eq!(sample(150., 0., 0.).level, 0);
    }
    #[test]
    fn ice_braking_and_one_sided_kerbs() {
        let mut dry = Car::new(Track::Proving);
        dry.speed = 10.;
        let mut ice = dry.clone();
        ice.s = 330.;
        let brake = Input {
            brake: 1.,
            ..Default::default()
        };
        for _ in 0..60 {
            dry.step(brake);
            ice.step(brake);
        }
        assert!(ice.speed > dry.speed + 1.);
        dry.s = 265.;
        dry.x = 2.8;
        dry.step(Input::default());
        assert_ne!(dry.contacts[0], dry.contacts[1]);
    }
}
