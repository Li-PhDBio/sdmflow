/// System resource detection: CPU, RAM, disk, GPU.
use serde::Serialize;
use std::process::Command;

#[derive(Debug, Clone, Serialize)]
pub struct SystemReport {
    pub cpu: CpuInfo,
    pub memory: MemoryInfo,
    pub disks: Vec<DiskInfo>,
    pub gpus: Vec<GpuInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CpuInfo {
    pub logical_cores: u32,
    pub model: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MemoryInfo {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiskInfo {
    pub path: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct GpuInfo {
    pub backend: String,
    pub device_name: String,
    pub compatible: bool,
    pub memory_total_bytes: Option<u64>,
    pub memory_used_bytes: Option<u64>,
    pub cuda_version: Option<String>,
    pub driver_version: Option<String>,
}

/// Gather full system resource report.
pub fn detect_system() -> SystemReport {
    SystemReport {
        cpu: detect_cpu(),
        memory: detect_memory(),
        disks: detect_disks(),
        gpus: detect_gpus(),
    }
}

/// Detect CPU info via environment and nproc-style logic.
fn detect_cpu() -> CpuInfo {
    let logical_cores = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(1);

    // Try to get CPU model from environment or WMIC
    let model = detect_cpu_model().unwrap_or_else(|| "Unknown CPU".to_string());

    CpuInfo {
        logical_cores,
        model,
    }
}

fn detect_cpu_model() -> Option<String> {
    // On Windows, try WMIC then PowerShell
    #[cfg(target_os = "windows")]
    {
        // Try WMIC first
        if let Ok(output) = Command::new("wmic")
            .args(["cpu", "get", "name", "/format:list"])
            .output()
        {
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout.lines() {
                if let Some(name) = line.strip_prefix("Name=") {
                    let name = name.trim();
                    if !name.is_empty() {
                        return Some(name.to_string());
                    }
                }
            }
        }

        // Fallback: PowerShell
        if let Ok(output) = Command::new("powershell")
            .args(["-Command", "(Get-CimInstance Win32_Processor).Name"])
            .output()
        {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let name = stdout.trim();
            if !name.is_empty() {
                return Some(name.to_string());
            }
        }
    }

    // Fallback: /proc/cpuinfo on Linux
    #[cfg(target_os = "linux")]
    {
        if let Ok(info) = std::fs::read_to_string("/proc/cpuinfo") {
            for line in info.lines() {
                if let Some(model) = line.strip_prefix("model name") {
                    if let Some(name) = model.strip_prefix(':') {
                        return Some(name.trim().to_string());
                    }
                }
            }
        }
    }

    None
}

/// Detect memory via platform-specific APIs.
fn detect_memory() -> MemoryInfo {
    #[cfg(target_os = "windows")]
    {
        detect_memory_windows().unwrap_or(MemoryInfo {
            total_bytes: 0,
            available_bytes: 0,
            used_bytes: 0,
        })
    }

    #[cfg(not(target_os = "windows"))]
    {
        detect_memory_sysinfo().unwrap_or(MemoryInfo {
            total_bytes: 0,
            available_bytes: 0,
            used_bytes: 0,
        })
    }
}

#[cfg(target_os = "windows")]
fn detect_memory_windows() -> Option<MemoryInfo> {
    use std::mem;

    // MEMORYSTATUSEX via Windows FFI
    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }

    extern "system" {
        fn GlobalMemoryStatusEx(lpBuffer: *mut MemoryStatusEx) -> i32;
    }

    let mut status = MemoryStatusEx {
        dw_length: mem::size_of::<MemoryStatusEx>() as u32,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };

    let success = unsafe { GlobalMemoryStatusEx(&mut status) };
    if success == 0 {
        return None;
    }

    Some(MemoryInfo {
        total_bytes: status.ull_total_phys,
        available_bytes: status.ull_avail_phys,
        used_bytes: status.ull_total_phys - status.ull_avail_phys,
    })
}

#[cfg(not(target_os = "windows"))]
fn detect_memory_sysinfo() -> Option<MemoryInfo> {
    // Parse /proc/meminfo on Linux
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let mut total = 0u64;
    let mut available = 0u64;
    for line in info.lines() {
        if let Some(val) = line.strip_prefix("MemTotal:") {
            total = parse_meminfo_kb(val) * 1024;
        } else if let Some(val) = line.strip_prefix("MemAvailable:") {
            available = parse_meminfo_kb(val) * 1024;
        }
    }
    if total == 0 {
        return None;
    }
    Some(MemoryInfo {
        total_bytes: total,
        available_bytes: available,
        used_bytes: total - available,
    })
}

#[cfg(not(target_os = "windows"))]
fn parse_meminfo_kb(s: &str) -> u64 {
    s.trim()
        .split_whitespace()
        .next()
        .and_then(|n| n.parse::<u64>().ok())
        .unwrap_or(0)
}

/// Detect mounted disks and available space.
fn detect_disks() -> Vec<DiskInfo> {
    #[cfg(target_os = "windows")]
    {
        detect_disks_windows()
    }

    #[cfg(not(target_os = "windows"))]
    {
        detect_disks_unix()
    }
}

#[cfg(target_os = "windows")]
fn detect_disks_windows() -> Vec<DiskInfo> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    // Use GetDiskFreeSpaceExW via Windows FFI for reliability
    extern "system" {
        fn GetDiskFreeSpaceExW(
            lpDirectoryName: *const u16,
            lpFreeBytesAvailableToCaller: *mut u64,
            lpTotalNumberOfBytes: *mut u64,
            lpTotalNumberOfFreeBytes: *mut u64,
        ) -> i32;
    }

    let mut disks = Vec::new();

    for letter in 'A'..='Z' {
        let path_str = format!("{letter}:\\");
        let path = std::path::Path::new(&path_str);
        if !path.exists() {
            continue;
        }

        // Convert to wide string
        let wide: Vec<u16> = OsStr::new(&path_str)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        let mut free_avail: u64 = 0;
        let mut total: u64 = 0;
        let mut total_free: u64 = 0;

        let success = unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut free_avail,
                &mut total,
                &mut total_free,
            )
        };

        if success != 0 && total > 0 {
            disks.push(DiskInfo {
                path: format!("{letter}:"),
                total_bytes: total,
                available_bytes: free_avail,
            });
        }
    }

