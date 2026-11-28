#[derive(Clone, Copy, Debug)]
pub(crate) struct DeviceClass {
    pub(crate) ram_gib: f32,
    pub(crate) max_mhz: u32,
}

pub(crate) fn here() -> Option<DeviceClass> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kib: u64 = meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let max_mhz = crate::diag::budget::fastest_core_max_mhz()?;
    Some(DeviceClass {
        ram_gib: kib as f32 / (1024.0 * 1024.0),
        max_mhz,
    })
}
