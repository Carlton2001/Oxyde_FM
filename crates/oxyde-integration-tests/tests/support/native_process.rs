//! Reuse the production launch lock when compiling adversarial native probes.
use oxyde_platform_windows::platform::worker_test_support::{release_runtimes_from, spawn};

#[path = "native_probe.rs"]
pub mod native_probe;