    disks
}

#[cfg(not(target_os = "windows"))]
fn detect_disks_unix() -> Vec<DiskInfo> {
    // Parse `df -B1` output
    let output = Command::new("df").args(["-B1"]).output();
    let mut disks = Vec::new();
    if let Ok(out) = output {
        let stdout = String::from_utf8_lossy(&out.stdout);
        for line in stdout.lines().skip(1) {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 6 {
                let total = parts[1].parse::<u64>().unwrap_or(0);
                let available = parts[3].parse::<u64>().unwrap_or(0);
                let path = parts[5].to_string();
                if total > 0 {
                    disks.push(DiskInfo {
                        path,
                        total_bytes: total,
                        available_bytes: available,
                    });
                }
            }
        }
    }
    disks
}

/// Detect GPUs via nvidia-smi (NVIDIA) or other methods.
fn detect_gpus() -> Vec<GpuInfo> {
    let mut gpus = Vec::new();

    // Try nvidia-smi for NVIDIA GPUs
    if let Some(gpu) = detect_nvidia_gpu() {
        gpus.push(gpu);
    }

    // TODO: AMD ROCm, Intel, Apple Metal detection

    gpus
}

fn detect_nvidia_gpu() -> Option<GpuInfo> {
    let output = Command::new("nvidia-smi")
        .args([
            "--query-gpu=name,memory.total,memory.used,driver_version,compute_cap",
            "--format=csv,noheader,nounits",
        ])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout.lines().next()?;
    let parts: Vec<&str> = line.split(',').map(|s| s.trim()).collect();

    if parts.len() < 5 {
        return None;
    }

    let device_name = parts[0].to_string();
    let mem_total_mb: u64 = parts[1].parse().unwrap_or(0);
    let mem_used_mb: u64 = parts[2].parse().unwrap_or(0);
    let driver_version = Some(parts[3].to_string());

    // Get CUDA version from nvidia-smi
    let cuda_version = detect_cuda_version();

    Some(GpuInfo {
        backend: "CUDA".to_string(),
        device_name,
        compatible: true,
        memory_total_bytes: Some(mem_total_mb * 1024 * 1024),
        memory_used_bytes: Some(mem_used_mb * 1024 * 1024),
        cuda_version,
        driver_version,
    })
}

fn detect_cuda_version() -> Option<String> {
    let output = Command::new("nvidia-smi").output().ok()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        // Match "CUDA Version: 13.1" pattern, extracting just the version number
        if let Some(pos) = line.find("CUDA Version:") {
            let after = &line[pos + "CUDA Version:".len()..];
            // Take only the version number (digits and dots)
            let ver: String = after
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if !ver.is_empty() {
                return Some(ver);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_cpu() {
        let cpu = detect_cpu();
        assert!(cpu.logical_cores >= 1);
        assert!(!cpu.model.is_empty());
    }

    #[test]
    fn test_detect_memory() {
        let mem = detect_memory();
        assert!(mem.total_bytes > 0, "total_bytes should be > 0");
        assert!(
            mem.available_bytes > 0,
            "available_bytes should be > 0"
        );
    }

    #[test]
    fn test_detect_disks() {
        let disks = detect_disks();
        assert!(!disks.is_empty(), "should detect at least one disk");
        for disk in &disks {
            assert!(disk.total_bytes > 0);
        }
    }

    #[test]
    fn test_detect_system() {
        let report = detect_system();
        assert!(report.cpu.logical_cores >= 1);
        assert!(report.memory.total_bytes > 0);
        assert!(!report.disks.is_empty());
        // GPU may or may not be present
    }
}
