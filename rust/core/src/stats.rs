//! The statistics, kept apart so the leak logic reads plainly. A result is a
//! number per game (1, 0.5 or 0, or that minus the rating prediction), so
//! "does this group do worse than that one?" is a Welch z-test on two means.

/// Mean and sample variance, with a floor on the variance: a perfect 10/10
/// streak still has uncertainty.
pub fn mean_var(v: &[f64]) -> (f64, f64) {
    let n = v.len() as f64;
    if v.is_empty() {
        return (0.0, 0.0);
    }
    let m = v.iter().sum::<f64>() / n;
    if v.len() < 2 {
        return (m, 0.25);
    }
    (m, (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (n - 1.0)).max(0.01))
}

pub fn two_sided_p(z: f64) -> f64 {
    libm::erfc(z.abs() / std::f64::consts::SQRT_2)
}

/// Rounds the way the numbers are shown, to one decimal.
pub fn r1(x: f64) -> f64 {
    format!("{x:.1}").parse().unwrap_or(x)
}
pub fn round_to(x: f64, digits: usize) -> f64 {
    format!("{x:.digits$}").parse().unwrap_or(x)
}

pub struct Compared {
    /// Mean of `a` minus mean of `b`, in percentage points.
    pub delta_pts: f64,
    pub z: f64,
    pub p: f64,
    pub se: f64,
    /// Points group `a` dropped next to scoring at group `b`'s rate.
    pub points_lost: f64,
}

pub fn compare(a: &[f64], b: &[f64]) -> Option<Compared> {
    if a.len() < 2 || b.len() < 2 {
        return None;
    }
    let ((ma, va), (mb, vb)) = (mean_var(a), mean_var(b));
    let se = (va / a.len() as f64 + vb / b.len() as f64).sqrt();
    let z = (ma - mb) / se;
    Some(Compared {
        delta_pts: r1(100.0 * (ma - mb)),
        z: round_to(z, 2),
        p: round_to(two_sided_p(z), 4),
        se,
        points_lost: r1((mb - ma) * a.len() as f64),
    })
}

/// (mean, z) for "is the mean of these different from zero?"
pub fn one_sample(v: &[f64]) -> Option<(f64, f64)> {
    if v.len() < 2 {
        return None;
    }
    let (m, var) = mean_var(v);
    Some((m, round_to(m / (var / v.len() as f64).sqrt(), 2)))
}

/// Which tests are findings at false-discovery rate `q`. Testing a dozen
/// openings at p < 0.05 each would flag one by luck about half the time.
pub fn benjamini_hochberg(p: &[f64], q: f64) -> Vec<bool> {
    let mut order: Vec<usize> = (0..p.len()).collect();
    order.sort_by(|&a, &b| p[a].total_cmp(&p[b]));
    let cutoff = order.iter().enumerate()
        .filter(|(rank, &i)| p[i] <= (rank + 1) as f64 / p.len() as f64 * q)
        .map(|(rank, _)| rank + 1).max().unwrap_or(0);
    let mut keep = vec![false; p.len()];
    for &i in &order[..cutoff] {
        keep[i] = true;
    }
    keep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_and_fdr() {
        let a: Vec<f64> = [vec![0.0; 30], vec![1.0; 10]].concat();
        let b: Vec<f64> = [vec![1.0; 30], vec![0.0; 10]].concat();
        let r = compare(&a, &b).unwrap();
        assert_eq!((r.delta_pts, r.points_lost), (-50.0, 20.0));
        assert!(r.z < -4.0);
        assert_eq!(benjamini_hochberg(&[0.001, 0.2, 0.03, 0.5], 0.10), [true, false, true, false]);
        assert_eq!(benjamini_hochberg(&[0.01, 0.02, 0.03, 0.04], 0.10), [true; 4]);
    }
}
