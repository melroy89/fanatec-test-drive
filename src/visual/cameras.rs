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
    heading: Option<Vec3>,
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
        rig.heading = None;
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
            lens.fov = (43.5 + 6. * speed).to_radians();
            // The camera damps yaw alone. Following position directly keeps
            // the bumper in frame through abrupt stops or a recovery.
            let previous = rig.heading.unwrap_or(flat);
            let behind = if previous.dot(flat) > 0.65 {
                previous
                    .lerp(flat, 1. - (-12. * time.delta_secs()).exp())
                    .normalize_or(flat)
            } else {
                flat
            };
            rig.heading = Some(behind);
            let eye = p - behind * (6.85 + speed * 0.38) + Vec3::Y * 2.03;
            Transform::from_translation(eye).looking_at(p + flat * 7. + Vec3::Y * 0.74, Vec3::Y)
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
