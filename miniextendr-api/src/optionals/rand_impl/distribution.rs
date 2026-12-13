use super::{RDistributionOps, RngGuard};
use rand_distr::{Distribution, Exp, ExpError, Normal, NormalError, Poisson, PoissonError};

/// A distribution that draws from R's seeded stream through [`RDistributionOps`].
///
/// [`RngGuard::distribution`] accepts any `rand_distr` distribution. The
/// [`normal`](Self::normal), [`exponential`](Self::exponential) and
/// [`poisson`](Self::poisson) constructors also retain theoretical summaries.
/// Reading them consumes no draws.
///
/// All draws share the guard's current RNG state on R's main thread.
/// R's `set.seed()` controls the stream, but `rand_distr` uses its own
/// sampling algorithms so the values can differ from R's `rnorm()` and peers.
///
/// ```
/// use miniextendr_api::{RDistributionOps, RngGuard, rand_distr::Bernoulli};
/// use miniextendr_api::rand_impl::RDistribution;
///
/// fn draw(guard: &RngGuard) -> (Vec<bool>, Vec<f64>) {
///     let coin = guard.distribution(Bernoulli::new(0.25).unwrap());
///     let normal = RDistribution::normal(guard, 1.0, 2.0).unwrap();
///     assert_eq!(normal.variance(), Some(4.0));
///     (coin.sample_n(5), normal.sample_n(5))
/// }
/// ```
#[derive(Debug)]
pub struct RDistribution<'g, D> {
    guard: &'g RngGuard,
    distribution: D,
    moments: Option<Moments>,
}

// Keep the scale separately so squaring it can overflow or underflow
// without compromising the standard deviation.
#[derive(Clone, Copy, Debug)]
struct Moments {
    mean: f64,
    variance: f64,
    std_dev: f64,
}

impl RngGuard {
    /// Sample an owned or borrowed [`Distribution<T>`](Distribution)
    /// with [`RDistributionOps`] while this guard holds R's RNG state.
    ///
    /// This generic adapter returns `None` for all summaries because
    /// [`Distribution`] exposes only sampling. Use a named [`RDistribution`]
    /// constructor when you need theoretical summaries.
    pub fn distribution<D>(&self, distribution: D) -> RDistribution<'_, D> {
        RDistribution {
            guard: self,
            distribution,
            moments: None,
        }
    }
}

impl<'g> RDistribution<'g, Normal<f64>> {
    /// Construct a [`Normal`] with the given mean and scale. Like
    /// [`Normal::new`], this accepts a finite negative scale. The standard
    /// deviation is its absolute value.
    pub fn normal(guard: &'g RngGuard, mean: f64, scale: f64) -> Result<Self, NormalError> {
        Ok(Self {
            guard,
            distribution: Normal::new(mean, scale)?,
            moments: Some(Moments {
                mean,
                variance: scale * scale,
                std_dev: scale.abs(),
            }),
        })
    }
}

impl<'g> RDistribution<'g, Exp<f64>> {
    /// Construct an [`Exp`] with the given rate. Its mean and standard
    /// deviation are both `1 / rate`, infinite for a rate of positive zero.
    pub fn exponential(guard: &'g RngGuard, rate: f64) -> Result<Self, ExpError> {
        let mean = rate.recip();
        Ok(Self {
            guard,
            distribution: Exp::new(rate)?,
            moments: Some(Moments {
                mean,
                variance: mean * mean,
                std_dev: mean,
            }),
        })
    }
}

impl<'g> RDistribution<'g, Poisson<f64>> {
    /// Construct a [`Poisson`] with mean and variance equal to `lambda`.
    pub fn poisson(guard: &'g RngGuard, lambda: f64) -> Result<Self, PoissonError> {
        Ok(Self {
            guard,
            distribution: Poisson::new(lambda)?,
            moments: Some(Moments {
                mean: lambda,
                variance: lambda,
                std_dev: lambda.sqrt(),
            }),
        })
    }
}

impl<D: Distribution<T>, T> RDistributionOps<T> for RDistribution<'_, D> {
    fn sample(&self) -> T {
        self.distribution.sample(&mut self.guard.rng())
    }

    fn mean(&self) -> Option<f64> {
        self.moments.map(|m| m.mean)
    }

    fn variance(&self) -> Option<f64> {
        self.moments.map(|m| m.variance)
    }

    fn std_dev(&self) -> Option<f64> {
        self.moments.map(|m| m.std_dev)
    }
}
