//! Where on Earth a model stands, and so where the real sun is at a date and time (SketchCraft #841).
//!
//! A SketchCraft file can say where it is: latitude, longitude, and how far the model's +Y is turned from true north. Then the
//! sun is the real one for that place. A place can be set here too; it is kept on this computer, and the model's file is never
//! written to.

use crate::setup::usual;
use crate::sun;
use serde::{Deserialize, Serialize};

/// Where a model is, as SketchCraft keeps it (leaving out the height above the sea, which the sun doesn't need).
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Spot {
    pub lat: f64,
    pub lon: f64,
    /// degrees clockwise, seen from above, from the model's +Y to true north: 0 means +Y points north
    #[serde(default)]
    pub north: f64,
}

impl Spot {
    /// A place that could be on Earth.
    pub fn sane(&self) -> bool {
        check(self.lat, self.lon).is_ok() && self.north.is_finite() && (0.0..360.0).contains(&self.north)
    }

    /// As it's read: "-23.56, -46.66 · north 15°".
    pub fn said(&self) -> String {
        let north = if self.north.abs() < 0.05 { String::new() } else { format!(" · north {:.0}°", self.north) };
        format!("{:.2}, {:.2}{north}", self.lat, self.lon)
    }
}

impl From<&sketchcraft::model::Location> for Spot {
    fn from(l: &sketchcraft::model::Location) -> Spot {
        Spot { lat: l.lat, lon: l.lon, north: sketchcraft::geo::norm_north(l.north) }
    }
}

/// Latitude and longitude in degrees, or what is wrong with them.
pub fn check(lat: f64, lon: f64) -> Result<(), String> {
    if !lat.is_finite() || !(-90.0..=90.0).contains(&lat) {
        return Err("Latitude is how far north or south, from -90 (the South Pole) to 90 (the North Pole).".into());
    }
    if !lon.is_finite() || !(-180.0..=180.0).contains(&lon) {
        return Err("Longitude is how far east or west, from -180 to 180 (west is minus).".into());
    }
    Ok(())
}

/// One number of degrees, with its name for what to say if it isn't one.
fn degrees(text: &str, name: &str) -> Result<f64, String> {
    let t = text.trim().trim_end_matches(['°', ' ']);
    t.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| format!("The {name} should be a number of degrees, like -23.56 (not \"{}\").", text.trim()))
}

/// A pair like "-23.5614, -46.6559" (as a map gives it), when it is one.
pub fn pair(text: &str) -> Option<(&str, &str)> {
    let t = text.trim();
    let parts: Vec<&str> = if t.contains([',', ';']) { t.split([',', ';']).collect() } else { t.split_whitespace().collect() };
    match parts[..] {
        [a, b] if !a.trim().is_empty() && !b.trim().is_empty() => Some((a.trim(), b.trim())),
        _ => None,
    }
}

/// The latitude and longitude a person typed. Either box may hold a pasted pair; then both are in it.
pub fn parse(lat: &str, lon: &str) -> Result<(f64, f64), String> {
    let (lat, lon) = match (pair(lat), pair(lon)) {
        (Some(p), _) | (_, Some(p)) => p,
        _ => (lat, lon),
    };
    if lat.trim().is_empty() || lon.trim().is_empty() {
        return Err("Give a latitude and a longitude, like -23.5614, -46.6559.".into());
    }
    let (a, o) = (degrees(lat, "latitude")?, degrees(lon, "longitude")?);
    check(a, o)?;
    Ok((a, o))
}

/// A day, as the calendar says.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

fn leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

