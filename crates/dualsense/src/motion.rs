//! Motion sensors: the gyro and accelerometer in every input report, turned
//! into degrees per second and g with the controller's own factory
//! calibration (feature report 0x05), the way Linux `hid-playstation` does.

/// Feature report with the motion calibration.
pub const FEATURE_CALIBRATION: u8 = 0x05;
/// Its length in bytes, report ID included.
pub const FEATURE_CALIBRATION_LEN: usize = 41;

/// Normalised units, as in the Linux driver: 1/1024 deg/s and 1/8192 g.
const GYRO_RES_PER_DEG_S: f32 = 1024.0;
const ACC_RES_PER_G: f32 = 8192.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Axis {
    bias: i32,
    numer: i32,
    denom: i32,
}

impl Axis {
    fn apply(&self, raw: i16) -> f32 {
        if self.denom == 0 {
            return 0.0;
        }
        (raw as i32 - self.bias) as f32 * self.numer as f32 / self.denom as f32
    }
}

/// Per-axis calibration for the three gyro and three accelerometer axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionCalibration {
    gyro: [Axis; 3],
    acc: [Axis; 3],
}

impl Default for MotionCalibration {
    /// Typical values, for when the calibration report can't be read:
    /// ±540 deg/s over about ±8800 counts, 1 g = 8192 counts.
    fn default() -> Self {
        let g = Axis { bias: 0, numer: 1080 * GYRO_RES_PER_DEG_S as i32, denom: 17600 };
        let a = Axis { bias: 0, numer: 2 * ACC_RES_PER_G as i32, denom: 2 * ACC_RES_PER_G as i32 };
        MotionCalibration { gyro: [g; 3], acc: [a; 3] }
    }
}

impl MotionCalibration {
    /// Parse feature report 0x05 (report ID included). Offsets and the
    /// formula follow `dualsense_get_calibration_data` in the Linux kernel:
    /// the gyro's sensitivity comes from the plus/minus readings at a known
    /// speed, the accelerometer's from its plus/minus 1 g readings.
    pub fn parse(buf: &[u8]) -> Option<MotionCalibration> {
        if buf.len() < FEATURE_CALIBRATION_LEN || buf[0] != FEATURE_CALIBRATION {
            return None;
        }
        let at = |i: usize| i16::from_le_bytes([buf[i], buf[i + 1]]) as i32;
        let gyro_bias = [at(1), at(3), at(5)];
        let plus = [at(7), at(11), at(15)];
        let minus = [at(9), at(13), at(17)];
        let speed_2x = at(19) + at(21);
        let mut gyro = [Axis { bias: 0, numer: 0, denom: 0 }; 3];
        for i in 0..3 {
            // The firmware already removes the gyro bias from the reports.
            gyro[i] = Axis {
                bias: 0,
                numer: speed_2x * GYRO_RES_PER_DEG_S as i32,
                denom: (plus[i] - gyro_bias[i]).abs() + (minus[i] - gyro_bias[i]).abs(),
            };
        }
        let acc_plus = [at(23), at(27), at(31)];
        let acc_minus = [at(25), at(29), at(33)];
        let mut acc = [Axis { bias: 0, numer: 0, denom: 0 }; 3];
        for i in 0..3 {
            let range_2g = acc_plus[i] - acc_minus[i];
            acc[i] = Axis {
                bias: acc_plus[i] - range_2g / 2,
                numer: 2 * ACC_RES_PER_G as i32,
                denom: range_2g,
            };
        }
        let sane = gyro.iter().all(|a| a.denom > 0 && a.numer > 0) && acc.iter().all(|a| a.denom > 0);
        sane.then_some(MotionCalibration { gyro, acc })
    }

    /// Gyro reading in degrees per second (pitch, yaw, roll axes as the
    /// controller reports them).
    pub fn gyro_dps(&self, raw: [i16; 3]) -> [f32; 3] {
        std::array::from_fn(|i| self.gyro[i].apply(raw[i]) / GYRO_RES_PER_DEG_S)
    }

    /// Accelerometer reading in g.
    pub fn accel_g(&self, raw: [i16; 3]) -> [f32; 3] {
        std::array::from_fn(|i| self.acc[i].apply(raw[i]) / ACC_RES_PER_G)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(vals: &[(usize, i16)]) -> Vec<u8> {
        let mut b = vec![0u8; FEATURE_CALIBRATION_LEN];
        b[0] = FEATURE_CALIBRATION;
        for &(i, v) in vals {
            b[i..i + 2].copy_from_slice(&v.to_le_bytes());
        }
        b
    }

    #[test]
    fn calibration_scales_like_the_kernel_driver() {
        // Gyro: ±8800 counts at ±540 deg/s; accel: ±8200 counts at ±1 g
        // with a +100 offset.
        let mut v = vec![(19, 540), (21, 540)];
        for (p, m) in [(7, 9), (11, 13), (15, 17)] {
            v.push((p, 8800));
            v.push((m, -8800));
        }
        for (p, m) in [(23, 25), (27, 29), (31, 33)] {
            v.push((p, 8300));
            v.push((m, -8100));
        }
        let c = MotionCalibration::parse(&report(&v)).unwrap();
        let dps = c.gyro_dps([8800, -4400, 0]);
        assert!((dps[0] - 540.0).abs() < 0.5 && (dps[1] + 270.0).abs() < 0.5 && dps[2] == 0.0, "{dps:?}");
        let g = c.accel_g([8300, 100, -8100]);
        assert!((g[0] - 1.0).abs() < 1e-3 && g[1].abs() < 1e-3 && (g[2] + 1.0).abs() < 1e-3, "{g:?}");
    }

    #[test]
    fn a_broken_report_is_refused() {
        assert!(MotionCalibration::parse(&report(&[])).is_none());
        assert!(MotionCalibration::parse(&[0x05, 1, 2]).is_none());
    }
}
