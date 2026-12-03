//! The sole ISO vehicle (+X forward, +Y left, +Z up) / engine basis adapter.
use rapier3d_f64::na::{Isometry3, Matrix3, Point3, UnitQuaternion, Vector3};
pub type V = Vector3<f64>;
pub type Pose = Isometry3<f64>;
pub fn engine(v: V) -> V {
    V::new(-v.y, v.z, -v.x)
}
pub fn vehicle(v: V) -> V {
    V::new(-v.z, -v.x, v.y)
}
pub fn basis() -> Matrix3<f64> {
    Matrix3::from_columns(&[engine(V::x()), engine(V::y()), engine(V::z())])
}
pub fn rotation(r: Matrix3<f64>) -> Matrix3<f64> {
    basis() * r * basis().transpose()
}
pub fn world_direction(pose: &Pose, v: V) -> V {
    pose.rotation * engine(v)
}
pub fn world_point(pose: &Pose, v: V) -> Point3<f64> {
    pose * Point3::from(engine(v))
}
pub fn physical_steer(driver_right: f64) -> f64 {
    -driver_right.clamp(-1., 1.) * 0.48
}
pub fn contact_frame(forward: V, normal: V) -> (V, V) {
    let normal = normal.try_normalize(1e-10).unwrap_or_else(V::y);
    let tangent = |axis: V| axis - normal * axis.dot(&normal);
    let t = tangent(forward)
        .try_normalize(1e-10)
        .unwrap_or_else(|| tangent(if normal.x.abs() < 0.8 { V::x() } else { V::z() }).normalize());
    (t, normal.cross(&t))
}
pub fn body_rotation(roll: f64, pitch: f64, yaw: f64) -> UnitQuaternion<f64> {
    UnitQuaternion::from_matrix(&rotation(
        UnitQuaternion::from_euler_angles(roll, pitch, yaw)
            .to_rotation_matrix()
            .into_inner(),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn degenerate_contact_frames_have_finite_orthonormal_axes() {
        for normal in [V::x(), V::zeros()] {
            let (t, l) = contact_frame(V::x(), normal);
            assert!((t.norm() - 1.).abs() < 1e-12 && (l.norm() - 1.).abs() < 1e-12);
            assert!(t.dot(&l).abs() < 1e-12);
        }
    }
    #[test]
    fn exact_basis_and_roundtrips() {
        let c = basis();
        assert_eq!(c.transpose() * c, Matrix3::identity());
        assert_eq!(c * c.transpose(), Matrix3::identity());
        assert_eq!(c.try_inverse().unwrap(), c.transpose());
        assert_eq!(c.determinant(), 1.);
        for v in [
            V::zeros(),
            V::x(),
            V::y(),
            V::z(),
            V::new(-2., 3., -4.),
            V::new(0.125, -1.75, 3.625),
        ] {
            assert_eq!(vehicle(engine(v)), v);
            assert_eq!(engine(vehicle(v)), v);
        }
        let r = V::new(1.3, 0.8, 0.);
        let f = V::new(0., 100., 0.);
        assert_eq!(engine(r.cross(&f)), engine(r).cross(&engine(f)));
        assert_eq!(engine(r).cross(&engine(f)), V::new(0., 130., 0.));
    }
    #[test]
    fn points_signs_and_banked_contact() {
        let p = Pose::translation(3., 4., 5.);
        assert_eq!(
            world_point(&p, V::x()).coords,
            engine(V::x()) + p.translation.vector
        );
        assert_eq!(world_direction(&p, V::x()), engine(V::x()));
        for bank in [0_f64, 10_f64.to_radians()] {
            let n = body_rotation(bank, 0., 0.) * engine(V::z());
            let forward = body_rotation(0., 0., 0.2) * engine(V::x());
            let (t, l) = contact_frame(forward, n);
            assert!(t.dot(&n).abs() < 1e-14 && l.dot(&n).abs() < 1e-14);
            assert!((t.cross(&l) - n).norm() < 1e-14);
            assert!((-l * 100.).dot(&l) < 0.); // leftward slip restores right
            assert!(t.dot(&engine(V::y())) > 0.); // left steer
        }
        let left = engine(V::new(0., 0.8, 0.));
        let nose = engine(V::new(1.3, 0., 0.));
        assert!((body_rotation(0.1, 0., 0.) * left).y > 0.);
        assert!((body_rotation(0., 0.1, 0.) * nose).y < 0.);
        assert!(physical_steer(1.) < 0.);
        assert!(
            (body_rotation(0., 0., physical_steer(1.)) * engine(V::x())).dot(&engine(-V::y())) > 0.
        );
    }
}
