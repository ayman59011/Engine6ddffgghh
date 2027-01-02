//! A smooth line through points, for changing brightness and colours.

/// Points as [from, to], both 0 to 1, from left to right. None is a straight line that changes nothing.
pub type Curve = Vec<[f32; 2]>;

pub const MOST: usize = 8;
/// The least distance between two points.
pub const GAP: f32 = 0.01;

pub fn check(points: &[[f32; 2]]) -> Result<(), String> {
    let fits = |p: &[f32; 2]| p.iter().all(|v| (0.0..=1.0).contains(v));
    if points.len() == 1 || points.len() > MOST || !points.iter().all(fits) {
        return Err(format!("a curve has 2 to {MOST} points from 0 to 1, or none"));
    }
    if points.windows(2).any(|w| w[1][0] - w[0][0] < GAP * 0.9) {
        return Err("the points of a curve must be in order and apart".into());
    }
    Ok(())
}

/// Height of the line at `x`. Between two points it never goes above or below both of them.
pub fn at(points: &[[f32; 2]], x: f32) -> f32 {
    let (Some(first), Some(last)) = (points.first(), points.last()) else { return x };
    if x <= first[0] {
        return first[1];
    }
    if x >= last[0] {
        return last[1];
    }
    let i = points.partition_point(|p| p[0] <= x) - 1;
    let slope = |i: usize| (points[i + 1][1] - points[i][1]) / (points[i + 1][0] - points[i][0]);
    // The steepness at a point: between its two sides, flat at a peak, and gentle enough not to overshoot.
    let steep = |i: usize| {
        if i == 0 {
            return slope(0);
        }
        if i == points.len() - 1 {
            return slope(i - 1);
        }
        let (a, b) = (slope(i - 1), slope(i));
        if a * b <= 0.0 {
            0.0
        } else {
            2.0 * a * b / (a + b)
        }
    };
    let (a, b) = (points[i], points[i + 1]);
    let wide = b[0] - a[0];
    let t = (x - a[0]) / wide;
    let (t2, t3) = (t * t, t * t * t);
    a[1] * (2.0 * t3 - 3.0 * t2 + 1.0)
        + steep(i) * wide * (t3 - 2.0 * t2 + t)
        + b[1] * (3.0 * t2 - 2.0 * t3)
        + steep(i + 1) * wide * (t3 - t2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_meets_its_points_and_never_overshoots() {
        assert_eq!(at(&[], 0.3), 0.3);
        let straight = [[0.0, 0.0], [0.4, 0.4], [1.0, 1.0]];
        let bent = [[0.1, 0.0], [0.3, 0.8], [0.35, 0.82], [0.7, 0.2], [1.0, 1.0]];
        for i in 0..=200 {
            let x = i as f32 / 200.0;
            assert!((at(&straight, x) - x).abs() < 1e-5);
            let y = at(&bent, x);
            let pair = bent.windows(2).find(|w| x >= w[0][0] && x <= w[1][0]);
            let (lo, hi) = pair.map_or((0.0, 0.0), |w| (w[0][1].min(w[1][1]), w[0][1].max(w[1][1])));
            assert!(y >= lo - 1e-4 && y <= hi + 1e-4, "{x}: {y}");
        }
        bent.iter().for_each(|p| assert!((at(&bent, p[0]) - p[1]).abs() < 1e-5));
    }

    #[test]
    fn bad_curves_are_refused() {
        assert!(check(&[]).is_ok() && check(&[[0.0, 1.0], [1.0, 0.0]]).is_ok());
        for bad in
            [vec![[0.5, 0.5]], vec![[0.5, 0.0], [0.2, 1.0]], vec![[0.0, 0.0], [1.0, 1.2]], vec![[0.0, f32::NAN]; 2]]
        {
            assert!(check(&bad).is_err(), "{bad:?}");
        }
    }
}
