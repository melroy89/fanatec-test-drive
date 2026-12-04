//! Linux exposes labelled temperature channels in millidegrees Celsius.
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(super) struct Sensors {
    pub cpu: Option<f64>,
    pub gpu: Option<f64>,
    pub edge: Option<f64>,
    pub hotspot: Option<f64>,
    pub memory_temp: Option<f64>,
    pub vram: Option<f64>,
    pub capacity: Option<f64>,
}

fn entries(dir: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
}

fn number(path: &Path) -> Option<f64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn temperature(dir: &Path, label: &str) -> Option<f64> {
    entries(dir).find_map(|path| {
        let channel = path.file_name()?.to_str()?.strip_suffix("_label")?;
        if !channel.starts_with("temp") || fs::read_to_string(&path).ok()?.trim() != label {
            return None;
        }
        Some(number(&dir.join(format!("{channel}_input")))? / 1000.)
    })
}

pub(super) fn sample(pci_id: &str) -> Sensors {
    let cpu = entries(Path::new("/sys/class/hwmon"))
        .filter(|dir| named(dir, "k10temp"))
        .filter_map(|dir| temperature(&dir, "Tctl"))
        .reduce(f64::max);
    let mut result = Sensors {
        cpu,
        ..Default::default()
    };
    if pci_id.is_empty() {
        return result;
    }
    let device = Path::new("/sys/bus/pci/devices").join(pci_id);
    if !fs::read_link(device.join("driver")).is_ok_and(|driver| driver.ends_with("amdgpu")) {
        return result;
    }
    result.gpu = number(&device.join("gpu_busy_percent"));
    result.vram = number(&device.join("mem_info_vram_used")).map(|bytes| bytes / 1073741824.);
    result.capacity = number(&device.join("mem_info_vram_total")).map(|bytes| bytes / 1073741824.);
    if let Some(dir) = entries(&device.join("hwmon")).find(|dir| named(dir, "amdgpu")) {
        result.edge = temperature(&dir, "edge");
        result.hotspot = temperature(&dir, "junction");
        result.memory_temp = temperature(&dir, "mem");
    }
    result
}

fn named(dir: &Path, name: &str) -> bool {
    fs::read_to_string(dir.join("name")).is_ok_and(|value| value.trim() == name)
}
