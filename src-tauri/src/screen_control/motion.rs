//! How a calm hand moves a mouse: it starts slowly, is fast in the middle, slows down
//! before the target, and goes almost straight. Slow enough for the user to follow.

use std::time::Duration;

type Point = (i32, i32);

/// Between two points. Faster than any screen draws.
pub const STEP: Duration = Duration::from_millis(8);
const SHORTEST: f64 = 150.0;
const LONGEST: f64 = 700.0;
/// How far the way bends, of its length, and in pixels at most.
const BEND: f64 = 0.02;
const MOST_BEND: f64 = 12.0;

/// In milliseconds. A longer way takes longer, but not as much longer (Fitts's law).
fn time(distance: f64) -> f64 {
    (80.0 * (1.0 + distance / 6.0).log2()).clamp(SHORTEST, LONGEST)
}

/// Every point on the way, the target last. Empty when it is there already.
pub fn path(from: Point, to: Point) -> Vec<Point> {
    if from == to {
        return vec![];
    }
    let (across, down) = (f64::from(to.0 - from.0), f64::from(to.1 - from.1));
    let distance = across.hypot(down);
    let steps = (time(distance) / STEP.as_millis() as f64).ceil() as u32;
    // Always upwards, as around an elbow, so no way bends unlike the one before it.
    let side = if across < 0.0 { 1.0 } else { -1.0 };
    let bend = side * (distance * BEND).min(MOST_BEND) / distance;
    let mut points: Vec<Point> = (1..steps)
        .map(|step| {
            let t = f64::from(step) / f64::from(steps);
            // The least jerk, which is how an arm moves.
            let along = t.powi(3) * (10.0 - 15.0 * t + 6.0 * t * t);
            let aside = bend * (std::f64::consts::PI * along).sin();
            (
                from.0 + (across * along - down * aside).round() as i32,
                from.1 + (down * along + across * aside).round() as i32,
            )
        })
        .collect();
    points.push(to);
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_arrives_without_a_jump_slowly_at_both_ends() {
        for (from, to) in [((100, 900), (1800, 60)), ((-500, 10), (-520, 40))] {
            let points = path(from, to);
            assert_eq!(points.last(), Some(&to));
            let mut last = from;
            let lengths: Vec<f64> = points
                .iter()
                .map(|&point| {
                    let (x, y) = (point.0 - last.0, point.1 - last.1);
                    last = point;
                    f64::from(x).hypot(f64::from(y))
                })
                .collect();
            let whole = f64::from(to.0 - from.0).hypot(f64::from(to.1 - from.1));
            let longest = lengths.iter().copied().fold(0.0, f64::max);
            assert!(longest < whole * 0.15, "{longest} of {whole}");
            assert!(lengths[0] < longest / 2.0 + 1.0);
            assert!(lengths[lengths.len() - 1] < longest / 2.0 + 1.0);
        }
        assert!(path((5, 5), (5, 5)).is_empty());
    }
}
