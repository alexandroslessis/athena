use crate::base::Provider;
use crate::errors::ProviderError;
use async_trait::async_trait;
use std::future::Future;
use std::time::Duration;

use tokio::time::sleep;

pub const DEFAULT_MAX_RETRIES: usize = 3;
pub const DEFAULT_INITIAL_RETRY_INTERVAL_MS: u64 = 1000;
pub const DEFAULT_BACKOFF_MULTIPLIER: f64 = 2.0;
pub const DEFAULT_MAX_RETRY_INTERVAL_MS: u64 = 30_000;

/// The longest Retry-After honored as a sleep: 600s covers
/// realistic provider rate-limit windows while rejecting pathological ones (a daily-limit 429
/// with `retry_after_seconds: 19919` would otherwise freeze the turn for hours per retry).
/// An hour or more is a daily quota (`fallback::is_daily_quota`) and is not retried at all.
pub const MAX_RETRY_WAIT_SECS: u64 = 600;

#[derive(Debug, Clone)]
pub struct RetryConfig {
    /// Maximum number of retry attempts
    pub max_retries: usize,
    /// Initial interval between retries in milliseconds
    pub initial_interval_ms: u64,
    /// Multiplier for backoff (exponential)
    pub backoff_multiplier: f64,
    /// Maximum interval between retries in milliseconds
    pub max_interval_ms: u64,
}

impl Default for RetryConfig {
    fn default() -> Self {
        Self {
            max_retries: DEFAULT_MAX_RETRIES,
            initial_interval_ms: DEFAULT_INITIAL_RETRY_INTERVAL_MS,
            backoff_multiplier: DEFAULT_BACKOFF_MULTIPLIER,
            max_interval_ms: DEFAULT_MAX_RETRY_INTERVAL_MS,
        }
    }
}

impl RetryConfig {
    pub fn new(
        max_retries: usize,
        initial_interval_ms: u64,
        backoff_multiplier: f64,
        max_interval_ms: u64,
    ) -> Self {
        Self {
            max_retries,
            initial_interval_ms,
            backoff_multiplier,
            max_interval_ms,
        }
    }

    pub fn max_retries(&self) -> usize {
        self.max_retries
    }

    pub fn delay_for_attempt(&self, attempt: usize) -> Duration {
        if attempt == 0 {
            return Duration::from_millis(0);
        }

        let exponent = (attempt - 1) as u32;
        let base_delay_ms = (self.initial_interval_ms as f64
            * self.backoff_multiplier.powi(exponent as i32)) as u64;

        let capped_delay_ms = std::cmp::min(base_delay_ms, self.max_interval_ms);

        let jitter_factor_to_avoid_thundering_herd = 0.8 + (rand::random::<f64>() * 0.4);
        let jitter_delay_ms =
            (capped_delay_ms as f64 * jitter_factor_to_avoid_thundering_herd) as u64;

        Duration::from_millis(jitter_delay_ms)
    }
}

/// Quota 429s a retry cannot fix within the turn (the `_USAGE_LIMIT_MESSAGE_TOKENS` and
/// `usage_limit_reached` reason, plus OpenRouter's per-account shape): a daily/monthly request
/// limit is reached and the reset is hours away — retrying sleeps out the Retry-After and the
/// turn's timer runs the whole time, instead of ending with the error the chat shows.
const USAGE_LIMIT_MARKERS: &[&str] = &[
    "usage limit reached",
    "usage limit has been reached",
    "usage_limit_reached",
    "request limit reached",
    // Daily quotas worded by the day (OpenRouter's free tier: "free-models-per-day", Groq's
    // "tokens per day (TPD)", "daily request limit"): backend v2 Phase 12 switches provider on
    // these, so they must not be slept out first.
    "per-day",
    "per day",
    "daily request limit",
    "daily limit",
];

/// True when a rate-limit error says a request/usage limit is reached (a daily or monthly
/// quota): retrying unchanged reproduces it. `should_retry` and the error card's Retry action
/// (hidden for these) share this classification.
pub fn is_usage_limit(message: &str) -> bool {
    let lower = message.to_lowercase();
    USAGE_LIMIT_MARKERS
        .iter()
        .any(|marker| lower.contains(marker))
}

