//! Local-only scan admission and last-report retention.
use std::{
    io::{self, Write},
    sync::Arc,
};

use axum::body::Bytes;
use serde::Serialize;
use tokio::sync::{OwnedSemaphorePermit, RwLock, Semaphore};

use crate::{config::OVERALL_BUDGET_MS, engine::scheduler::ScanError};

pub const MAX_REPORT_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone)]
pub struct AppState {
    slots: Arc<Semaphore>,
    latest: Arc<RwLock<Option<StoredReport>>>,
    pub(super) budget_ms: u64,
}

#[derive(Clone)]
pub(super) struct StoredReport {
    pub id: String,
    pub body: Bytes,
    pub csv: Bytes,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            slots: Arc::new(Semaphore::new(1)),
            latest: Arc::new(RwLock::new(None)),
            budget_ms: OVERALL_BUDGET_MS,
        }
    }
}

impl AppState {
    /// In-process testing/experiments only. The HTTP API cannot change budget.
    pub fn with_budget(budget_ms: u64) -> Result<Self, ScanError> {
        if !(1..=OVERALL_BUDGET_MS).contains(&budget_ms) {
            return Err(ScanError::InvalidBudget);
        }
        Ok(Self {
            budget_ms,
            ..Self::default()
        })
    }

    pub(super) fn busy(&self) -> bool {
        self.slots.available_permits() == 0
    }

    pub(super) fn try_begin(&self) -> Option<OwnedSemaphorePermit> {
        Arc::clone(&self.slots).try_acquire_owned().ok()
    }

    pub(super) async fn latest(&self) -> Option<StoredReport> {
        self.latest.read().await.clone()
    }

    pub(super) async fn retain(&self, report: StoredReport) {
        *self.latest.write().await = Some(report);
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ReportError {
    TooLarge,
    Serialization,
}

struct BoundedWriter {
    bytes: Vec<u8>,
    limit: usize,
    exceeded: bool,
}

impl Write for BoundedWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > self.limit.saturating_sub(self.bytes.len()) {
            self.exceeded = true;
            return Err(io::Error::other("report size limit exceeded"));
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Bound the encoded report while writing; don't create an unbounded JSON
/// string and then measure it. Bytes clones share immutable storage.
pub(super) fn encode_report<T: Serialize>(value: &T, limit: usize) -> Result<Bytes, ReportError> {
    let mut writer = BoundedWriter {
        bytes: Vec::new(),
        limit,
        exceeded: false,
    };
    if serde_json::to_writer(&mut writer, value).is_err() {
        return Err(if writer.exceeded {
            ReportError::TooLarge
        } else {
            ReportError::Serialization
        });
    }
    Ok(Bytes::from(writer.bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_limit_accepts_exact_serialized_size() {
        let bytes = encode_report(&"abcd", 6).unwrap();
        assert_eq!(bytes.as_ref(), b"\"abcd\"");
    }

    #[test]
    fn report_limit_refuses_one_extra_byte() {
        assert_eq!(
            encode_report(&"abcd", 5).unwrap_err(),
            ReportError::TooLarge
        );
    }

    #[test]
    fn dropping_permit_releases_admission() {
        let state = AppState::default();
        let permit = state.try_begin().unwrap();
        assert!(state.busy());
        assert!(state.try_begin().is_none());
        drop(permit);
        assert!(!state.busy());
        assert!(state.try_begin().is_some());
    }
}
