//! Sliding-window request rate limiting.

use dashmap::DashMap;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const DEFAULT_MAX_BUCKETS: usize = 10_000;
const PRUNE_INTERVAL_CHECKS: u64 = 256;

/// Environment-backed limits for the middleware's request buckets.
#[derive(Debug, Clone)]
pub struct RateLimitConfig {
    /// Requests allowed for general API traffic per window.
    pub general_limit: u32,
    /// Window size for general API traffic.
    pub general_window: Duration,
    /// Requests allowed for login attempts per window.
    pub login_limit: u32,
    /// Window size for login attempts.
    pub login_window: Duration,
    /// Requests allowed for AI endpoints per window.
    pub ai_limit: u32,
    /// Window size for AI endpoints.
    pub ai_window: Duration,
    /// Requests allowed for uploads and submissions per window.
    pub upload_limit: u32,
    /// Window size for uploads and submissions.
    pub upload_window: Duration,
}

impl RateLimitConfig {
    /// Builds rate-limit settings from environment variables with safe defaults.
    pub fn from_env() -> Self {
        let general_limit = env_u32("RATE_LIMIT_GENERAL_PER_MINUTE", 120);
        let login_limit = env_u32("RATE_LIMIT_LOGIN_PER_5_MIN", 20);
        let ai_limit = env_u32("RATE_LIMIT_AI_PER_MINUTE", 30);
        let upload_limit = env_u32("RATE_LIMIT_UPLOAD_PER_MINUTE", 20);

        Self {
            general_limit,
            general_window: Duration::from_secs(60),
            login_limit,
            login_window: Duration::from_secs(5 * 60),
            ai_limit,
            ai_window: Duration::from_secs(60),
            upload_limit,
            upload_window: Duration::from_secs(60),
        }
    }
}

/// In-memory sliding-window rate limiter keyed by bucket and client identity.
#[derive(Debug)]
pub struct RateLimiter {
    store: DashMap<String, (Duration, VecDeque<Instant>)>,
    max_buckets: usize,
    checks: AtomicU64,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl RateLimiter {
    /// Creates an empty limiter store bounded by `RATE_LIMIT_MAX_BUCKETS` (default `10_000`).
    pub fn new() -> Self {
        let max_buckets = env_usize("RATE_LIMIT_MAX_BUCKETS", DEFAULT_MAX_BUCKETS, 100);
        Self::with_max_buckets(max_buckets)
    }

    /// Creates an empty limiter store with an explicit bucket cap.
    pub fn with_max_buckets(max_buckets: usize) -> Self {
        Self {
            store: DashMap::new(),
            max_buckets: max_buckets.max(1),
            checks: AtomicU64::new(0),
        }
    }

    /// Returns the number of tracked bucket keys.
    pub fn len(&self) -> usize {
        self.store.len()
    }

    /// Returns `true` when no bucket keys are currently tracked.
    pub fn is_empty(&self) -> bool {
        self.store.is_empty()
    }

    /// Evicts bucket keys whose newest recorded timestamp has expired past their window.
    pub fn prune_expired(&self) -> usize {
        let now = Instant::now();
        let before = self.store.len();
        self.store.retain(|_, (window, timestamps)| {
            while let Some(front) = timestamps.front() {
                if now.duration_since(*front) > *window {
                    timestamps.pop_front();
                } else {
                    break;
                }
            }
            !timestamps.is_empty()
        });
        before.saturating_sub(self.store.len())
    }

    fn enforce_cap(&self) {
        if self.store.len() < self.max_buckets {
            return;
        }
        self.prune_expired();
        if self.store.len() < self.max_buckets {
            return;
        }
        // Evict up to 10% (at least 1) entries to keep memory strictly bounded under IP floods.
        let to_evict = (self.max_buckets / 10).max(1);
        let keys: Vec<String> = self
            .store
            .iter()
            .take(to_evict)
            .map(|entry| entry.key().clone())
            .collect();
        for key in keys {
            self.store.remove(&key);
        }
    }

    /// Returns `true` when a request fits inside the configured window.
    pub fn check(&self, key: &str, limit: u32, window: Duration) -> bool {
        let count = self.checks.fetch_add(1, Ordering::Relaxed);
        if count.is_multiple_of(PRUNE_INTERVAL_CHECKS) {
            self.prune_expired();
        }
        if !self.store.contains_key(key) && self.store.len() >= self.max_buckets {
            self.enforce_cap();
        }

        let now = Instant::now();
        let mut entry = self
            .store
            .entry(key.to_string())
            .or_insert_with(|| (window, VecDeque::new()));
        entry.0 = window;
        while let Some(front) = entry.1.front() {
            if now.duration_since(*front) > window {
                entry.1.pop_front();
            } else {
                break;
            }
        }
        if entry.1.len() >= limit as usize {
            return false;
        }
        entry.1.push_back(now);
        true
    }
}

fn env_u32(key: &str, default: u32) -> u32 {
    std::env::var(key)
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(default)
}

fn env_usize(key: &str, default: usize, min: usize) -> usize {
    std::env::var(key)
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(default)
        .max(min)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_blocks_when_limit_reached() {
        let limiter = RateLimiter::new();
        let key = "login:127.0.0.1";
        let window = Duration::from_secs(60);

        assert!(limiter.check(key, 1, window));
        assert!(!limiter.check(key, 1, window));
    }

    #[tokio::test]
    async fn check_allows_after_window_expires() {
        let limiter = RateLimiter::new();
        let key = "ai:127.0.0.1";
        let window = Duration::from_millis(1);

        assert!(limiter.check(key, 1, window));
        tokio::time::sleep(Duration::from_millis(3)).await;
        assert!(limiter.check(key, 1, window));
    }

    #[tokio::test]
    async fn prune_expired_removes_stale_buckets() {
        let limiter = RateLimiter::with_max_buckets(100);
        assert!(limiter.check("stale:1", 5, Duration::from_millis(5)));
        assert!(limiter.check("fresh:1", 5, Duration::from_secs(60)));
        assert_eq!(limiter.len(), 2);

        tokio::time::sleep(Duration::from_millis(10)).await;
        let removed = limiter.prune_expired();
        assert_eq!(removed, 1);
        assert_eq!(limiter.len(), 1);
    }

    #[test]
    fn enforces_max_buckets_cap() {
        let limiter = RateLimiter::with_max_buckets(10);
        for i in 0..50 {
            let key = format!("ip:{i}");
            assert!(limiter.check(&key, 5, Duration::from_secs(60)));
        }
        assert!(limiter.len() <= 10);
    }

    #[test]
    fn env_u32_parses_and_falls_back() {
        let key = "RATE_LIMIT_TEST_KEY";

        std::env::set_var(key, "42");
        assert_eq!(env_u32(key, 7), 42);

        std::env::set_var(key, "not-a-number");
        assert_eq!(env_u32(key, 7), 7);

        std::env::remove_var(key);
    }

    #[test]
    fn from_env_populates_windows() {
        let config = RateLimitConfig::from_env();
        assert_eq!(config.general_window, Duration::from_secs(60));
        assert_eq!(config.login_window, Duration::from_secs(5 * 60));
        assert_eq!(config.ai_window, Duration::from_secs(60));
        assert_eq!(config.upload_window, Duration::from_secs(60));
    }
}
