//! All moving views follow the interpolated chassis, including during replays.
use super::{Session, Vehicle, View};
use bevy::{
    input::mouse::{AccumulatedMouseScroll, MouseScrollUnit},
    prelude::*,
    window::PrimaryWindow,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Chase,
    Bonnet,
    Cockpit,
    Trackside,
}

impl Mode {
    pub fn next(self) -> Self {
        match self {
            Self::Chase => Self::Bonnet,
            Self::Bonnet => Self::Cockpit,
            Self::Cockpit => Self::Trackside,
            Self::Trackside => Self::Chase,
        }
    }
}

struct Orbit {
    yaw: f32,
    pitch: f32,
    distance: f32,
    drag: Option<Vec2>,
}

impl Default for Orbit {
    fn default() -> Self {
        Self {
            yaw: 0.91,
            pitch: 0.131,
            distance: 9.18,
            drag: None,
        }
    }
}

impl Orbit {
    fn inspect(
        &mut self,
        win: &Window,
        mouse: &ButtonInput<MouseButton>,
        scroll: &AccumulatedMouseScroll,
    ) {
        let Some(cursor) = win.cursor_position() else {
            self.drag = None;
            return;
        };
        let over_car = cursor.x > win.width() * 0.45;
        if over_car && mouse.just_pressed(MouseButton::Right) {
            *self = Self::default();
        }
        if over_car && mouse.just_pressed(MouseButton::Left) {
            self.drag = Some(cursor);
        }
        if !mouse.pressed(MouseButton::Left) {
            self.drag = None;
        }
        if let Some(previous) = &mut self.drag {
            let delta = (cursor - *previous) / win.height().max(1.);
            *previous = cursor;
            self.yaw -= delta.x * 6.;
            self.pitch = (self.pitch + delta.y * 1.7).clamp(-0.02, 0.75);
        }
        if over_car {
            let lines = if scroll.unit == MouseScrollUnit::Pixel {
                scroll.delta.y / 52.
            } else {
                scroll.delta.y
            };
            self.distance = (self.distance - lines * 0.43).clamp(5.3, 10.4);
        }
    }

    fn pose(&self, centre: Vec3, forward: Vec3, aspect: f32, fov: f32) -> Transform {
        let radial = forward * self.yaw.cos() + forward.cross(Vec3::Y) * self.yaw.sin();
        let focus = centre + Vec3::Y * 0.59;
        let direction = radial * self.pitch.cos() + Vec3::Y * self.pitch.sin();
        let eye = focus + direction * self.distance;
        // Reserve the left-hand portion of the frame for the live garage controls.
        let offset = radial.cross(Vec3::Y) * (0.36 * aspect * (fov * 0.5).tan() * self.distance);
        Transform::from_translation(eye).looking_at(focus + offset, Vec3::Y)
    }
}

#[derive(Default)]
pub(super) struct Rig {
    orbit: Orbit,
    fixed: Option<Transform>,
    chase: Option<Chase>,
}

struct Chase {
    height: f32,
    heading: Vec3,
    aim: Vec3,
    speed: f32,
}

impl Chase {
    fn follow(&mut self, p: Vec3, flat: Vec3, speed: f32, dt: f32) -> Transform {
        // Keep horizontal position locked to the car. Filter suspension travel
        // equally at the eye and target so bumps cannot pitch the horizon.
        let blend = |rate: f32| 1. - (-rate * dt).exp();
        self.height += (p.y - self.height) * blend(8.);
        self.speed += (speed - self.speed) * blend(5.);
        // Let the view lead the boom slightly without passing raw yaw jitter
        // through to the look target. Turn through spins without snapping.
        let turn = |from: Vec3, rate: f32| {
            let angle = from.cross(flat).y.atan2(from.dot(flat));
            Quat::from_rotation_y(angle * blend(rate)) * from
        };
        self.heading = turn(self.heading, 12.).normalize_or(flat);
        self.aim = turn(self.aim, 22.).normalize_or(flat);
        let centre = Vec3::new(p.x, self.height, p.z);
        let eye = centre - self.heading * (6.85 + self.speed * 0.38) + Vec3::Y * 2.03;
        Transform::from_translation(eye)
            .looking_at(centre + self.aim * 7. + Vec3::Y * 0.74, Vec3::Y)
    }
}

