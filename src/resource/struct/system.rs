use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::config::Session;
use crate::ssh::{GpuSample, ProcInfo, SystemDetails};

use sysinfo::{Disks, Networks, System};

/// Snapshot passed to the UI each tick.
#[derive(Debug, Clone, Default)]
pub struct SystemSnapshot {
    pub cpu_percent: f32,
    pub mem_percent: f32,
    pub swap_percent: f32,
    pub mem_used_mib: u64,
    pub mem_total_mib: u64,
    pub swap_used_mib: u64,
    pub swap_total_mib: u64,
    pub net_bytes_per_sec: u64,
    pub net_rx_per_sec: u64,
    pub net_tx_per_sec: u64,
    /// Per-filesystem (mount, available_bytes, total_bytes).
    pub disks: Vec<(String, u64, u64)>,
}

/// Stateful sampler. Construct once per process and poll via [`Self::sample`].
pub struct SystemSampler {
    pub(super) sys: System,
    pub(super) nets: Networks,
    pub(super) disks: Disks,
    pub(super) last_rx_total: u64,
    pub(super) last_tx_total: u64,
    pub(super) last_instant: std::time::Instant,
}

#[derive(Clone, Default)]
pub(crate) struct TabStatus {
    pub(crate) host: String,
    pub(crate) user: String,
    pub(crate) session_id: String,
    pub(crate) state: u8,
    /// Original serial settings, independent of edits to the saved session.
    pub(crate) serial_session: Option<Arc<Session>>,
    /// Close was requested, but the worker has not acknowledged port release.
    pub(crate) serial_stopping: bool,
    /// True for built-in local shell tabs (system:*). Those should show the
    /// local machine's resource panel, not the (empty) remote stats fields.
    pub(crate) is_local: bool,
    /// True for an RDP tab. A remote desktop carries no CPU, memory or disk
    /// figures — there is nothing on the far side to ask — so the panel shows
    /// the session's own telemetry (`resolution`, `fps`, `net`) instead of
    /// reporting zeros as if they were measurements.
    pub(crate) is_rdp: bool,
    /// The desktop the session is running at, e.g. `1374 × 1040`.
    pub(crate) resolution: String,
    /// Frames delivered per second over the last sampling interval.
    pub(crate) fps: f32,
    pub(crate) cpu: f32,
    pub(crate) mem_used_kib: u64,
    pub(crate) mem_total_kib: u64,
    pub(crate) swap_used_kib: u64,
    pub(crate) swap_total_kib: u64,
    pub(crate) net: Vec<(String, u64, u64)>,
    pub(crate) selected_iface: String,
    pub(crate) net_hist: Vec<f32>,
    pub(crate) disks: Vec<(String, u64, u64)>,
    pub(crate) procs: Vec<ProcInfo>,
    /// Per-GPU samples from the dedicated GPU channel; empty when unavailable.
    pub(crate) gpus: Vec<GpuSample>,
    pub(crate) sys: SystemDetails,
}

pub(crate) type TabStatuses = Arc<Mutex<HashMap<String, TabStatus>>>;
pub(crate) type LocalSnap = Arc<Mutex<SystemSnapshot>>;
pub(crate) type NetHist = Arc<Mutex<Vec<f32>>>;
