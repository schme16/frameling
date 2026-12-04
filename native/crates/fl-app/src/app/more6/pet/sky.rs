//! The sky outside Quill's window. A pure function of the hour where you are, the day and how long the room has been watched: the colours
//! of the sky, where the sun or the moon is, the stars, how cloudy it is, and the weather. Nothing here draws (`window.rs` does) and nothing
//! here is saved: the same hour on the same day is always the same sky, so it matches what he sees on a clip taken again.
//!
//! The weather comes in three hour blocks, picked from the calendar day and the block alone (no clock, no dice that moves), so it holds
//! steady for a whole morning and is the same however often you look. Snow only falls in the winter where you are.

/// One block of weather lasts this many hours.
pub const BLOCK_HOURS: f32 = 3.0;
/// How long, in seconds, the last block's weather takes to fade away once a new block begins.
pub const FADE_S: f32 = 240.0;

/// What the sky is doing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Weather {
    Clear,
    Cloudy,
    Breezy,
    Rain,
    Snow,
}

impl Weather {
    pub const ALL: [Weather; 5] = [Weather::Clear, Weather::Cloudy, Weather::Breezy, Weather::Rain, Weather::Snow];

    pub fn id(self) -> &'static str {
        match self {
            Weather::Clear => "clear",
            Weather::Cloudy => "cloudy",
            Weather::Breezy => "breezy",
            Weather::Rain => "rain",
            Weather::Snow => "snow",
        }
    }

    pub fn parse(s: &str) -> Option<Weather> {
        Weather::ALL.into_iter().find(|w| w.id() == s.trim().to_ascii_lowercase())
    }

    /// In plain words, for the tip on the window.
    pub fn words(self) -> &'static str {
        match self {
            Weather::Clear => "clear",
            Weather::Cloudy => "cloudy",
            Weather::Breezy => "breezy",
            Weather::Rain => "raining",
            Weather::Snow => "snowing",
        }
    }
}

/// A colour as red, green and blue, each 0 to 255.
pub type Rgb = [f32; 3];

/// The hours the sky's colours are pinned at: the hour, then the colour at the top of the window and at the bottom of it. Between two the
/// colours slide, and midnight wraps round to the start.
const KEYS: [(f32, Rgb, Rgb); 12] = [
    (0.0, [14.0, 18.0, 48.0], [30.0, 34.0, 78.0]),
    (4.5, [14.0, 18.0, 48.0], [30.0, 34.0, 78.0]),
    (5.6, [54.0, 50.0, 104.0], [142.0, 98.0, 132.0]),
    (6.6, [128.0, 146.0, 206.0], [255.0, 180.0, 142.0]),
    (8.0, [112.0, 170.0, 232.0], [206.0, 226.0, 246.0]),
    (10.0, [86.0, 160.0, 236.0], [176.0, 216.0, 248.0]),
    (15.0, [90.0, 160.0, 232.0], [184.0, 218.0, 246.0]),
    (17.2, [118.0, 134.0, 196.0], [252.0, 196.0, 118.0]),
    (18.4, [92.0, 80.0, 144.0], [250.0, 134.0, 92.0]),
    (19.4, [44.0, 42.0, 102.0], [124.0, 82.0, 122.0]),
    (21.0, [14.0, 18.0, 48.0], [30.0, 34.0, 78.0]),
    (24.0, [14.0, 18.0, 48.0], [30.0, 34.0, 78.0]),
];

