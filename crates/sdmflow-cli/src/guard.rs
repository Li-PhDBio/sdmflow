/// Resource guard: adaptive chunk sizing, disk threshold checks, CPU budget.
use serde::Serialize;

use crate::doctor::SystemReport;

/// Configuration for resource guard thresholds.
#[derive(Debug, Clone)]
pub struct GuardConfig {
    /// Fraction of available RAM to use for raster chunks (0.0–1.0).
    pub ram_fraction: f64,
    /// Minimum free disk bytes before pausing.
    pub disk_threshold_bytes: u64,
    /// Maximum CPU cores to allocate (0 = use all available).
    pub max_cpu_cores: u32,
}

impl Default for GuardConfig {
    fn default() -> Self {
        Self {
            ram_fraction: 0.5,
            disk_threshold_bytes: 10 * 1024 * 1024 * 1024, // 10 GB
            max_cpu_cores: 0,
        }
    }
}

/// Result of a resource guard check.
#[derive(Debug, Clone, Serialize)]
pub struct GuardReport {
    pub cpu_budget: CpuBudget,
    pub chunk_size_hint: ChunkSizeHint,
    pub disk_warnings: Vec<DiskWarning>,
    pub safe_to_proceed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CpuBudget {
    pub available_cores: u32,
    pub allocated_cores: u32,
    pub oversubscribed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChunkSizeHint {
    /// Recommended chunk size in bytes for raster processing.
    pub recommended_bytes: u64,
    /// Estimated number of pixels per chunk (assuming Float32).
    pub estimated_pixels: u64,
    /// Reason for the recommendation.
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiskWarning {
    pub path: String,
    pub available_bytes: u64,
    pub threshold_bytes: u64,
    pub message: String,
}

/// Run resource guard checks against the current system state.
pub fn check_resources(system: &SystemReport, config: &GuardConfig) -> GuardReport {
    let cpu_budget = check_cpu_budget(system, config);
    let chunk_size_hint = calculate_chunk_size(system, config);
    let disk_warnings = check_disk_thresholds(system, config);

    let safe_to_proceed = !cpu_budget.oversubscribed
        && disk_warnings.is_empty()
        && chunk_size_hint.recommended_bytes > 0;

    GuardReport {
        cpu_budget,
        chunk_size_hint,
        disk_warnings,
        safe_to_proceed,
    }
}

fn check_cpu_budget(system: &SystemReport, config: &GuardConfig) -> CpuBudget {
    let available = system.cpu.logical_cores;
    let allocated = if config.max_cpu_cores == 0 {
        available
    } else {
        config.max_cpu_cores.min(available)
    };

    // Check if we're oversubscribed (more threads than cores)
    let oversubscribed = allocated > available;

    CpuBudget {
        available_cores: available,
        allocated_cores: allocated,
        oversubscribed,
    }
}

fn calculate_chunk_size(system: &SystemReport, config: &GuardConfig) -> ChunkSizeHint {
    let available_ram = system.memory.available_bytes;
    let usable = (available_ram as f64 * config.ram_fraction) as u64;

    // Each pixel in a Float32 raster = 4 bytes
    // We need to process at least one row at a time
    let min_chunk = 1024 * 1024; // 1 MB minimum
    let max_chunk = 1024 * 1024 * 1024; // 1 GB maximum

    let recommended = usable.clamp(min_chunk, max_chunk);
    let estimated_pixels = recommended / 4; // Float32

    let reason = if available_ram < 2 * 1024 * 1024 * 1024 {
        format!(
            "Low RAM ({:.1} GB available). Using conservative chunk size.",
            available_ram as f64 / (1024.0 * 1024.0 * 1024.0)
        )
    } else if available_ram < 8 * 1024 * 1024 * 1024 {
        format!(
            "Moderate RAM ({:.1} GB available). Using {:.0}% for chunks.",
            available_ram as f64 / (1024.0 * 1024.0 * 1024.0),
            config.ram_fraction * 100.0
        )
    } else {
        format!(
            "Ample RAM ({:.1} GB available). Using {:.0}% for chunks.",
            available_ram as f64 / (1024.0 * 1024.0 * 1024.0),
            config.ram_fraction * 100.0
        )
    };

    ChunkSizeHint {
        recommended_bytes: recommended,
        estimated_pixels,
        reason,
    }
}

fn check_disk_thresholds(system: &SystemReport, config: &GuardConfig) -> Vec<DiskWarning> {
    let mut warnings = Vec::new();

    for disk in &system.disks {
        if disk.available_bytes < config.disk_threshold_bytes {
            warnings.push(DiskWarning {
                path: disk.path.clone(),
                available_bytes: disk.available_bytes,
                threshold_bytes: config.disk_threshold_bytes,
                message: format!(
                    "Disk {} has {:.1} GB free (threshold: {:.1} GB). \
                     Consider freeing space before large operations.",
                    disk.path,
                    disk.available_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                    config.disk_threshold_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
                ),
            });
        }
    }

    warnings
}

/// Estimate the number of raster chunks needed for a given raster size.
#[allow(dead_code)]
pub fn estimate_chunks(
    width: u64,
    height: u64,
    band_count: u64,
    bytes_per_pixel: u64,
    chunk_size_bytes: u64,
) -> u64 {
    let total_bytes = width * height * band_count * bytes_per_pixel;
    if chunk_size_bytes == 0 {
        return 1;
    }
    ((total_bytes as f64) / (chunk_size_bytes as f64)).ceil() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doctor::{CpuInfo, DiskInfo, MemoryInfo};

    fn mock_system() -> SystemReport {
        SystemReport {
            cpu: CpuInfo {
                logical_cores: 16,
                model: "Test CPU".to_string(),
            },
            memory: MemoryInfo {
                total_bytes: 32 * 1024 * 1024 * 1024,
                available_bytes: 16 * 1024 * 1024 * 1024,
                used_bytes: 16 * 1024 * 1024 * 1024,
            },
            disks: vec![DiskInfo {
                path: "C:".to_string(),
                total_bytes: 500 * 1024 * 1024 * 1024,
                available_bytes: 100 * 1024 * 1024 * 1024,
            }],
            gpus: vec![],
        }
    }

    #[test]
    fn test_check_resources_safe() {
        let system = mock_system();
        let config = GuardConfig::default();
        let report = check_resources(&system, &config);
        assert!(report.safe_to_proceed);
        assert!(!report.cpu_budget.oversubscribed);
        assert!(report.disk_warnings.is_empty());
        assert!(report.chunk_size_hint.recommended_bytes > 0);
    }

    #[test]
    fn test_low_disk_warning() {
        let mut system = mock_system();
        system.disks[0].available_bytes = 5 * 1024 * 1024 * 1024; // 5 GB
        let config = GuardConfig::default();
        let report = check_resources(&system, &config);
        assert!(!report.safe_to_proceed);
        assert_eq!(report.disk_warnings.len(), 1);
    }

    #[test]
    fn test_low_ram_chunk_size() {
        let mut system = mock_system();
        system.memory.available_bytes = 1 * 1024 * 1024 * 1024; // 1 GB
        let config = GuardConfig::default();
        let report = check_resources(&system, &config);
        assert!(report.chunk_size_hint.recommended_bytes >= 1024 * 1024);
        assert!(report.chunk_size_hint.reason.contains("Low RAM"));
    }

    #[test]
    fn test_estimate_chunks() {
        // 43200x21600 raster, Float32, 512 MB chunks
        let chunks = estimate_chunks(43200, 21600, 1, 4, 512 * 1024 * 1024);
        // Total = 43200 * 21600 * 4 = 3.58 GB, 512 MB chunks = ~7 chunks
        assert!(chunks >= 6 && chunks <= 8);
    }

    #[test]
    fn test_cpu_budget_no_limit() {
        let system = mock_system();
        let config = GuardConfig::default(); // max_cpu_cores = 0
        let budget = check_cpu_budget(&system, &config);
        assert_eq!(budget.allocated_cores, 16);
        assert!(!budget.oversubscribed);
    }

    #[test]
    fn test_cpu_budget_with_limit() {
        let system = mock_system();
        let config = GuardConfig {
            max_cpu_cores: 4,
            ..Default::default()
        };
        let budget = check_cpu_budget(&system, &config);
        assert_eq!(budget.allocated_cores, 4);
    }
}
