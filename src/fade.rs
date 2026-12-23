use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub struct Fade {
    start: Instant,
    end: Instant,
    from: f64,
    target: f64,
}
impl Fade {
    pub fn step(previous: Option<Self>, current: f64, target: i32, now: Instant) -> Self {
        let from = previous.map_or(current, |f| f.value(now));
        let end = previous.map_or(now, |f| f.end.max(now)) + Duration::from_secs(1);
        Self {
            start: now,
            end,
            from,
            target: target.into(),
        }
    }
    pub fn value(self, now: Instant) -> f64 {
        if now >= self.end {
            return self.target;
        }
        let fraction = now.duration_since(self.start).as_secs_f64()
            / self.end.duration_since(self.start).as_secs_f64();
        self.from + (self.target - self.from) * fraction
    }
    pub fn done(self, now: Instant) -> bool {
        now >= self.end
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stacked_and_reversed() {
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let first = Fade::step(None, 70., 75, t);
        assert_eq!(first.value(at(400)), 72.);
        assert_eq!(first.value(at(1000)), 75.);
        for target in [80, 70] {
            let second = Fade::step(Some(first), 72., target, at(400));
            assert_eq!(second.value(at(400)), 72.);
            assert_eq!(second.value(at(1200)), (72. + f64::from(target)) / 2.);
            assert!(!second.done(at(1999)));
            assert!(second.done(at(2000)));
            assert_eq!(second.value(at(2100)), f64::from(target));
        }
    }
}
