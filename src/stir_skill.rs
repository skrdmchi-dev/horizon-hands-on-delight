//! 1:1 Rust port of `com.pockyl.handson_delight.station.StirSkill` (MIT, Copyright 2026 Pocky).
//! Judges how well a pot is stirred in stars (0.0 ..= 3.0) from the ladle tip's actual path `(x, z)`
//! in normalized pot coordinates `[-1.0 ..= 1.0]`.
//! Wide steady circles in one direction fill the stars; circling the middle, shaking back and forth,
//! or an uneven pace hold them lower, and stars drain when the ladle stops.

pub(crate) const MOST: f32 = 3.0;
const RISE: f32 = 0.75;
const FALL: f32 = 0.5;
const DRAIN: f32 = 0.75;
const GRACE: i64 = 10;
const WINDOW: f64 = 5.0;
const BREAK: i64 = 12;
const SLACK: f64 = 10.0;
const NARROW: f32 = 0.3;
const WIDE: f32 = 0.7;
const SLOWEST: f32 = 1.2;
const SLOW: f32 = 3.0;
const FAST: f32 = 13.0;
const FASTEST: f32 = 22.0;
const ENOUGH: f32 = 0.8;

fn wrap_degrees(mut deg: f32) -> f32 {
    deg %= 360.0;
    if deg >= 180.0 {
        deg -= 360.0;
    }
    if deg < -180.0 {
        deg += 360.0;
    }
    deg
}

#[derive(Clone, Debug)]
pub(crate) struct StirSkill {
    stars: f32,
    open: i32,
    settled: i64,
    last_move: i64,
    last_x: f32,
    last_z: f32,
    window_start: f64,
    last_at: f64,
    last_at_raw: f64,
    last_at_server: i64,
    allowance: f64,
    turned: f32,
    wideness: f32,
    steps: i32,
    shook: bool,
    way: f32,
    pace: f32,
}

impl Default for StirSkill {
    fn default() -> Self {
        Self {
            stars: 0.0,
            open: 3, // open all 3 stars (tracks mastery smoothly)
            settled: 0,
            last_move: i64::MIN / 2,
            last_x: 0.0,
            last_z: 0.0,
            window_start: 0.0,
            last_at: f64::NAN,
            last_at_raw: 0.0,
            last_at_server: 0,
            allowance: 0.0,
            turned: 0.0,
            wideness: 0.0,
            steps: 0,
            shook: false,
            way: 0.0,
            pace: f32::NAN,
        }
    }
}

impl StirSkill {
    pub(crate) fn stars(&self, now: i64) -> f32 {
        let idle = now - (self.last_move + GRACE).max(self.settled);
        if idle > 0 {
            (self.stars - DRAIN * (idle as f32) / 20.0).max(0.0)
        } else {
            self.stars
        }
    }

    pub(crate) fn grade(&self, now: i64) -> u8 {
        (self.stars(now) + 1.0e-4).floor().clamp(0.0, 3.0) as u8
    }

    /// Port of `StirSkill.move(long now, float at, float x, float z, boolean cooking, int open)`.
    pub(crate) fn record_move(
        &mut self,
        now: i64,
        at: f32,
        x: f32,
        z: f32,
        cooking: bool,
        open: i32,
    ) {
        let clock: f64;
        if at.is_nan() || self.last_at.is_nan() || now - self.last_move > BREAK {
            clock = if self.last_at.is_nan() {
                now as f64
            } else {
                self.last_at + (now - self.last_at_server) as f64
            };
            self.allowance = SLACK;
        } else {
            if now != self.last_at_server {
                self.allowance = (now - self.last_at_server) as f64 + SLACK;
            }
            let step = ((at as f64) - self.last_at_raw).clamp(0.0, self.allowance);
            self.allowance -= step;
            clock = self.last_at + step;
        }
        self.last_at_raw = if at.is_nan() { clock } else { at as f64 };
        self.last_at = clock;
        self.last_at_server = now;
        self.open = open.clamp(1, 3);
        self.stars = (self.open as f32).min(self.stars(now));
        self.settled = now;

        if now - self.last_move > BREAK {
            self.start_stroke(clock);
            self.pace = f32::NAN;
        } else {
            let radius = x.hypot(z).min(self.last_x.hypot(self.last_z));
            if radius > 0.15 {
                let da_deg = wrap_degrees(
                    (z.atan2(x) - self.last_z.atan2(self.last_x)).to_degrees(),
                );
                let step = da_deg.to_radians();
                if step.abs() > 0.05 && self.turned.abs() > 0.05 && step.signum() != self.turned.signum() {
                    self.shook = true;
                }
                self.turned += step;
            }
            self.wideness += ((radius - NARROW) / (WIDE - NARROW)).clamp(0.0, 1.0);
            self.steps += 1;
            if clock - self.window_start >= WINDOW {
                self.judge(clock, cooking);
            }
        }
        self.last_move = now;
        self.last_x = x;
        self.last_z = z;
    }

    fn judge(&mut self, now: f64, cooking: bool) {
        let seconds = ((now - self.window_start) / 20.0) as f32;
        if seconds <= 1e-4 || self.steps <= 0 {
            self.start_stroke(now);
            return;
        }
        let speed = self.turned.abs() / seconds;
        let pacing = if speed < SLOW {
            (speed - SLOWEST) / (SLOW - SLOWEST)
        } else {
            (FASTEST - speed) / (FASTEST - FAST)
        };
        let change = if self.pace.is_nan() || speed <= 0.0 {
            0.0
        } else {
            (speed / self.pace).ln().abs()
        };
        let steady = 1.0 - (change - 0.2).max(0.0) / 0.9;
        let one_way = !self.shook && (self.way == 0.0 || self.turned.signum() == self.way);
        let quality = if one_way {
            pacing.clamp(0.0, 1.0) * steady.clamp(0.0, 1.0) * (self.wideness / self.steps as f32)
        } else {
            0.0
        };
        if cooking {
            let worth = (self.open as f32).min(MOST * (quality / ENOUGH).min(1.0));
            self.stars = if worth > self.stars {
                worth.min(self.stars + RISE * seconds)
            } else {
                worth.max(self.stars - FALL * seconds)
            };
        }
        if self.turned.abs() > 0.1 {
            self.way = self.turned.signum();
        }
        self.pace = if self.pace.is_nan() {
            speed
        } else {
            self.pace + (speed - self.pace) * 0.4
        };
        self.start_stroke(now);
    }

    fn start_stroke(&mut self, now: f64) {
        self.window_start = now;
        self.turned = 0.0;
        self.wideness = 0.0;
        self.steps = 0;
        self.shook = false;
    }
}
