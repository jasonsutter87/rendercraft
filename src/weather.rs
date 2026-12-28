//! The sky's mood: how much cloud is in it, and how overcast the whole dome is. Two numbers, with a few named skies that set
//! them, so a person can pick "Overcast" without thinking in sliders. It changes both what's seen and the light in the scene,
//! since the tracer reads the sky for its ambient light.

use serde::{Deserialize, Serialize};

/// A sky to pick from: how cloudy, and how grey (overcast).
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Weather {
    /// cloud in the sky, 0 (none) to 1 (covered)
    pub clouds: f32,
    /// overcast, 0 (clear) to 1 (a flat grey dome)
    pub grey: f32,
    /// how much of the usual haze over a distance is gone: 0 (as usual) to 1 (none, however far one looks)
    pub clear: f32,
}

/// The named skies, in order from clearest to greyest.
pub const SKIES: [(&str, Weather); 4] = [
    ("Clear", Weather { clouds: 0.0, grey: 0.0, clear: 0.0 }),
    ("A few clouds", Weather { clouds: 0.35, grey: 0.05, clear: 0.0 }),
    ("Cloudy", Weather { clouds: 0.7, grey: 0.3, clear: 0.0 }),
    ("Overcast", Weather { clouds: 1.0, grey: 0.85, clear: 0.0 }),
];

impl Weather {
    /// The named sky this is closest to (for showing which button is on).
    pub fn nearest(&self) -> usize {
        (0..SKIES.len()).min_by(|&a, &b| self.distance(&SKIES[a].1).total_cmp(&self.distance(&SKIES[b].1))).unwrap_or(0)
    }

    /// How far one sees through the air (metres; 0: for ever), if it's usually this far.
    pub fn sees(&self, usual: f32) -> f32 {
        if self.clear < 1.0 { usual / (1.0 - self.clear) } else { 0.0 }
    }

    fn distance(&self, to: &Weather) -> f32 {
        (self.clouds - to.clouds).abs() + (self.grey - to.grey).abs()
    }

    /// Could a person have meant it? A file can be damaged or changed by hand.
    pub fn sane(&self) -> bool {
        [self.clouds, self.grey, self.clear].into_iter().all(|v| v.is_finite() && (0.0..=1.0).contains(&v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sky_knows_which_named_one_it_is() {
        assert_eq!(SKIES[Weather::default().nearest()].0, "Clear");
        assert_eq!(SKIES[Weather { clouds: 0.68, grey: 0.33, clear: 1.0 }.nearest()].0, "Cloudy");
        assert_eq!(SKIES[Weather { clouds: 0.98, grey: 0.8, ..Default::default() }.nearest()].0, "Overcast");
    }

    #[test]
    fn with_less_haze_one_sees_farther_and_with_none_for_ever() {
        let sees = |clear| Weather { clear, ..Default::default() }.sees(600.0);
        assert_eq!((sees(0.0), sees(0.5), sees(1.0)), (600.0, 1200.0, 0.0));
    }

    #[test]
    fn what_nobody_could_have_meant_is_not_sane() {
        assert!(Weather::default().sane() && SKIES[3].1.sane());
        assert!(!Weather { clouds: 2.0, ..Default::default() }.sane());
        assert!(!Weather { grey: f32::NAN, ..Default::default() }.sane());
        assert!(!Weather { clear: 1.5, ..Default::default() }.sane());
    }
}