/// The hour the sun comes up and goes down, as a plain fixed pair: a room, not an almanac.
pub const SUNRISE: f32 = 6.0;
pub const SUNSET: f32 = 18.5;

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn smooth(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The hour held to 0 up to 24, whatever it is given.
pub fn wrap_hour(h: f32) -> f32 {
    if h.is_finite() {
        h.rem_euclid(24.0)
    } else {
        12.0
    }
}

/// The colours at the top and bottom of the sky at an hour, before any weather: slid between the pinned hours.
pub fn sky_palette(hour: f32) -> (Rgb, Rgb) {
    let h = wrap_hour(hour);
    let k = KEYS.windows(2).find(|w| h >= w[0].0 && h <= w[1].0).unwrap_or(&KEYS[10..12]);
    let (a, b) = (&k[0], &k[1]);
    let t = if b.0 > a.0 { smooth(a.0, b.0, h) } else { 0.0 };
    (mix(a.1, b.1, t), mix(a.2, b.2, t))
}

/// How bright the day is, 0 at night to 1 at midday, for the room's tint and the lamp.
pub fn daylight(hour: f32) -> f32 {
    let h = wrap_hour(hour);
    smooth(5.4, 7.6, h) * (1.0 - smooth(17.4, 19.6, h))
}

/// A number from a day and a block that is the same every time, spread well over 0 to 1.
fn roll(day_seed: u32, block: u32, salt: u32) -> f32 {
    let mut x = day_seed.wrapping_mul(0x9e37_79b1) ^ block.wrapping_mul(0x85eb_ca6b) ^ salt.wrapping_mul(0xc2b2_ae35);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    (x >> 8) as f32 / 16_777_216.0
}

/// The weather for one block of a day. `block` is 0 to 7 (midnight to 3 am is 0). Pure, and the same for the whole block.
pub fn weather_for(day_seed: u32, block: u32, winter: bool) -> Weather {
    // Clear, cloudy, breezy, rain, snow.
    let w: [f32; 5] = if winter { [30.0, 28.0, 10.0, 8.0, 24.0] } else { [38.0, 24.0, 14.0, 14.0, 0.0] };
    let total: f32 = w.iter().sum();
    let mut r = roll(day_seed, block.min(7), 7) * total;
    for (i, wt) in w.iter().enumerate() {
        r -= wt;
        if r < 0.0 {
            return Weather::ALL[i];
        }
    }
    Weather::Clear
}

/// The weather an hour is in, and the one before it with how much of that is still showing (1 just as a block begins, 0 after `FADE_S`
/// seconds), so a change of weather fades over a few minutes and never snaps.
pub fn weather_at(hour: f32, day_seed: u32, winter: bool) -> (Weather, Weather, f32) {
    let h = wrap_hour(hour);
    let block = ((h / BLOCK_HOURS).floor() as u32).min(7);
    let now = weather_for(day_seed, block, winter);
    let (pd, pb) = if block == 0 { (day_seed.wrapping_sub(1), 7) } else { (day_seed, block - 1) };
    let before = weather_for(pd, pb, winter);
    let into_s = (h - block as f32 * BLOCK_HOURS) * 3600.0;
    (now, before, (1.0 - into_s / FADE_S).clamp(0.0, 1.0))
}

/// Whether it is winter, from the month (1 to 12) and which half of the world you are in.
pub fn is_winter(month: i8, south: bool) -> bool {
    if south {
        (6..=8).contains(&month)
    } else {
        month == 12 || month <= 2
    }
}

/// Whether a time zone is in the southern half of the world, from its name. A short list of the places that are; anywhere else counts as north.
pub fn southern(tz_name: &str) -> bool {
    const SOUTH: [&str; 14] = [
        "Australia/",
        "Antarctica/",
        "Pacific/Auckland",
        "Pacific/Fiji",
        "Pacific/Chatham",
        "America/Sao_Paulo",
        "America/Argentina/",
        "America/Santiago",
        "America/Montevideo",
        "America/Asuncion",
        "Africa/Johannesburg",
        "Africa/Windhoek",
        "Indian/Mauritius",
        "Indian/Reunion",
    ];
    SOUTH.iter().any(|p| tz_name.starts_with(p))
}

/// Everything about the sky at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyState {
    pub hour: f32,
    /// The colours at the top and the bottom of the window.
    pub top: Rgb,
    pub bottom: Rgb,
    /// 0 at night, 1 at midday.
    pub daylight: f32,
    /// The sun across the window as (left to right, top to bottom), both 0 to 1, when it is up.
    pub sun: Option<(f32, f32)>,
    /// The same for the moon.
    pub moon: Option<(f32, f32)>,
    /// How bright the stars are, 0 to 1.
    pub stars: f32,
    /// How much of the sky has cloud in it, 0 to 1.
    pub cloud_cover: f32,
    /// How far the clouds have drifted, in window widths, so they move at the weather's own pace and loop.
    pub cloud_drift: f32,
    /// How fast the wind is, 0 to 1: the way rain slants, how fast things drift.
    pub wind: f32,
    pub weather: Weather,
    /// The weather before it and how much of it is still showing (0 to 1).
    pub before: Weather,
    pub fade: f32,
    /// Sun coming in through the window, 0 to 1: strong on a clear day, weak under cloud, none in rain.
    pub sunbeam: f32,
    /// Fireflies on a warm, still night, 0 to 1.
    pub fireflies: f32,
    /// It is the warm half of the year, so butterflies and fireflies are about.
    pub warm: bool,
}

