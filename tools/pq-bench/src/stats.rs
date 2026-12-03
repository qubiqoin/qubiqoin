//! Summary statistics over raw timing samples.

/// Summary of one measured operation. All values use the unit of the samples
/// that were passed in (microseconds everywhere in this program).
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub iterations: usize,
    pub min: f64,
    pub p50: f64,
    pub p95: f64,
    pub p99: f64,
    pub max: f64,
    pub mean: f64,
    pub total: f64,
}

/// Summarises `samples`. Returns `None` for an empty slice: there is nothing
/// honest to report about zero measurements.
pub fn summarize(samples: &[f64]) -> Option<Summary> {
    if samples.is_empty() {
        return None;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let total: f64 = sorted.iter().sum();
    Some(Summary {
        iterations: sorted.len(),
        min: sorted[0],
        p50: nearest_rank(&sorted, 50),
        p95: nearest_rank(&sorted, 95),
        p99: nearest_rank(&sorted, 99),
        max: sorted[sorted.len() - 1],
        mean: total / sorted.len() as f64,
        total,
    })
}

/// Nearest-rank percentile: the smallest sample such that at least `percent`
/// percent of all samples are less than or equal to it. No interpolation, so
/// every reported value is a value that was actually measured.
///
/// `sorted` must be non-empty and ascending.
pub fn nearest_rank(sorted: &[f64], percent: usize) -> f64 {
    let n = sorted.len();
    let rank = (percent * n).div_ceil(100).clamp(1, n);
    sorted[rank - 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_input_has_no_summary() {
        assert_eq!(summarize(&[]), None);
    }

    #[test]
    fn single_sample() {
        let s = summarize(&[7.0]).unwrap();
        assert_eq!(s.iterations, 1);
        assert_eq!(
            (s.min, s.p50, s.p95, s.p99, s.max, s.mean),
            (7.0, 7.0, 7.0, 7.0, 7.0, 7.0)
        );
    }

    #[test]
    fn nearest_rank_on_one_to_hundred() {
        // Unsorted on purpose.
        let samples: Vec<f64> = (1..=100).rev().map(f64::from).collect();
        let s = summarize(&samples).unwrap();
        assert_eq!(s.min, 1.0);
        assert_eq!(s.p50, 50.0);
        assert_eq!(s.p95, 95.0);
        assert_eq!(s.p99, 99.0);
        assert_eq!(s.max, 100.0);
        assert_eq!(s.mean, 50.5);
        assert_eq!(s.total, 5050.0);
    }

    #[test]
    fn small_sample_percentiles_are_real_samples() {
        // With 40 samples p95 is the 38th and p99 is the 40th (the maximum).
        let samples: Vec<f64> = (1..=40).map(f64::from).collect();
        let s = summarize(&samples).unwrap();
        assert_eq!(s.p50, 20.0);
        assert_eq!(s.p95, 38.0);
        assert_eq!(s.p99, 40.0);
    }

    #[test]
    fn median_of_five_is_the_middle_value() {
        let mut v = [5.0, 1.0, 4.0, 2.0, 3.0];
        v.sort_by(f64::total_cmp);
        assert_eq!(nearest_rank(&v, 50), 3.0);
    }
}
