//! Light profiles: how bright a lamp is in each direction from where it points. Real fittings throw light in a shape (a
//! pool under a downlight, a stripe up a wall), and makers publish that shape as an IES file (IESNA LM-63). A few common
//! ones are built in; any IES file can be read.

use serde::{Deserialize, Serialize};

/// How many angles a profile is kept at, from straight along the aim (0°) to straight back (180°).
pub const STEPS: usize = 32;

/// A light's shape.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    /// a soft pool under it, as from a recessed ceiling light
    Downlight,
    /// a tight, bright circle
    Spot,
    /// most of it thrown out to the side, up or down a wall beside it
    WallWash,
    /// read from an IES file: how bright, 0..1, at each of `STEPS` angles
    Measured([f32; STEPS]),
}

impl Profile {
    pub const BUILT_IN: [Profile; 3] = [Profile::Downlight, Profile::Spot, Profile::WallWash];

    pub fn name(&self) -> &'static str {
        match self {
            Profile::Downlight => "Downlight",
            Profile::Spot => "Narrow spot",
            Profile::WallWash => "Wall wash",
            Profile::Measured(_) => "From an IES file",
        }
    }

    /// How bright, 0..1, at each of `STEPS` angles from the aim.
    pub fn curve(&self) -> [f32; STEPS] {
        let at = |f: &dyn Fn(f32) -> f32| std::array::from_fn(|i| f(i as f32 * 180.0 / (STEPS - 1) as f32));
        let edge = |a: f32, full: f32, none: f32| 1.0 - ((a - full) / (none - full)).clamp(0.0, 1.0);
        match self {
            Profile::Downlight => at(&|a| a.to_radians().cos().max(0.0).powf(1.5) * edge(a, 45.0, 62.0)),
            Profile::Spot => at(&|a| edge(a, 9.0, 18.0)),
            // a ring: brightest well out to the side, little straight down
            Profile::WallWash => at(&|a| (0.3 + 0.7 * (-((a - 52.0) / 16.0).powi(2)).exp()) * edge(a, 70.0, 82.0)),
            Profile::Measured(c) => *c,
        }
    }

    /// What it gives all round, as a part of what a bulb as bright in every direction would.
    pub fn spread(&self) -> f32 {
        let c = self.curve();
        let step = std::f32::consts::PI / (STEPS - 1) as f32;
        // (half of the sphere's 4π is 2π ∫ sin θ dθ over the half there is)
        let all: f32 = c.iter().enumerate().map(|(i, v)| v * (i as f32 * step).sin() * step).sum();
        (all * 0.5).max(1e-4)
    }
}