/// How much a weather covers the sky.
fn cover(w: Weather) -> f32 {
    match w {
        Weather::Clear => 0.18,
        Weather::Cloudy => 0.78,
        Weather::Breezy => 0.45,
        Weather::Rain => 0.95,
        Weather::Snow => 0.85,
    }
}

fn wind_of(w: Weather) -> f32 {
    match w {
        Weather::Clear => 0.12,
        Weather::Cloudy => 0.22,
        Weather::Breezy => 0.85,
        Weather::Rain => 0.4,
        Weather::Snow => 0.18,
    }
}

/// How grey a weather makes the sky.
fn grey_of(w: Weather) -> f32 {
    match w {
        Weather::Clear => 0.0,
        Weather::Cloudy => 0.38,
        Weather::Breezy => 0.1,
        Weather::Rain => 0.72,
        Weather::Snow => 0.46,
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl SkyState {
    /// The sky at `hour` (0 to 24, where you are) on the day numbered `day_seed`, `elapsed_s` seconds into watching it.
    #[cfg(test)]
    pub fn at(hour: f32, day_seed: u32, winter: bool, elapsed_s: f32) -> SkyState {
        SkyState::at_with(hour, day_seed, winter, elapsed_s, None)
    }

    /// The same, with the weather held to one kind (for a clip, or for a sky that is always clear).
    pub fn at_with(hour: f32, day_seed: u32, winter: bool, elapsed_s: f32, force: Option<Weather>) -> SkyState {
        let hour = wrap_hour(hour);
        let elapsed_s = if elapsed_s.is_finite() { elapsed_s.max(0.0) } else { 0.0 };
        let (weather, before, fade) = match force {
            Some(w) => (w, w, 0.0),
            None => weather_at(hour, day_seed, winter),
        };
        // What is showing: the new weather, with the old one's share fading out.
        let wt = |f: fn(Weather) -> f32| lerp(f(weather), f(before), fade);
        let (mut top, mut bottom) = sky_palette(hour);
        let day = daylight(hour);
        // Cloud and rain take the colour out of the sky, more by day than at night.
        let grey = wt(grey_of) * (0.35 + 0.65 * day);
        let dull = |c: Rgb| {
            let l = 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
            let dim = 1.0 - 0.28 * grey;
            mix(c, [(l * 0.96 + 4.0) * dim, (l * 0.99 + 6.0) * dim, (l * 1.04 + 10.0) * dim], grey)
        };
        top = dull(top);
        bottom = dull(bottom);
        let up = |h: f32, from: f32, to: f32| {
            let t = (h - from) / (to - from);
            (0.0..=1.0).contains(&t).then_some(t)
        };
        let arc = |t: f32| (0.12 + 0.76 * t, 0.9 - 0.72 * (std::f32::consts::PI * t).sin());
        let sun = up(hour, SUNRISE, SUNSET).map(arc);
        let night_h = if hour >= SUNSET { hour } else { hour + 24.0 };
        let moon = up(night_h, SUNSET, SUNRISE + 24.0).map(arc);
        let cover_now = wt(cover);
        let wind = wt(wind_of);
        let stars = (smooth(19.0, 21.0, hour) + (1.0 - smooth(4.6, 6.0, hour))).clamp(0.0, 1.0) * (1.0 - 0.9 * cover_now);
        // Sun in the room needs the sun well up and the sky open.
        let high = sun.map_or(0.0, |(_, y)| smooth(0.62, 0.34, y));
        let open = (1.0 - wt(grey_of) * 1.2 - cover_now * 0.35).clamp(0.0, 1.0);
        let sunbeam = if weather == Weather::Rain || weather == Weather::Snow { 0.0 } else { high * open };
        let warm = !winter;
        let still = (1.0 - wind).clamp(0.0, 1.0);
        let dark = 1.0 - day;
        let fireflies = if warm && matches!(weather, Weather::Clear | Weather::Cloudy) { smooth(20.0, 21.2, hour) * (1.0 - smooth(23.4, 24.0, hour)) * dark * still } else { 0.0 };
        SkyState {
            hour,
            top,
            bottom,
            daylight: day,
            sun,
            moon,
            stars,
            cloud_cover: cover_now,
            cloud_drift: elapsed_s * (0.004 + 0.018 * wind),
            wind,
            weather,
            before,
            fade,
            sunbeam,
            fireflies,
            warm,
        }
    }

    /// The window is dark enough that a lamp is wanted.
    pub fn lamp_wanted(&self) -> bool {
        self.daylight < 0.4
    }

    /// How many times a second the window needs painting to look smooth: little when it is clear and still, more with rain or fireflies.
    pub fn needs_fps(&self) -> f32 {
        let busy = |w: Weather| matches!(w, Weather::Rain | Weather::Snow);
        if busy(self.weather) || (busy(self.before) && self.fade > 0.02) {
            20.0
        } else if self.fireflies > 0.05 || self.stars > 0.1 {
            12.0
        } else {
            6.0
        }
    }

    /// Where along his room the pool of sun lands on the floor (0 to 1), when there is one: it slides along as the sun crosses the window.
    pub fn sunbeam_at(&self, window_frac: f32) -> Option<f32> {
        let (sx, _) = self.sun?;
        (self.sunbeam > 0.22).then(|| (window_frac + (0.5 - sx) * 0.34).clamp(0.08, 0.92))
    }

    /// In plain words, for the tip on the window.
    pub fn words(&self) -> String {
        let part = match self.hour {
            h if h < 5.0 => "the middle of the night",
            h if h < 6.0 => "just before dawn",
            h if h < 8.0 => "early morning",
            h if h < 11.5 => "morning",
            h if h < 13.5 => "midday",
            h if h < 16.5 => "afternoon",
            h if h < 18.0 => "the golden hour",
            h if h < 19.5 => "sunset",
            h if h < 21.0 => "dusk",
            _ => "night",
        };
        format!("It's {}, and {} out", part, self.weather.words())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Rgb, b: Rgb, by: f32) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() <= by)
    }

    #[test]
    fn the_palette_is_a_real_colour_at_every_hour_and_slides_without_jumps() {
        let mut prev = sky_palette(0.0);
        let mut h = 0.0f32;
        while h <= 24.0 {
            let (t, b) = sky_palette(h);
            for c in t.iter().chain(b.iter()) {
                assert!(c.is_finite() && (0.0..=255.0).contains(c), "{h}: {c}");
            }
            // Ten minutes never moves a colour by more than a visible step.
            assert!(close(t, prev.0, 40.0) && close(b, prev.1, 40.0), "jump at {h}");
            prev = (t, b);
            h += 1.0 / 6.0;
        }
        // Midnight joins up: 24 is 0, and a negative or a huge hour wraps.
        assert_eq!(sky_palette(24.0), sky_palette(0.0));
        assert_eq!(sky_palette(-1.0), sky_palette(23.0));
        assert_eq!(sky_palette(f32::NAN), sky_palette(12.0));
    }

    #[test]
    fn the_sky_is_dark_at_night_peach_at_dawn_blue_by_day_and_gold_towards_evening() {
        let lum = |c: Rgb| 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
        let (nt, nb) = sky_palette(2.0);
        assert!(lum(nt) < 40.0 && lum(nb) < 70.0);
        let (_, dawn_bottom) = sky_palette(6.6);
        assert!(dawn_bottom[0] > 240.0 && dawn_bottom[2] < dawn_bottom[0] - 80.0, "peach: {dawn_bottom:?}");
        let (dt, _) = sky_palette(12.0);
        assert!(dt[2] > dt[0] + 90.0, "blue: {dt:?}");
        let (_, gold) = sky_palette(17.2);
        assert!(gold[0] > 240.0 && gold[1] > gold[2] + 40.0, "gold: {gold:?}");
        assert!(lum(sky_palette(12.0).0) > lum(sky_palette(21.5).0) * 2.0);
    }

    #[test]
    fn daylight_rises_in_the_morning_and_falls_in_the_evening() {
        assert_eq!(daylight(2.0), 0.0);
        assert_eq!(daylight(12.0), 1.0);
        assert!(daylight(6.5) > 0.0 && daylight(6.5) < 1.0);
        assert!(daylight(18.5) > 0.0 && daylight(18.5) < 1.0);
        assert!(daylight(22.0) == 0.0);
        let mut prev = 0.0;
        for i in 0..40 {
            let d = daylight(5.0 + i as f32 * 0.1);
            assert!(d + 1e-6 >= prev, "rises");
            prev = d;
        }
    }

    #[test]
    fn the_weather_holds_for_the_whole_three_hour_block_and_is_the_same_every_time() {
        for day in [0u32, 1, 20_000, 20_800, u32::MAX] {
            for block in 0..8u32 {
                let w = weather_for(day, block, false);
                assert_eq!(w, weather_for(day, block, false));
                let h0 = block as f32 * BLOCK_HOURS;
                for off in [0.0, 0.7, 1.4, 2.2, 2.99] {
                    assert_eq!(weather_at(h0 + off, day, false).0, w, "day {day} block {block} +{off}");
                }
            }
        }
    }

    #[test]
    fn all_five_kinds_turn_up_over_a_year_and_snow_only_in_winter() {
        let mut seen = [0u32; 5];
        let mut snow_in_summer = 0;
        for day in 20_000u32..20_365 {
            for block in 0..8 {
                seen[Weather::ALL.iter().position(|w| *w == weather_for(day, block, true)).unwrap()] += 1;
                if weather_for(day, block, false) == Weather::Snow {
                    snow_in_summer += 1;
                }
            }
        }
        assert_eq!(snow_in_summer, 0);
        assert!(seen.iter().all(|n| *n > 100), "{seen:?}");
        let (clear, rain) = (seen[0], seen[3]);
        assert!(clear > rain, "clear is the commonest: {seen:?}");
        // Not stuck on one: the days differ from one another.
        let days: std::collections::BTreeSet<Vec<u8>> = (20_000u32..20_040).map(|d| (0..8).map(|b| weather_for(d, b, false) as u8).collect()).collect();
        assert!(days.len() > 30);
    }

    #[test]
    fn a_change_of_weather_fades_over_a_few_minutes_and_never_snaps() {
        let day = 20_100;
        let b = (1..8u32).find(|b| weather_for(day, *b, false) != weather_for(day, *b - 1, false)).unwrap_or(1);
        let h0 = b as f32 * BLOCK_HOURS;
        let (now, before, f0) = weather_at(h0, day, false);
        assert_eq!(f0, 1.0);
        assert_eq!(now, weather_for(day, b, false));
        assert_eq!(before, weather_for(day, b - 1, false));
        let mut prev = 1.0;
        for s in (0..400).step_by(20) {
            let (_, _, f) = weather_at(h0 + s as f32 / 3600.0, day, false);
            assert!(f <= prev + 1e-6);
            prev = f;
        }
        assert_eq!(weather_at(h0 + 300.0 / 3600.0, day, false).2, 0.0);
        // Midnight looks back at the evening of the day before.
        let (_, before, _) = weather_at(0.0, 500, false);
        assert_eq!(before, weather_for(499, 7, false));
    }

    #[test]
    fn winter_follows_the_half_of_the_world_you_are_in() {
        assert!(is_winter(12, false) && is_winter(1, false) && is_winter(2, false) && !is_winter(6, false));
        assert!(is_winter(7, true) && !is_winter(12, true));
        assert!(southern("Australia/Brisbane") && southern("Pacific/Auckland") && !southern("Europe/London") && !southern("America/New_York"));
    }

    #[test]
    fn the_sun_and_the_moon_cross_the_window_and_take_turns() {
        for h in [6.5f32, 9.0, 12.0, 15.0, 18.0] {
            let s = SkyState::at(h, 100, false, 0.0);
            let (x, y) = s.sun.expect("sun up");
            assert!((0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y), "{h}");
            assert!(s.moon.is_none(), "{h}");
        }
        let (n, noon) = (SkyState::at(23.0, 100, false, 0.0), SkyState::at(12.0, 100, false, 0.0));
        assert!(n.sun.is_none() && n.moon.is_some() && noon.sun.is_some());
        // Highest at midday, and moving left to right.
        assert!(noon.sun.unwrap().1 < SkyState::at(7.0, 100, false, 0.0).sun.unwrap().1);
        assert!(SkyState::at(8.0, 100, false, 0.0).sun.unwrap().0 < SkyState::at(16.0, 100, false, 0.0).sun.unwrap().0);
        // The moon is up across midnight too, and goes down in the morning.
        assert!(SkyState::at(1.0, 100, false, 0.0).moon.is_some());
        assert!(SkyState::at(6.5, 100, false, 0.0).moon.is_none());
    }

    #[test]
    fn stars_come_out_at_night_and_not_by_day_and_every_number_is_sane_all_day() {
        let day = (20_000u32..20_020).find(|d| weather_for(*d, 7, false) == Weather::Clear).unwrap();
        assert!(SkyState::at(23.5, day, false, 0.0).stars > 0.5);
        assert_eq!(SkyState::at(12.0, day, false, 0.0).stars, 0.0);
        for d in 20_000u32..20_030 {
            let mut h = 0.0f32;
            while h < 24.0 {
                let s = SkyState::at(h, d, d % 2 == 0, h * 100.0);
                for v in [s.daylight, s.stars, s.cloud_cover, s.wind, s.fade, s.sunbeam, s.fireflies] {
                    assert!(v.is_finite() && (0.0..=1.0).contains(&v), "{d} {h}: {s:?}");
                }
                assert!(s.cloud_drift.is_finite() && s.needs_fps() > 0.0);
                for c in s.top.iter().chain(s.bottom.iter()) {
                    assert!((0.0..=255.0).contains(c));
                }
                h += 0.25;
            }
        }
        // Nonsense in, a sane sky out.
        let s = SkyState::at(f32::NAN, 1, false, f32::NAN);
        assert_eq!(s.hour, 12.0);
        assert_eq!(s.cloud_drift, 0.0);
    }

    #[test]
    fn sun_comes_in_on_a_clear_day_and_not_at_night_or_in_rain() {
        let clear = (20_000u32..20_400).find(|d| (3..6).all(|b| weather_for(*d, b, false) == Weather::Clear)).expect("a clear day");
        let day = SkyState::at(12.0, clear, false, 0.0);
        assert!(day.sunbeam > 0.6, "{}", day.sunbeam);
        assert!(day.sunbeam_at(0.36).is_some());
        assert_eq!(SkyState::at(23.0, clear, false, 0.0).sunbeam, 0.0);
        assert!(SkyState::at(23.0, clear, false, 0.0).sunbeam_at(0.36).is_none());
        let wet = (20_000u32..20_400).find(|d| weather_for(*d, 4, false) == Weather::Rain && weather_for(*d, 3, false) == Weather::Rain).expect("a wet day");
        assert_eq!(SkyState::at(13.0, wet, false, 0.0).sunbeam, 0.0);
        // The pool slides along as the sun crosses, and stays in the room.
        let (a, b) = (day, SkyState::at(8.0, clear, false, 0.0));
        let (xa, xb) = (a.sunbeam_at(0.36).unwrap(), b.sunbeam_at(0.36));
        assert!((0.08..=0.92).contains(&xa));
        if let Some(xb) = xb {
            assert!(xb != xa);
        }
    }

    #[test]
    fn fireflies_only_on_a_warm_still_night() {
        let calm = (20_000u32..20_200).find(|d| weather_for(*d, 7, false) == Weather::Clear).unwrap();
        assert!(SkyState::at(22.0, calm, false, 0.0).fireflies > 0.3);
        assert_eq!(SkyState::at(22.0, calm, true, 0.0).fireflies, 0.0);
        assert_eq!(SkyState::at(12.0, calm, false, 0.0).fireflies, 0.0);
    }

    #[test]
    fn a_held_weather_is_the_only_weather() {
        for w in Weather::ALL {
            let s = SkyState::at_with(10.0, 20_000, false, 5.0, Some(w));
            assert_eq!((s.weather, s.before, s.fade), (w, w, 0.0));
        }
        assert_eq!(SkyState::at_with(10.0, 20_000, false, 5.0, None), SkyState::at(10.0, 20_000, false, 5.0));
    }

    #[test]
    fn the_tip_says_the_time_of_day_and_the_weather_in_plain_words() {
        let s = SkyState::at(12.0, 20_000, false, 0.0).words();
        assert!(s.starts_with("It's midday, and "), "{s}");
        assert!(!s.contains('—'));
        assert!(Weather::parse("Rain") == Some(Weather::Rain) && Weather::parse("hail").is_none());
    }
}