pub(super) fn frame(
    session: NonSend<Session>,
    view: Res<View>,
    time: Res<Time<Real>>,
    mut rig: Local<Rig>,
    mouse: Res<ButtonInput<MouseButton>>,
    scroll: Res<AccumulatedMouseScroll>,
    window: Single<&Window, With<PrimaryWindow>>,
    chassis: Single<&Transform, (With<Vehicle>, Without<Camera3d>)>,
    camera: Single<(&mut Transform, &mut Projection), With<Camera3d>>,
) {
    let (mut pose, mut projection) = camera.into_inner();
    let Projection::Perspective(lens) = &mut *projection else {
        return;
    };
    let p = chassis.translation;
    let f = chassis.rotation * Vec3::Z;
    let flat = Vec3::new(f.x, 0., f.z).normalize_or(Vec3::Z);
    let speed = (session.car.speed.abs() as f32 / 46.).clamp(0., 1.);
    let speed = speed * speed * (3. - 2. * speed);
    if view.camera_mode != Mode::Trackside {
        rig.fixed = None;
    }
    if view.garage || session.recovered || view.camera_mode != Mode::Chase {
        rig.chase = None;
    }
    if view.garage {
        rig.orbit.inspect(&window, &mouse, &scroll);
        // Fit the car on narrower screens too.
        let aspect = (window.width() / window.height().max(1.)).clamp(0.65, 3.);
        lens.fov = 2. * (0.488 / aspect).atan();
        *pose = rig.orbit.pose(p, flat, aspect, lens.fov);
        return;
    }
    rig.orbit.drag = None;
    *pose = match view.camera_mode {
        Mode::Chase => {
            let chase = rig.chase.get_or_insert(Chase {
                height: p.y,
                heading: flat,
                aim: flat,
                speed,
            });
            let pose = chase.follow(p, flat, speed, time.delta_secs());
            lens.fov = (43.5 + 6. * chase.speed).to_radians();
            pose
        }
        Mode::Bonnet => {
            lens.fov = (49. + 4. * speed).to_radians();
            let eye = chassis.transform_point(Vec3::new(0., 1.129, 1.115));
            Transform::from_translation(eye).looking_to(f - Vec3::Y * 0.065, Vec3::Y)
        }
        Mode::Cockpit => {
            lens.fov = (56. + 2. * speed).to_radians();
            let up = chassis.rotation * Vec3::Y;
            let eye = chassis.transform_point(Vec3::new(0., 1.055, 0.31));
            Transform::from_translation(eye).looking_to(f - up * 0.067, up)
        }
        Mode::Trackside => {
            lens.fov = 45_f32.to_radians();
            *rig.fixed.get_or_insert_with(|| {
                Transform::from_translation(p - flat * 12. + Vec3::Y * 8.)
                    .looking_at(p + flat * 10., Vec3::Y)
            })
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chase_filters_bumps_and_yaw_without_lagging_behind_the_car() {
        for hz in [30, 60, 120] {
            let mut chase = Chase {
                height: 0.,
                heading: Vec3::Z,
                aim: Vec3::Z,
                speed: 0.,
            };
            let mut pose = Transform::default();
            for frame in 1..=hz / 10 {
                let p = Vec3::new(0., 0.1, 20. * frame as f32 / hz as f32);
                pose = chase.follow(p, Vec3::X, 1., 1. / hz as f32);
                if frame == 1 {
                    assert!(chase.height < 0.025 && chase.aim.z > 0.);
                }
            }
            assert!((pose.translation.y - 2.08507).abs() < 0.0001);
            let centre = pose.translation + chase.heading * (6.85 + chase.speed * 0.38);
            assert!((centre.z - 2.).abs() < 0.0001);
            assert!((chase.speed - 0.39347).abs() < 0.0001);
        }
    }
}