/// An IES file's shape, as brightness at each angle from straight down the fitting's aim, averaged round it.
pub fn read_ies(text: &str) -> Result<Profile, String> {
    let bad = || "that isn't an IES light profile (LM-63) RenderCraft can read".to_string();
    let after = text.lines().skip_while(|l| !l.trim_start().starts_with("TILT=")).collect::<Vec<_>>();
    let tilt = after.first().ok_or_else(bad)?;
    let mut rest = after[1..].join(" ");
    if !tilt.trim().eq_ignore_ascii_case("TILT=NONE") {
        if tilt.trim().eq_ignore_ascii_case("TILT=INCLUDE") {
            // the lamp's tilt table comes first: its geometry, a count, then that many angles and as many factors
            let n: Vec<&str> = rest.split_whitespace().collect();
            let count: usize = n.get(1).and_then(|s| s.parse::<f32>().ok()).filter(|c| (0.0..=10_000.0).contains(c)).ok_or_else(bad)? as usize;
            rest = n.get(2 + 2 * count..).ok_or_else(bad)?.join(" ");
        } else {
            return Err("this IES file keeps its tilt in another file, which RenderCraft doesn't read".into());
        }
    }
    let n: Vec<f32> = rest.split_whitespace().map(|s| s.parse::<f32>()).collect::<Result<_, _>>().map_err(|_| bad())?;
    let (vertical, horizontal) = (*n.get(3).ok_or_else(bad)? as usize, *n.get(4).ok_or_else(bad)? as usize);
    let kind = *n.get(5).ok_or_else(bad)? as u32;
    // (a real one has a few hundred angles at most; this keeps the sums below from going round)
    ensure_small(vertical, horizontal).ok_or_else(bad)?;
    if kind != 1 {
        return Err("only IES files measured round a lamp's aim (type C, the usual one) can be read".into());
    }
    let first = 13;
    let angles = n.get(first..first + vertical).ok_or_else(bad)?;
    let values = n.get(first + vertical + horizontal..first + vertical + horizontal + vertical * horizontal).ok_or_else(bad)?;
    if vertical < 2 || horizontal < 1 || angles.windows(2).any(|w| w[1] <= w[0]) {
        return Err(bad());
    }
    // averaged round the aim, at each angle from it (0° is straight down the aim in type C)
    let mean: Vec<f32> = (0..vertical).map(|v| (0..horizontal).map(|h| values[h * vertical + v]).sum::<f32>() / horizontal as f32).collect();
    let at = |deg: f32| -> f32 {
        if deg < angles[0] || deg > angles[vertical - 1] {
            return 0.0;
        }
        let i = angles.windows(2).position(|w| deg <= w[1]).unwrap_or(vertical - 2);
        let t = (deg - angles[i]) / (angles[i + 1] - angles[i]);
        mean[i] + (mean[i + 1] - mean[i]) * t
    };
    let curve: [f32; STEPS] = std::array::from_fn(|i| at(i as f32 * 180.0 / (STEPS - 1) as f32).max(0.0));
    let top = curve.iter().copied().fold(0.0, f32::max);
    if top <= 0.0 || !top.is_finite() {
        return Err("that IES file gives no light".into());
    }
    Ok(Profile::Measured(curve.map(|c| c / top)))
}

fn ensure_small(vertical: usize, horizontal: usize) -> Option<()> {
    (vertical <= 10_000 && horizontal <= 10_000).then_some(())
}

/// Could a person have meant it? (A saved setup can be damaged or changed by hand.)
pub fn sane(p: &Profile) -> bool {
    p.curve().iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOWN: &str = "IESNA:LM-63-2002\n[TEST] made up\n[MANUFAC] nobody\nTILT=NONE\n1 1000 1 5 1 1 2 0.1 0.1 0\n1 1 10\n0 22.5 45 67.5 90\n0\n1000 800 400 50 0\n";

    #[test]
    fn an_ies_file_is_read_as_its_shape() {
        let Profile::Measured(c) = read_ies(DOWN).unwrap() else { panic!() };
        assert!((c[0] - 1.0).abs() < 1e-6, "brightest straight down");
        assert!(c[4] < c[0] && c[8] < c[4] && c[15] < 0.05 && c[20] == 0.0, "{c:?}");
    }

    #[test]
    fn what_isnt_an_ies_file_says_so() {
        assert!(read_ies("hello").is_err());
        assert!(read_ies("TILT=NONE\n1 1000 1 5 1 2 2 0.1 0.1 0\n1 1 10\n0 1 2 3 4\n0\n1 1 1 1 1\n").unwrap_err().contains("type C"));
        assert!(read_ies("TILT=NONE\n1 1000 1 2 1 1 2 0.1 0.1 0\n1 1 10\n0 90\n0\n0 0\n").unwrap_err().contains("no light"));
    }

    #[test]
    fn the_built_in_shapes_are_what_they_say() {
        let d = Profile::Downlight.curve();
        assert!(d[0] == 1.0 && d[16] == 0.0);
        let s = Profile::Spot.curve();
        assert!(s[1] > 0.9 && s[4] == 0.0);
        let w = Profile::WallWash.curve();
        assert!(w[9] > w[0] * 2.0, "a wall washer throws to the side");
        // a narrow one spreads less of the light than a broad one
        assert!(Profile::Spot.spread() < Profile::Downlight.spread() && Profile::Downlight.spread() < 1.0);
    }
}
