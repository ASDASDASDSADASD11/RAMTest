//! Optional HWiNFO sensor integration.
//!
//! HWiNFO publishes a block of readings in a named shared memory section
//! (`Global\HWiNFO_SENS_SM2`) when the user enables its shared-memory
//! support. This module maps it read-only and picks the readings that matter
//! for a memory test: CPU temperature, CPU package power, CPU clock and DIMM
//! temperatures.
//!
//! Nothing is invented: when the section is absent, when it has another
//! layout, or when a reading is missing, the field is `None` and the interface
//! shows nothing for it. Every field is optional and the app never needs it to
//! run a test.

use serde::{Deserialize, Serialize};

/// The readings, each optional.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sensors {
    pub cpu_temperature_c: Option<f64>,
    pub cpu_package_power_w: Option<f64>,
    pub cpu_clock_mhz: Option<f64>,
    /// The highest DIMM temperature reported, when HWiNFO exposes one.
    pub dram_temperature_c: Option<f64>,
    /// `"hwinfo"` when the values came from the shared memory.
    pub source: String,
}

impl Sensors {
    pub fn is_empty(&self) -> bool {
        self.cpu_temperature_c.is_none()
            && self.cpu_package_power_w.is_none()
            && self.cpu_clock_mhz.is_none()
            && self.dram_temperature_c.is_none()
    }
}

/// Whether HWiNFO's shared memory section exists right now.
#[cfg(windows)]
pub fn available() -> bool {
    imp::SharedView::open().is_some()
}

#[cfg(not(windows))]
pub fn available() -> bool {
    false
}

/// Read the sensors. `None` when HWiNFO is not publishing.
#[cfg(windows)]
pub fn read() -> Option<Sensors> {
    let view = imp::SharedView::open()?;
    imp::parse(view.bytes())
}

#[cfg(not(windows))]
pub fn read() -> Option<Sensors> {
    None
}

#[cfg(windows)]
mod imp {
    use std::os::windows::ffi::OsStrExt;
    use std::slice;

    use super::Sensors;
    use crate::win32::{CloseHandle, MapViewOfFile, MemoryBasicInformation, OpenFileMappingW, UnmapViewOfFile, VirtualQuery};

    /// `Global\HWiNFO_SENS_SM2`: the name HWiNFO documents for its sensor
    /// block.
    const SECTION: &str = "Global\\HWiNFO_SENS_SM2";
    const FILE_MAP_READ: u32 = 0x0004;
    /// `HWiS`, little-endian.
    const SIGNATURE: u32 = 0x5369_5748;
    /// No sane HWiNFO block is larger than this; a bigger reported region is
    /// treated as a foreign section and ignored.
    const MAX_BYTES: usize = 16 << 20;
    /// sensor index (4) + reading id (4) + two 128-byte labels + 16-byte unit
    /// + value/min/max/avg doubles.
    const MIN_READING_SIZE: usize = 288;

    pub struct SharedView {
        mapping: *mut core::ffi::c_void,
        view: *const u8,
        length: usize,
    }

    impl SharedView {
        pub fn open() -> Option<Self> {
            let name: Vec<u16> = std::ffi::OsStr::new(SECTION)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();

            let mapping = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr()) };
            if mapping.is_null() {
                return None;
            }

