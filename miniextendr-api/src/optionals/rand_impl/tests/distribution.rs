use super::{RDistribution, RDistributionOps};
use crate::tests::with_r_thread;
use crate::{RngGuard, with_rng};
use rand_distr::{Bernoulli, Distribution, Normal};

fn split_draws<T>(guard: &RngGuard, dist: &impl Distribution<T>) -> Vec<T> {
    let sampler = guard.distribution(dist);
    let mut draws = vec![sampler.sample()];
    draws.extend(sampler.sample_n(4));
    draws.extend(sampler.sample_vec(3));
    draws
}

#[test]
fn borrowed_distribution_and_direct_draws_share_the_seeded_stream() {
    with_r_thread(|| {
        let dist = Bernoulli::new(0.25).unwrap();
        crate::r_str!("set.seed(17)").unwrap();
        let expected = with_rng(|guard| {
            guard.unif_rand();
            dist.sample_iter(guard.rng()).take(8).collect::<Vec<_>>()
        });
        let next = with_rng(RngGuard::unif_rand);

        crate::r_str!("set.seed(17)").unwrap();
        let draws = with_rng(|guard| {
            guard.unif_rand();
            split_draws(guard, &dist)
        });
        assert_eq!(draws, expected);
        assert_eq!(with_rng(RngGuard::unif_rand), next);
    });
}

#[test]
fn empty_batches_and_summaries_leave_the_next_draw_untouched() {
    with_r_thread(|| {
        crate::r_str!("set.seed(42)").unwrap();
        let normal = Normal::new(5.0, -3.0).unwrap();
        let first = with_rng(|guard| normal.sample(&mut guard.rng()));

        crate::r_str!("set.seed(42)").unwrap();
        with_rng(|guard| {
            let generic = guard.distribution(normal);
            assert_eq!(generic.mean(), None);
            assert_eq!(generic.variance(), None);
            assert_eq!(generic.std_dev(), None);
            assert!(generic.sample_n(0).is_empty());
            assert!(generic.sample_vec(-1).is_empty());

            let sampler = RDistribution::normal(guard, 5.0, -3.0).unwrap();
            assert_eq!(sampler.mean(), Some(5.0));
            assert_eq!(sampler.variance(), Some(9.0));
            assert_eq!(sampler.std_dev(), Some(3.0));
            assert_eq!(sampler.sample(), first);
        });
    });
}

#[test]
fn named_constructors_preserve_parameters_and_upstream_errors() {
    with_r_thread(|| {
        with_rng(|guard| {
            let exp = RDistribution::exponential(guard, 2.0).unwrap();
            assert_eq!(exp.mean(), Some(0.5));
            assert_eq!(exp.variance(), Some(0.25));
            assert_eq!(exp.std_dev(), Some(0.5));
            let poisson = RDistribution::poisson(guard, 9.0).unwrap();
            assert_eq!(poisson.mean(), Some(9.0));
            assert_eq!(poisson.variance(), Some(9.0));
            assert_eq!(poisson.std_dev(), Some(3.0));

            let tiny = RDistribution::normal(guard, 0.0, 1e-200).unwrap();
            assert_eq!(tiny.std_dev(), Some(1e-200));
            let wide = RDistribution::exponential(guard, 1e-200).unwrap();
            assert_eq!(wide.std_dev(), Some(1e200));
            let zero = RDistribution::exponential(guard, 0.0).unwrap();
            assert_eq!(zero.mean(), Some(f64::INFINITY));

            assert!(RDistribution::normal(guard, 0.0, f64::NAN).is_err());
            assert!(RDistribution::exponential(guard, -1.0).is_err());
            assert!(RDistribution::poisson(guard, 0.0).is_err());
        });
    });
}
