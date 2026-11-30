//! Controller orientation from its motion sensors: a Mahony filter fuses
//! the gyro (fast, smooth, but drifting) with gravity from the
//! accelerometer (slow, noisy, but drift-free) into a quaternion. Tilt
//! (pitch and roll) stays true; yaw has no absolute reference without a
//! compass, so it drifts slowly and the UI can re-centre it.
//!
//! The gyro's small zero offset is learned whenever the controller lies
//! still, so a controller resting on a table doesn't slowly spin.

/// Unit quaternion (w, x, y, z) in the controller's sensor axes.
pub type Quat = [f32; 4];

const DEG: f32 = std::f32::consts::PI / 180.0;

pub struct Orientation {
    q: Quat,
    /// Integral feedback (slow gyro bias correction), rad/s.
    integral: [f32; 3],
    /// Learned gyro zero offset, deg/s.
    bias: [f32; 3],
    still_for: f32,
    started: bool,
    kp: f32,
    ki: f32,
}

impl Default for Orientation {
    fn default() -> Self {
        Self::new()
    }
}

fn normalise(q: Quat) -> Quat {
    let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if n < 1e-9 {
        [1.0, 0.0, 0.0, 0.0]
    } else {
        [q[0] / n, q[1] / n, q[2] / n, q[3] / n]
    }
}

impl Orientation {
    pub fn new() -> Orientation {
        Orientation {
            q: [1.0, 0.0, 0.0, 0.0],
            integral: [0.0; 3],
            bias: [0.0; 3],
            still_for: 0.0,
            started: false,
            kp: 2.0,
            ki: 0.005,
        }
    }

    pub fn quat(&self) -> Quat {
        self.q
    }

    /// Feed one sample: gyro in deg/s, accelerometer in g, `dt` in seconds.
    pub fn update(&mut self, gyro_dps: [f32; 3], accel_g: [f32; 3], dt: f32) {
        let dt = dt.clamp(0.0, 0.05);
        let an = (accel_g[0] * accel_g[0] + accel_g[1] * accel_g[1] + accel_g[2] * accel_g[2]).sqrt();
        // Learn the gyro offset while the controller lies still.
        let raw_rate = (gyro_dps[0].powi(2) + gyro_dps[1].powi(2) + gyro_dps[2].powi(2)).sqrt();
        if raw_rate < 4.0 && (an - 1.0).abs() < 0.06 {
            self.still_for += dt;
            if self.still_for > 0.5 {
                let k = (dt / 2.0).min(1.0);
                for (b, g) in self.bias.iter_mut().zip(gyro_dps) {
                    *b += (g - *b) * k;
                }
            }
        } else {
            self.still_for = 0.0;
        }
        let mut g = [
            (gyro_dps[0] - self.bias[0]) * DEG,
            (gyro_dps[1] - self.bias[1]) * DEG,
            (gyro_dps[2] - self.bias[2]) * DEG,
        ];
        // Start level with gravity on the first good sample.
        if !self.started && an > 0.5 {
            self.q = from_gravity(accel_g);
            self.started = true;
        }
        // Gravity correction, trusted only near 1 g (not while shaking).
        if an > 0.5 && an < 1.5 {
            let a = [accel_g[0] / an, accel_g[1] / an, accel_g[2] / an];
            let v = self.up_in_body();
            // Error = measured x estimated "up".
            let e = [a[1] * v[2] - a[2] * v[1], a[2] * v[0] - a[0] * v[2], a[0] * v[1] - a[1] * v[0]];
            let trust = 1.0 - ((an - 1.0).abs() / 0.5).min(1.0);
            for i in 0..3 {
                self.integral[i] += self.ki * e[i] * dt * trust;
                g[i] += self.kp * e[i] * trust + self.integral[i];
            }
        }
        // Integrate q' = 0.5 q ⊗ (0, g).
        let [w, x, y, z] = self.q;
        let h = 0.5 * dt;
        self.q = normalise([
            w + h * (-x * g[0] - y * g[1] - z * g[2]),
            x + h * (w * g[0] + y * g[2] - z * g[1]),
            y + h * (w * g[1] - x * g[2] + z * g[0]),
            z + h * (w * g[2] + x * g[1] - y * g[0]),
        ]);
    }

    /// The world's "up" seen in the controller's axes (what the
    /// accelerometer reads at rest), estimated from q. World up is +Y.
    fn up_in_body(&self) -> [f32; 3] {
        // Rotate world (0, 1, 0) into the body frame: q* ⊗ v ⊗ q.
        let [w, x, y, z] = self.q;
        [2.0 * (x * y + w * z), w * w - x * x + y * y - z * z, 2.0 * (y * z - w * x)]
    }
}

/// A quaternion whose "up" matches the measured gravity (no yaw): the
/// rotation that takes the measured up `u` onto world up (0, 1, 0), built
/// as the shortest arc (1 + u·y, u × y).
fn from_gravity(a: [f32; 3]) -> Quat {
    let n = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-6);
    let (ux, uy, uz) = (a[0] / n, a[1] / n, a[2] / n);
    if uy < -0.9999 {
        // Upside down: half a turn about x.
        return [0.0, 1.0, 0.0, 0.0];
    }
    normalise([1.0 + uy, -uz, 0.0, ux])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(o: &mut Orientation, gyro: [f32; 3], accel: [f32; 3], secs: f32) {
        let dt = 0.004;
        for _ in 0..(secs / dt) as usize {
            o.update(gyro, accel, dt);
        }
    }

    fn close(a: [f32; 3], b: [f32; 3], tol: f32) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < tol)
    }

    #[test]
    fn starts_level_with_gravity() {
        for a in [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.6, 0.8, 0.0]] {
            let mut o = Orientation::new();
            o.update([0.0; 3], a, 0.004);
            assert!(close(o.up_in_body(), a, 0.02), "{a:?} -> {:?}", o.up_in_body());
        }
    }

    #[test]
    fn integrates_a_turn() {
        // 90 deg/s about the vertical axis for one second, then still.
        let mut o = Orientation::new();
        run(&mut o, [0.0, 0.0, 0.0], [0.0, 1.0, 0.0], 0.2);
        run(&mut o, [0.0, 90.0, 0.0], [0.0, 1.0, 0.0], 1.0);
        let [w, x, y, z] = o.quat();
        // Yaw angle from the quaternion.
        let yaw = 2.0 * y.atan2(w) / DEG;
        assert!((yaw.abs() - 90.0).abs() < 3.0 && x.abs() < 0.02 && z.abs() < 0.02, "{yaw} {:?}", o.quat());
    }

    #[test]
    fn tilt_follows_gravity_and_ignores_gyro_offset() {
        // Lying still with a 2 deg/s gyro offset: no spin builds up, and
        // tilt stays with gravity.
        let mut o = Orientation::new();
        run(&mut o, [2.0, -1.5, 1.0], [0.0, 1.0, 0.0], 20.0);
        assert!(close(o.up_in_body(), [0.0, 1.0, 0.0], 0.02));
        let q = o.quat();
        let spin = 2.0 * q[0].clamp(-1.0, 1.0).acos() / DEG;
        assert!(spin < 6.0, "spun {spin} deg in 20 s");
    }
}