            let view = unsafe { MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0) };
            if view.is_null() {
                unsafe { CloseHandle(mapping) };
                return None;
            }

            let mut information = MemoryBasicInformation::default();
            let queried = unsafe {
                VirtualQuery(
                    view,
                    &mut information,
                    std::mem::size_of::<MemoryBasicInformation>(),
                )
            };
            if queried == 0 || information.region_size == 0 {
                unsafe {
                    UnmapViewOfFile(view);
                    CloseHandle(mapping);
                }
                return None;
            }

            Some(Self {
                mapping,
                view: view as *const u8,
                length: information.region_size.min(MAX_BYTES),
            })
        }

        pub fn bytes(&self) -> &[u8] {
            // The view stays mapped for the lifetime of `self`: the slice must
            // not outlive this borrow, and the signature prevents that.
            unsafe { slice::from_raw_parts(self.view, self.length) }
        }
    }

    impl Drop for SharedView {
        fn drop(&mut self) {
            unsafe {
                UnmapViewOfFile(self.view as *const core::ffi::c_void);
                CloseHandle(self.mapping);
            }
        }
    }

    fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
        let slice = bytes.get(offset..offset + 4)?;
        Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
    }

    fn f64_at(bytes: &[u8], offset: usize) -> Option<f64> {
        let slice = bytes.get(offset..offset + 8)?;
        let mut raw = [0u8; 8];
        raw.copy_from_slice(slice);
        let value = f64::from_le_bytes(raw);
        if value.is_finite() {
            Some(value)
        } else {
            None
        }
    }

    fn text_at(bytes: &[u8], offset: usize, length: usize) -> Option<String> {
        let slice = bytes.get(offset..offset + length)?;
        let end = slice.iter().position(|&byte| byte == 0).unwrap_or(slice.len());
        let text = String::from_utf8_lossy(&slice[..end]).trim().to_string();
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    }

    struct Reading {
        label: String,
        unit: String,
        value: f64,
    }

    fn readings(bytes: &[u8]) -> Option<Vec<Reading>> {
        if u32_at(bytes, 0)? != SIGNATURE {
            return None;
        }
        let offset = u32_at(bytes, 32)? as usize;
        let size = u32_at(bytes, 36)? as usize;
        let count = u32_at(bytes, 40)? as usize;

        if size < MIN_READING_SIZE || count == 0 || count > 100_000 {
            return None;
        }

        let mut out = Vec::with_capacity(count.min(4096));
        for index in 0..count {
            let base = offset.checked_add(index.checked_mul(size)?)?;
            let label = text_at(bytes, base + 136, 128)
                .or_else(|| text_at(bytes, base + 8, 128))?;
            let unit = text_at(bytes, base + 264, 16).unwrap_or_default();
            let value = f64_at(bytes, base + 280)?;
            out.push(Reading { label, unit, value });
        }
        Some(out)
    }

    pub fn parse(bytes: &[u8]) -> Option<Sensors> {
        let readings = readings(bytes)?;

        let mut cpu_temperature_c = None;
        let mut cpu_package_power_w = None;
        let mut cpu_clock_mhz = None;
        let mut dram_temperature_c: Option<f64> = None;

        for reading in &readings {
            let label = reading.label.to_lowercase();
            let unit = reading.unit.to_lowercase();
            let is_temperature = unit.contains('°') || unit.contains("c") && unit.len() <= 3;

            // Aggregate entries ("… Max", "… Average") are not the live value.
            let aggregate = label.ends_with(" max")
                || label.ends_with(" min")
                || label.ends_with(" average")
                || label.ends_with(" avg");

            if is_temperature && (label.contains("dimm") || label.contains("memory")) {
                let value = reading.value;
                dram_temperature_c = Some(match dram_temperature_c {
                    Some(previous) => previous.max(value),
                    None => value,
                });
                continue;
            }

            if is_temperature {
                if label.contains("cpu package") || label.contains("cpu (tctl") || label.contains("cpu die") {
                    if !aggregate {
                        cpu_temperature_c = Some(reading.value);
                    }
                    continue;
                }
                if label == "cpu" && !aggregate {
                    cpu_temperature_c = Some(reading.value);
                    continue;
                }
            }

            if unit.contains('w') && label.contains("package power") {
                if !aggregate {
                    cpu_package_power_w = Some(reading.value);
                }
                continue;
            }

            if unit.contains("mhz") && !aggregate {
                if label.contains("core effective clock") || label.contains("average effective clock") {
                    // Prefer the effective clock: it is the one that moves
                    // when memory is under pressure.
                    cpu_clock_mhz = Some(reading.value);
                } else if cpu_clock_mhz.is_none()
                    && (label.contains("core clock") || label.contains("core 0 clock"))
                {
                    cpu_clock_mhz = Some(reading.value);
                }
            }
        }

        let sensors = Sensors {
            cpu_temperature_c,
            cpu_package_power_w,
            cpu_clock_mhz,
            dram_temperature_c,
            source: String::from("hwinfo"),
        };

        if sensors.is_empty() {
            None
        } else {
            Some(sensors)
        }
    }
}
