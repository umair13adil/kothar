//! What this computer has, to recommend a model that fits.

use std::path::Path;
use sysinfo::{CpuRefreshKind, Disks, MemoryRefreshKind, RefreshKind, System};

#[derive(Clone, Debug, serde::Serialize)]
pub struct Computer {
    /// "Mac" or "PC", for the text on the screen.
    pub kind: &'static str,
    /// Such as "Apple M4".
    pub chip: String,
    pub memory_gb: f64,
}

pub fn detect() -> Computer {
    let s = System::new_with_specifics(
        RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::nothing())
            .with_memory(MemoryRefreshKind::nothing().with_ram()),
    );
    let s = s.as_ref().ok();
    Computer {
        kind: if cfg!(target_os = "macos") { "Mac" } else { "PC" },
        chip: s.and_then(|s| s.cpus().first()).map(|c| tidy(c.brand())).unwrap_or_default(),
        // Whole numbers, the way computers are sold: a 16 GB PC reports 15.8.
        memory_gb: (s.map_or(0, |s| s.total_memory()) as f64 / (1u64 << 30) as f64).round(),
    }
}

/// "Intel(R) Core(TM) i7-1260P CPU @ 2.10GHz" is just "Intel Core i7-1260P".
fn tidy(brand: &str) -> String {
    let brand = brand.split('@').next().unwrap_or_default().replace("(R)", "").replace("(TM)", "");
    let words = brand.split_whitespace().filter(|w| !["CPU", "Processor"].contains(w));
    words.collect::<Vec<_>>().join(" ")
}

/// Free space on the disk that holds `path`, if it can be told.
pub fn free_bytes(path: &Path) -> Option<u64> {
    let path = crate::tools::plain(std::fs::canonicalize(path).ok()?);
    let disks = Disks::new_with_refreshed_list().ok()?;
    disks
        .iter()
        .filter(|d| path.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}

#[cfg(test)]
mod tests {
    use super::tidy;

    #[test]
    fn chip_names_are_short() {
        assert_eq!(tidy("Intel(R) Core(TM) i7-1260P CPU @ 2.10GHz"), "Intel Core i7-1260P");
        assert_eq!(tidy("Apple M4"), "Apple M4");
    }
}