/// Whether the same request may work on a later try (athena, CP11.14; the errors Zed retries): a
/// rate limit, an overloaded or failing server, a timeout, a connection that dropped, a stream
/// that broke or ended early. Not one: a wrong key, an unknown model, a refused or too long
/// request, a used-up quota or credit; the next try would give the same answer.
///
/// This decides for every retry: the turn's (`athena_agent::retry`) and a side job's
/// ([`ProviderRetry`]).
pub fn should_retry(error: &ProviderError) -> bool {
    /// A server answers some refusals with a 500, or in the stream without a status.
    fn passes(details: &str) -> bool {
        !is_usage_limit(details)
            && !crate::fallback::is_model_not_found(details)
            && !crate::http_status::is_context_length_exceeded_message(details)
    }
    match error {
        ProviderError::RateLimitExceeded {
            details,
            retry_delay,
        } => !crate::fallback::is_daily_quota(details, *retry_delay),
        ProviderError::Overloaded {
            details,
            retry_delay,
        } => *retry_delay < crate::fallback::QUOTA_RETRY_AFTER && passes(details),
        ProviderError::ServerError(details) => passes(details),
        ProviderError::NetworkError(_) => true,
        _ => false,
    }
}

/// The first wait of an agent loop's retry; each later one is twice the last, up to
/// [`MAX_TURN_WAIT_FACTOR`] times this. Longer than a side job's: the user sees it count down.
const TURN_WAIT_MS: u64 = 5_000;
const MAX_TURN_WAIT_FACTOR: u64 = 8;
static TURN_WAIT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(TURN_WAIT_MS);

