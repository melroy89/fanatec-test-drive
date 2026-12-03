use anyhow::{Context, Result, ensure};
use evdev::Device;
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
#[derive(Clone, Serialize, Deserialize)]
pub struct Calibration {
    pub axes: [u16; 3],
    pub low: [i32; 3],
    pub high: [i32; 3],
    pub center: i32,
    pub inverted: [bool; 3],
}
type Axes = Vec<(u16, i32, i32, i32)>;
#[derive(Default)]
pub struct Wizard {
    samples: Vec<Axes>,
}
impl Wizard {
    pub fn prompt(&self) -> &'static str {
        [
            "Centre the steering and release the pedals",
            "Turn fully right",
            "Turn fully left",
            "Centre the wheel and press only the throttle fully",
            "Release the throttle and press the brake to your preferred maximum pressure",
        ][4.min(self.samples.len())]
    }
    pub fn sample(&mut self, device: &Device) -> Result<Option<Calibration>> {
        self.samples.push(
            device
                .get_absinfo()?
                .map(|(c, a)| (c.0, a.value(), a.minimum(), a.maximum()))
                .collect(),
        );
        if self.samples.len() < 5 {
            return Ok(None);
        }
        let samples = std::mem::take(&mut self.samples);
        Calibration::from_samples(&samples).map(Some)
    }
}
impl Calibration {
    pub fn capture(d: &Device) -> Result<Self> {
        let mut wizard = Wizard::default();
        loop {
            print!("{} then press Enter. ", wizard.prompt());
            io::stdout().flush()?;
            ensure!(
                io::stdin().read_line(&mut String::new())? > 0,
                "calibration cancelled"
            );
            if let Some(cal) = wizard.sample(d)? {
                return Ok(cal);
            }
        }
    }
    fn from_samples(samples: &[Axes]) -> Result<Self> {
        let base = &samples[0];
        let mut cal = Self {
            axes: [0; 3],
            low: [0; 3],
            high: [0; 3],
            center: 0,
            inverted: [false; 3],
        };
        for (n, now) in [&samples[1], &samples[3], &samples[4]]
            .into_iter()
            .enumerate()
        {
            // A combined pedal channel responds to both captures. Prefer channels
            // that move independently, even if the driver uses less brake travel.
            let other_pedal = match n {
                1 => Some(&samples[4]),
                2 => Some(&samples[3]),
                _ => None,
            };
            let (a, b, score) = now
                .iter()
                .filter_map(|a| {
                    if cal.axes[..n].contains(&a.0) || a.3 <= a.2 {
                        return None;
                    }
                    let b = base.iter().find(|b| b.0 == a.0)?;
                    let movement = |value: i32| {
                        (f64::from(value) - f64::from(b.1)).abs()
                            / (f64::from(a.3) - f64::from(a.2))
                    };
                    let cross = match other_pedal {
                        Some(other) => movement(other.iter().find(|sample| sample.0 == a.0)?.1),
                        None => 0.,
                    };
                    Some((a, b, movement(a.1) - cross))
                })
                .max_by(|a, b| a.2.total_cmp(&b.2))
                .context("axis missing")?;
            ensure!(score > 0.2, "insufficient independent axis movement");
            cal.axes[n] = a.0;
            cal.inverted[n] = a.1 < b.1;
            if n == 0 {
                let left = &samples[2];
                let endpoint = left
                    .iter()
                    .find(|x| x.0 == a.0)
                    .context("steering axis missing")?
                    .1;
                cal.low[n] = a.1.min(endpoint);
                cal.high[n] = a.1.max(endpoint);
                cal.center = b.1
            } else {
                cal.low[n] = a.1.min(b.1);
                cal.high[n] = a.1.max(b.1)
            }
        }
        cal.validate()?;
        Ok(cal)
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.low.iter().zip(self.high).all(|(a, b)| *a < b)
                && self.low[0] < self.center
                && self.center < self.high[0],
            "invalid calibration range"
        );
        Ok(())
    }
    pub fn value(&self, n: usize, raw: i32) -> f64 {
        let low = f64::from(self.low[n]);
        let high = f64::from(self.high[n]);
        if high < low {
            return 0.;
        }
        let raw = f64::from(raw).clamp(low, high);
        if n == 0 {
            let center = f64::from(self.center);
            let delta = raw - center;
            let span = if delta < 0. {
                center - low
            } else {
                high - center
            };
            (delta / span.max(1.)).clamp(-1., 1.) * if self.inverted[n] { -1. } else { 1. }
        } else {
            let span = high - low;
            let v = (raw - low) / span.max(1.);
            if self.inverted[n] { 1. - v } else { v }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn axes(steer: i32, gas: i32, brake: i32) -> Axes {
        [(0, steer), (1, gas), (5, brake)]
            .map(|(code, value)| (code, value, 0, 1000))
            .to_vec()
    }
    #[test]
    fn wizard_maps_inverted_steering_and_independent_pedals() {
        let samples = [
            axes(480, 1000, 0),
            axes(50, 1000, 0),
            axes(990, 1000, 0),
            axes(480, 10, 0),
            axes(480, 1000, 980),
        ];
        let profile = Calibration::from_samples(&samples).unwrap();
        assert_eq!(profile.axes, [0, 1, 5]);
        assert_eq!(
            [
                profile.value(0, 990),
                profile.value(0, 480),
                profile.value(0, 50)
            ],
            [-1., 0., 1.]
        );
        assert_eq!([profile.value(1, 1000), profile.value(1, 10)], [0., 1.]);
        assert_eq!([profile.value(2, 0), profile.value(2, 980)], [0., 1.]);
    }

    #[test]
    fn separate_pedals_win_over_a_combined_channel() {
        let mut samples = [
            axes(500, 1000, 1000),
            axes(1000, 1000, 1000),
            axes(0, 1000, 1000),
            axes(500, 50, 1000),
            axes(500, 1000, 650),
        ];
        for (frame, combined) in samples.iter_mut().zip([500, 500, 500, 0, 1000]) {
            frame.push((7, combined, 0, 1000));
            frame.reverse();
        }
        let cal = Calibration::from_samples(&samples).unwrap();
        assert_eq!(cal.axes, [0, 1, 5]);
        assert_eq!(cal.value(2, 650), 1.);
    }

    #[test]
    fn wizard_rejects_an_unmoved_pedal() {
        let samples = [
            axes(500, 0, 0),
            axes(1000, 0, 0),
            axes(0, 0, 0),
            axes(500, 900, 0),
            axes(500, 0, 0),
        ];
        assert!(Calibration::from_samples(&samples).is_err());
    }
}

#[cfg(test)]
mod boundary_tests {
    use super::*;
    #[test]
    fn prompt_is_safe_after_the_last_sample_and_zero_spans_stay_finite() {
        let wizard = Wizard {
            samples: vec![vec![]; 8],
        };
        assert!(wizard.prompt().contains("brake"));
        let invalid = Calibration {
            axes: [0, 1, 2],
            low: [0; 3],
            high: [0; 3],
            center: 0,
            inverted: [false; 3],
        };
        assert!(invalid.validate().is_err());
        for n in 0..3 {
            assert!(invalid.value(n, 0).is_finite());
        }
        let extreme = Calibration {
            low: [i32::MIN; 3],
            high: [i32::MAX; 3],
            ..invalid
        };
        extreme.validate().unwrap();
        assert_eq!(extreme.value(0, i32::MIN), -1.);
        assert_eq!(extreme.value(0, i32::MAX), 1.);
        assert_eq!(extreme.value(1, i32::MAX), 1.);
    }
}