pub fn days_in(year: i32, month: u32) -> u32 {
    match month {
        2 if leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl Date {
    pub fn sane(&self) -> bool {
        (1900..=2100).contains(&self.year) && (1..=12).contains(&self.month) && (1..=days_in(self.year, self.month)).contains(&self.day)
    }

    /// "2026-06-21".
    pub fn parse(text: &str) -> Result<Date, String> {
        let wrong = || "The date is year-month-day, like 2026-06-21 (1900 to 2100).".to_string();
        let parts: Vec<&str> = text.trim().split('-').collect();
        let [y, m, d] = parts[..] else { return Err(wrong()) };
        let (Ok(year), Ok(month), Ok(day)) = (y.trim().parse(), m.trim().parse(), d.trim().parse()) else { return Err(wrong()) };
        let date = Date { year, month, day };
        if date.sane() { Ok(date) } else { Err(wrong()) }
    }

    /// Today, by this computer's clock.
    pub fn today() -> Date {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        Date::of_day((now + (local_offset() * 3600.0) as i64).div_euclid(86_400))
    }

    /// The day so many days after 1970-01-01 (Howard Hinnant's civil-from-days).
    fn of_day(days: i64) -> Date {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        Date { year: (yoe + era * 400 + i64::from(month <= 2)) as i32, month, day }
    }
}

impl std::fmt::Display for Date {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// "15:30" or "15", as a number of hours.
pub fn parse_time(text: &str) -> Result<f32, String> {
    let wrong = || "The time is hours:minutes, like 15:30.".to_string();
    let (h, m) = text.trim().split_once(':').unwrap_or((text.trim(), "0"));
    let (Ok(h), Ok(m)) = (h.trim().parse::<u32>(), m.trim().parse::<u32>()) else { return Err(wrong()) };
    if h > 23 || m > 59 { Err(wrong()) } else { Ok(h as f32 + m as f32 / 60.0) }
}

/// "15:30".
pub fn clock(hours: f32) -> String {
    let minutes = (hours.rem_euclid(24.0) * 60.0).round() as u32 % 1440;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// How many hours this computer's clock is ahead of UTC, now (daylight saving included).
#[cfg(unix)]
pub fn local_offset() -> f64 {
    // SAFETY: `time` and `localtime_r` only write to what's passed (a zeroed `tm`); a null from it is dealt with.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut tm).is_null() { 0.0 } else { tm.tm_gmtoff as f64 / 3600.0 }
    }
}

#[cfg(windows)]
pub fn local_offset() -> f64 {
    /// (TIME_ZONE_INFORMATION; the names and dates are only there to make it the right size)
    #[repr(C)]
    struct Zone {
        bias: i32,
        standard_name: [u16; 32],
        standard_date: [u16; 8],
        standard_bias: i32,
        daylight_name: [u16; 32],
        daylight_date: [u16; 8],
        daylight_bias: i32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetTimeZoneInformation(zone: *mut Zone) -> u32;
    }
    // SAFETY: the system fills in the whole of a `Zone`, which is laid out as Windows has it.
    let (zone, kind) = unsafe {
        let mut zone: Zone = std::mem::zeroed();
        let kind = GetTimeZoneInformation(&mut zone);
        (zone, kind)
    };
    let extra = match kind {
        1 => zone.standard_bias,
        2 => zone.daylight_bias,
        _ => 0,
    };
    -f64::from(zone.bias + extra) / 60.0
}

#[cfg(not(any(unix, windows)))]
pub fn local_offset() -> f64 {
    0.0
}

/// The time zone for a place, as SketchCraft guesses it: this computer's own when the place is about where it is, else the
/// one the longitude is in (a whole hour for each 15 degrees).
pub fn zone(lon: f64, local: f64) -> f64 {
    let by_sun = lon / 15.0;
    if (by_sun - local).abs() < 1.6 { local } else { by_sun.round() }
}

/// The real sun at a place: degrees clockwise from the model's +Y (so, turned by `north`), and above the horizon. It is
/// the same sun SketchCraft draws; below the horizon it goes no lower than night, as the rest of the program has it.
pub fn sun_at(spot: &Spot, date: Date, hours: f32, zone: f64) -> [f32; 2] {
    let (azimuth, height) = sketchcraft::pt::solar_position(spot.lat, spot.lon, date.year, date.month, date.day, f64::from(hours), zone);
    [sketchcraft::geo::norm_north(azimuth + spot.north) as f32, (height as f32).clamp(sun::NIGHT, 90.0)]
}

/// The clock times for Day, Dusk and Night on a day: 13:00; the first minute after noon that the sun is as low as it is at
/// dusk here (`sun::DUSK`); and as low as night (`sun::NIGHT`). If the sun never goes that low (a summer far north), the
/// darkest the day gets, so that the buttons still go somewhere.
pub fn times(spot: &Spot, date: Date, zone: f64) -> [f32; 3] {
    let height = |h: f32| sketchcraft::pt::solar_position(spot.lat, spot.lon, date.year, date.month, date.day, f64::from(h), zone).1 as f32;
    let evening: Vec<f32> = (13 * 60..24 * 60).map(|m| m as f32 / 60.0).collect();
    let darkest = evening.iter().copied().fold((f32::MAX, 13.0), |best, h| if height(h) < best.0 { (height(h), h) } else { best }).1;
    let first = |low: f32| evening.iter().copied().find(|h| height(*h) <= low).unwrap_or(darkest);
    [13.0, first(sun::DUSK), first(sun::NIGHT)]
}

/// How a model's place is kept for it on this computer.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    /// a place set here, which stands in for the model's own until it's cleared
    pub own: Option<Spot>,
    /// the model's own place as it was last seen: when the file says something else, the file wins again
    pub file: Option<Spot>,
    /// the sun is the real one for the place (otherwise it's where it was put)
    pub real: bool,
    /// the day (today if none), and the time of day in hours
    pub date: Option<Date>,
    pub hours: f32,
}

impl Default for Place {
    fn default() -> Place {
        Place { own: None, file: None, real: false, date: None, hours: 13.0 }
    }
}

impl Place {
    pub fn sane(&self) -> bool {
        self.own.iter().chain(&self.file).all(Spot::sane) && self.date.is_none_or(|d| d.sane()) && usual(self.hours) && (0.0..24.0).contains(&self.hours)
    }

    /// The place the sun is for, if there is one: one set here, or the model's.
    pub fn spot(&self) -> Option<Spot> {
        self.own.or(self.file)
    }

    /// The model was opened (or its file changed), and says where it is, or nothing. If that's not what it said last, the
    /// file wins: the place set here is let go, and the sun follows the file's place.
    pub fn meets(&mut self, file: Option<Spot>) {
        if file != self.file {
            (self.file, self.own, self.real) = (file, None, file.is_some());
        }
    }

    /// The place is set here: the real sun for it.
    pub fn set(&mut self, spot: Spot) {
        (self.own, self.real) = (Some(spot), true);
    }

    /// Back to what the model's file says (nothing, if it says none).
    pub fn clear(&mut self) {
        self.own = None;
        self.real = self.file.is_some();
    }

    pub fn date(&self) -> Date {
        self.date.unwrap_or_else(Date::today)
    }

    /// Where the real sun is at the time set, if there is a place and it's the real sun that's wanted.
    pub fn sun(&self, local: f64) -> Option<[f32; 2]> {
        let spot = self.spot().filter(|_| self.real)?;
        Some(sun_at(&spot, self.date(), self.hours, zone(spot.lon, local)))
    }

    /// Where it would be at a day and time, if there's a place, wanted or not (for the command line and assistants).
    pub fn sun_on(&self, date: Option<Date>, hours: Option<f32>, local: f64) -> Option<[f32; 2]> {
        let spot = self.spot()?;
        Some(sun_at(&spot, date.unwrap_or_else(|| self.date()), hours.unwrap_or(self.hours), zone(spot.lon, local)))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use sketchcraft::model::Location;

    pub fn sao_paulo(north: f64) -> Spot {
        Spot { lat: -23.5614, lon: -46.6559, north }
    }
    const JUNE: Date = Date { year: 2026, month: 6, day: 21 };

    /// A copy of the room with a place in it, in a folder of its own (scene/room.sketchcraft is left as it is).
    pub fn located_room(dir: &std::path::Path, north: f64) -> std::path::PathBuf {
        let mut room: serde_json::Value = serde_json::from_slice(&std::fs::read("scene/room.sketchcraft").unwrap()).unwrap();
        room["location"] = serde_json::json!({ "lat": -23.5614, "lon": -46.6559, "elevation": 760.0, "north": north });
        std::fs::create_dir_all(dir).unwrap();
        let to = dir.join("room-in-sao-paulo.sketchcraft");
        std::fs::write(&to, serde_json::to_vec(&room).unwrap()).unwrap();
        to
    }

    #[test]
    fn a_file_with_a_place_in_it_gives_the_real_sun_and_one_without_is_as_before() {
        let dir = std::env::temp_dir().join(format!("rendercraft-located-{}", crate::safe::fresh()));
        let plain = crate::model::open(std::path::Path::new("scene/room.sketchcraft")).unwrap();
        assert!(plain.location.is_none(), "the room is no place at all");
        let mut p = Place::default();
        p.meets(plain.location.as_ref().map(Spot::from));
        assert!(!p.real && p.spot().is_none() && p.sun(-3.0).is_none(), "no place: the good-spot sun, as ever");
        let (a, b) = (located_room(&dir, 15.0), located_room(&dir.join("b"), 90.0));
        let (open_a, open_b) = (crate::model::open(&a).unwrap(), crate::model::open(&b).unwrap());
        let (spot_a, spot_b) = (Spot::from(open_a.location.as_ref().unwrap()), Spot::from(open_b.location.as_ref().unwrap()));
        assert_eq!((spot_a, spot_b), (sao_paulo(15.0), sao_paulo(90.0)));
        // the room's sun on a day, as SketchCraft says it, turned by north
        p.meets(Some(spot_a));
        (p.date, p.hours) = (Some(JUNE), 13.0);
        let (az, alt) = sketchcraft::pt::solar_position(-23.5614, -46.6559, 2026, 6, 21, 13.0, -3.0);
        let sun = p.sun(-3.0).unwrap();
        assert!((f64::from(sun[0]) - sketchcraft::geo::norm_north(az + 15.0)).abs() < 1e-3 && (f64::from(sun[1]) - alt).abs() < 1e-3, "{sun:?}");
        // north 90 instead of 15: 75 degrees further round, as high
        p.set(spot_b);
        let turned = p.sun(-3.0).unwrap();
        assert!((turned[0] - (sun[0] + 75.0).rem_euclid(360.0)).abs() < 1e-3 && turned[1] == sun[1]);
        // the same file again leaves what was set here alone; but saved again with another north, the file wins
        p.meets(Some(spot_a));
        assert_eq!(p.own, Some(spot_b));
        p.meets(Some(spot_b));
        assert!(p.own.is_none() && p.sun(-3.0) == Some(turned));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_sun_is_the_one_sketchcraft_draws_turned_by_north() {
        let (az, alt) = sketchcraft::pt::solar_position(-23.5614, -46.6559, 2026, 6, 21, 13.0, -3.0);
        let at = sun_at(&sao_paulo(15.0), JUNE, 13.0, -3.0);
        assert!((f64::from(at[0]) - sketchcraft::geo::norm_north(az + 15.0)).abs() < 1e-3, "{at:?} {az}");
        assert!((f64::from(at[1]) - alt).abs() < 1e-3);
        // in June at noon in the southern hemisphere, the sun is in the north, rather low
        let none = sun_at(&sao_paulo(0.0), JUNE, 13.0, -3.0);
        assert!(!(30.0..330.0).contains(&none[0]) && (30.0..60.0).contains(&none[1]), "{none:?}");
        // true north turned a quarter round: the same sun is a quarter further round in the model, as high
        let quarter = sun_at(&sao_paulo(90.0), JUNE, 13.0, -3.0);
        assert!((quarter[0] - (none[0] + 90.0).rem_euclid(360.0)).abs() < 1e-3 && quarter[1] == none[1]);
    }

    #[test]
    fn a_model_saved_with_a_place_is_read_as_one() {
        let l = Location { lat: -23.5614, lon: -46.6559, elevation: 760.0, north: 375.0 };
        assert_eq!(Spot::from(&l), sao_paulo(15.0));
        assert_eq!(sao_paulo(15.0).said(), "-23.56, -46.66 · north 15°");
        assert_eq!(sao_paulo(0.0).said(), "-23.56, -46.66");
    }

    #[test]
    fn below_the_horizon_is_dusk_and_night_not_a_mistake() {
        let spot = sao_paulo(0.0);
        let late = sun_at(&spot, JUNE, 23.5, -3.0);
        assert_eq!(late[1], sun::NIGHT, "{late:?}");
        let [day, dusk, night] = times(&spot, JUNE, -3.0);
        assert_eq!(day, 13.0);
        assert!(dusk > 16.0 && dusk < night && night < 24.0, "{dusk} {night}");
        // the sun is as low as dusk is here, within a few minutes
        let h = |t| sketchcraft::pt::solar_position(spot.lat, spot.lon, 2026, 6, 21, t, -3.0).1;
        assert!((h(f64::from(dusk)) - f64::from(sun::DUSK)).abs() < 0.5 && (h(f64::from(night)) - f64::from(sun::NIGHT)).abs() < 0.5);
        // the light the rest of the program makes from it is the dusk and the night it knows
        let by = |t| sun::light(sun_at(&spot, JUNE, t, -3.0)[0], sun_at(&spot, JUNE, t, -3.0)[1]);
        assert!(by(night).dark == 1.0 && by(dusk).sun_strength == glam::Vec3::ZERO && by(13.0).dark == 0.0);
        // midsummer in the far north: it never gets dark, and the buttons still go somewhere
        let arctic = Spot { lat: 78.0, lon: 15.0, north: 0.0 };
        let [_, dusk, night] = times(&arctic, JUNE, 1.0);
        assert!((13.0..24.0).contains(&dusk) && (13.0..24.0).contains(&night));
    }

    #[test]
    fn the_time_zone_is_the_computers_when_it_is_about_right() {
        // a Mac in Sao Paulo (-3), and one in Lisbon looking at a model in Sao Paulo
        assert_eq!(zone(-46.66, -3.0), -3.0);
        assert_eq!(zone(-46.66, 1.0), -3.0);
        // in India, on a half hour
        assert_eq!(zone(78.0, 5.5), 5.5);
        assert!(local_offset().abs() <= 14.0);
    }

    #[test]
    fn places_are_read_and_checked() {
        assert_eq!(parse("-23.5614, -46.6559", ""), Ok((-23.5614, -46.6559)));
        assert_eq!(parse("", "-23.5614 -46.6559"), Ok((-23.5614, -46.6559)));
        assert_eq!(parse(" 40.7° ", "-74"), Ok((40.7, -74.0)));
        assert!(parse("", "").unwrap_err().contains("latitude"));
        assert!(parse("91", "0").unwrap_err().contains("-90"));
        assert!(parse("0", "181").unwrap_err().contains("-180"));
        assert!(parse("north", "0").unwrap_err().contains("latitude should be a number"));
        assert!(parse("NaN", "0").is_err() && parse("0", "inf").is_err());
        assert!(parse("1, 2, 3", "").is_err());
    }

    #[test]
    fn dates_and_times_are_read_and_checked() {
        assert_eq!(Date::parse("2026-06-21"), Ok(JUNE));
        assert!(Date::parse("2026-02-30").is_err() && Date::parse("21/06/2026").is_err() && Date::parse("2026-13-01").is_err());
        assert!(Date::parse("2024-02-29").is_ok() && Date::parse("2025-02-29").is_err());
        assert_eq!(parse_time("15:30"), Ok(15.5));
        assert_eq!(parse_time("7"), Ok(7.0));
        assert!(parse_time("24:00").is_err() && parse_time("12:60").is_err() && parse_time("noon").is_err());
        assert_eq!(clock(13.0), "13:00");
        assert_eq!(clock(23.999), "00:00");
        // the calendar, from days since 1970
        assert_eq!(Date::of_day(0), Date { year: 1970, month: 1, day: 1 });
        assert_eq!(Date::of_day(20_625), JUNE);
        assert!(Date::today().sane());
    }

    #[test]
    fn what_is_set_here_stands_in_for_the_file_until_the_file_says_something_else() {
        let (a, b) = (sao_paulo(0.0), Spot { lat: 51.5, lon: -0.12, north: 30.0 });
        let mut p = Place::default();
        assert!(p.spot().is_none() && p.sun(0.0).is_none());
        // a model with a place: its sun
        p.meets(Some(a));
        assert!(p.real && p.spot() == Some(a));
        // a place set here overrides it, and is not lost when the same file is opened again
        p.set(b);
        p.meets(Some(a));
        assert_eq!(p.spot(), Some(b));
        // the file moves: it wins
        p.meets(Some(Spot { lat: 10.0, ..a }));
        assert_eq!(p.spot(), Some(Spot { lat: 10.0, ..a }));
        assert!(p.own.is_none() && p.real);
        // clearing goes back to the file's; with no place in the file there's nothing to follow
        p.set(b);
        p.clear();
        assert_eq!(p.spot(), p.file);
        p.meets(None);
        p.set(b);
        p.meets(None);
        assert_eq!(p.spot(), Some(b));
        p.clear();
        assert!(p.spot().is_none() && !p.real && p.sun(0.0).is_none());
        // the sun turned off by hand is left where it was put
        p.meets(Some(a));
        p.real = false;
        assert!(p.sun(-3.0).is_none() && p.sun_on(Some(JUNE), Some(13.0), -3.0).is_some());
    }
}