/// Tests only: the first computed wait of this process, so that a test does not sit it out.
#[doc(hidden)]
pub fn set_turn_wait_for_tests(first: Duration) {
    TURN_WAIT.store(
        first.as_millis() as u64,
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// How long an agent loop waits before retry `attempt` (from 1) of a request that failed with
/// `error`: what the server asks for, else 5, 10, 20, 40, 40... seconds and up to a tenth more,
/// so that the subagents of one failing provider do not all come back at once.
pub fn turn_wait(error: &ProviderError, attempt: usize) -> Duration {
    requested_wait(error).unwrap_or_else(|| {
        let first = TURN_WAIT.load(std::sync::atomic::Ordering::Relaxed);
        let factor = 1u64 << attempt.saturating_sub(1).min(MAX_TURN_WAIT_FACTOR.ilog2() as usize);
        Duration::from_millis(first * factor).mul_f64(1. + rand::random::<f64>() * 0.1)
    })
}

/// How long the server asks to wait before the next try, up to [`MAX_RETRY_WAIT_SECS`]. It wins
/// over a computed wait, shorter or longer.
pub fn requested_wait(error: &ProviderError) -> Option<Duration> {
    match error {
        ProviderError::RateLimitExceeded { retry_delay, .. } => *retry_delay,
        ProviderError::Overloaded { retry_delay, .. } => Some(*retry_delay),
        _ => None,
    }
    .map(|hint| hint.min(Duration::from_secs(MAX_RETRY_WAIT_SECS)))
}

/// Trait for retry functionality to keep Provider dyn-compatible. athena (CP11.14): only
/// [`Provider::complete`], a side job's whole request, retries here; the requests of an agent loop
/// are retried by the loop (`athena_agent::retry`), so that two limits never multiply.
///
/// All `Provider` implementors get this via the blanket impl below.
#[async_trait]
pub trait ProviderRetry {
    fn retry_config(&self) -> RetryConfig {
        RetryConfig::default()
    }

    async fn with_retry<F, Fut, T>(&self, operation: F) -> Result<T, ProviderError>
    where
        F: Fn() -> Fut + Send,
        Fut: Future<Output = Result<T, ProviderError>> + Send,
        T: Send,
    {
        self.with_retry_config(operation, self.retry_config()).await
    }

    async fn with_retry_config<F, Fut, T>(
        &self,
        operation: F,
        config: RetryConfig,
    ) -> Result<T, ProviderError>
    where
        F: Fn() -> Fut + Send,
        Fut: Future<Output = Result<T, ProviderError>> + Send,
        T: Send;
}

#[async_trait]
impl<P: Provider> ProviderRetry for P {
    fn retry_config(&self) -> RetryConfig {
        Provider::retry_config(self)
    }

    async fn with_retry_config<F, Fut, T>(
        &self,
        operation: F,
        config: RetryConfig,
    ) -> Result<T, ProviderError>
    where
        F: Fn() -> Fut + Send,
        Fut: Future<Output = Result<T, ProviderError>> + Send,
        T: Send,
    {
        let mut attempts = 0;
        let mut auth_retried = false;

        loop {
            return match operation().await {
                Ok(result) => Ok(result),
                Err(error) => {
                    // Auth retry is separate from transient-error retries: we get
                    // at most 1 credential refresh, independent of max_retries.
                    if matches!(error, ProviderError::Authentication(_)) && !auth_retried {
                        auth_retried = true;
                        match self.refresh_credentials().await {
                            Ok(()) => {
                                tracing::warn!(
                                    "Credentials refreshed after auth error, retrying: {:?}",
                                    error
                                );
                                continue;
                            }
                            Err(refresh_err) => {
                                tracing::warn!(
                                    "Credential refresh failed, returning original auth error: {:?}",
                                    refresh_err
                                );
                            }
                        }
                    }

                    if should_retry(&error) && attempts < config.max_retries {
                        attempts += 1;
                        tracing::warn!(
                            "Request failed, retrying ({}/{}): {:?}",
                            attempts,
                            config.max_retries,
                            error
                        );

                        let delay = requested_wait(&error)
                            .unwrap_or_else(|| config.delay_for_attempt(attempts));

                        let skip_backoff = std::env::var("ATHENA_PROVIDER_SKIP_BACKOFF")
                            .unwrap_or_default()
                            .parse::<bool>()
                            .unwrap_or(false);

                        if skip_backoff {
                            tracing::info!("Skipping backoff due to ATHENA_PROVIDER_SKIP_BACKOFF");
                        } else {
                            tracing::info!("Backing off for {:?} before retry", delay);
                            sleep(delay).await;
                        }
                        continue;
                    }

                    Err(error)
                }
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turns_waits_double_up_to_a_limit_and_a_servers_hint_wins() {
        let error = ProviderError::ServerError("boom".into());
        for (attempt, seconds) in [(1, 5.), (2, 10.), (3, 20.), (4, 40.), (5, 40.), (10, 40.)] {
            let wait = turn_wait(&error, attempt).as_secs_f64();
            assert!(wait >= seconds && wait <= seconds * 1.1, "{attempt}: {wait}");
        }
        for (hint, wait) in [(1, 1), (90, 90), (1800, 600)] {
            let error = ProviderError::RateLimitExceeded {
                details: "slow down".into(),
                retry_delay: Some(Duration::from_secs(hint)),
            };
            assert_eq!(turn_wait(&error, 3), Duration::from_secs(wait));
        }
    }

    fn from_status(status: u16, message: &str) -> ProviderError {
        crate::http_status::map_http_error(
            reqwest::StatusCode::from_u16(status).unwrap(),
            Some(serde_json::json!({"error": {"message": message}})),
            "https://provider.test/v1/chat/completions",
            None,
        )
    }

    #[test]
    fn a_failure_of_the_moment_is_retried() {
        for status in [408, 425, 429, 500, 502, 503, 504, 529] {
            let error = from_status(status, "please try again");
            assert!(should_retry(&error), "{status}: {error:?}");
        }
        for error in [
            ProviderError::NetworkError("connection refused".into()),
            ProviderError::stream_decode_error("bad chunk"),
            ProviderError::stream_cut(None),
            ProviderError::RateLimitExceeded {
                details: "please try again in 1s".into(),
                retry_delay: Some(Duration::from_secs(1)),
            },
            ProviderError::Overloaded {
                details: "overloaded".into(),
                retry_delay: Duration::from_secs(20),
            },
        ] {
            assert!(should_retry(&error), "{error:?}");
        }
    }

    #[test]
    fn a_refused_request_is_not_retried() {
        for (status, message) in [
            (401, "Invalid API key"),
            (403, "Forbidden"),
            (402, "Insufficient credits"),
            (404, "model \"m\" not found, try pulling it first"),
            (400, "acme/x is not a valid model ID"),
            (400, "messages: field required"),
            (400, "upstream hiccup"),
            (400, "Invalid `signature` in `thinking` block."),
            (422, "temperature must be below 2"),
            (413, "Request entity too large"),
            (400, "This model's maximum context length is 8192 tokens"),
            // Servers that answer a refusal with a 500.
            (500, "the prompt is too long for the context window"),
            (500, "model \"m\" not found"),
        ] {
            let error = from_status(status, message);
            assert!(!should_retry(&error), "{status} {message}: {error:?}");
        }
        assert!(!should_retry(&ProviderError::Refusal {
            details: "policy".into(),
            category: None,
        }));
    }

    #[test]
    fn a_used_up_quota_is_not_retried() {
        // OpenRouter's per-account daily limit: the reset is hours away, so a retry would sleep
        // out the Retry-After instead of ending the turn with the error the chat shows.
        for (details, retry_delay) in [
            (
                "user daily request limit reached (800 of 800). Retry after 19919 seconds.",
                Some(Duration::from_secs(19919)),
            ),
            ("usage limit reached for this model", None),
            ("the usage limit has been reached", None),
            ("user monthly request limit reached (100 of 100)", None),
            ("error code 429: usage_limit_reached", None),
            ("Too many requests", Some(Duration::from_secs(3600))),
        ] {
            let error = ProviderError::RateLimitExceeded {
                details: details.into(),
                retry_delay,
            };
            assert!(!should_retry(&error), "retried: {details}");
        }
        // A server that is back in an hour or more is not waited for either.
        assert!(!should_retry(&ProviderError::Overloaded {
            details: "maintenance".into(),
            retry_delay: Duration::from_secs(3600),
        }));
    }

    struct NoProvider;

    #[async_trait]
    impl Provider for NoProvider {
        fn get_name(&self) -> &str {
            "none"
        }

        async fn stream(
            &self,
            _model_config: &crate::model::ModelConfig,
            _system: &str,
            _messages: &[std::sync::Arc<crate::conversation::message::Message>],
            _tools: &[rmcp::model::Tool],
        ) -> Result<crate::base::MessageStream, ProviderError> {
            unimplemented!()
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_provider_retry_loop_sleeps_at_most_the_retry_wait_cap() {
        // A half-hour hint (below the hour that marks a daily quota, which is not retried at
        // all) degrades to the cap.
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let start = tokio::time::Instant::now();
        let result = NoProvider
            .with_retry(|| async {
                if calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                    Err(ProviderError::RateLimitExceeded {
                        details: "too many requests".into(),
                        retry_delay: Some(Duration::from_secs(1800)),
                    })
                } else {
                    Ok(())
                }
            })
            .await;
        assert!(result.is_ok());
        let slept = start.elapsed();
        assert!(
            slept >= Duration::from_secs(MAX_RETRY_WAIT_SECS)
                && slept < Duration::from_secs(MAX_RETRY_WAIT_SECS + 1),
            "slept {slept:?}"
        );
        // A short hint is honored as given, shorter than a computed wait too.
        for error in [
            ProviderError::RateLimitExceeded {
                details: String::new(),
                retry_delay: Some(Duration::from_secs(2)),
            },
            ProviderError::Overloaded {
                details: String::new(),
                retry_delay: Duration::from_secs(2),
            },
        ] {
            assert_eq!(requested_wait(&error), Some(Duration::from_secs(2)));
        }
        assert_eq!(
            requested_wait(&ProviderError::ServerError("x".into())),
            None
        );
    }
}
