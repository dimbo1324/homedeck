//! The Performance Data Helper: one query holding the three GPU counters.
//!
//! Counters are added by their English names, which `PdhAddEnglishCounterW` resolves on
//! any display language.
#![allow(unsafe_code)]

use std::ptr;

use windows_sys::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW,
};

use super::GpuLoad;
use super::aggregate::{memory_bytes, utilization_percent};

const ERROR_SUCCESS: u32 = 0;
const PDH_CSTATUS_VALID_DATA: u32 = 0;
const PDH_CSTATUS_NEW_DATA: u32 = 1;
/// The array may grow between the sizing call and the read.
const READ_ATTEMPTS: usize = 4;

const ENGINE_PATH: &str = r"\GPU Engine(*)\Utilization Percentage";
const DEDICATED_PATH: &str = r"\GPU Adapter Memory(*)\Dedicated Usage";
const SHARED_PATH: &str = r"\GPU Adapter Memory(*)\Shared Usage";

#[derive(Debug)]
pub(super) struct Query {
    handle: PDH_HQUERY,
    engine: PDH_HCOUNTER,
    dedicated: Option<PDH_HCOUNTER>,
    shared: Option<PDH_HCOUNTER>,
}

// SAFETY: a PDH query handle is not tied to the thread that opened it, and every call
// through it needs `&mut Query`, so there is never concurrent use.
unsafe impl Send for Query {}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn add_counter(query: PDH_HQUERY, path: &str) -> Option<PDH_HCOUNTER> {
    let path = wide(path);
    let mut counter: PDH_HCOUNTER = ptr::null_mut();
    // SAFETY: `path` is NUL-terminated, `counter` is a valid out pointer, and `query` is
    // an open query.
    let status = unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) };
    (status == ERROR_SUCCESS && !counter.is_null()).then_some(counter)
}

/// The instance name that `name` points to.
///
/// # Safety
/// `name` must be null or point to a NUL-terminated UTF-16 string.
unsafe fn read_wide(name: *const u16) -> String {
    if name.is_null() {
        return String::new();
    }
    let mut length = 0;
    // SAFETY: the caller guarantees a terminator, which bounds the scan.
    while unsafe { *name.add(length) } != 0 {
        length += 1;
    }
    // SAFETY: the `length` code units before the terminator were just read.
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(name, length) })
}

fn read_array(counter: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
    let mut size = 0u32;
    let mut count = 0u32;
    // SAFETY: a null buffer with size zero only asks for the required size.
    let status = unsafe {
        PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut size,
            &mut count,
            ptr::null_mut(),
        )
    };
    if status != PDH_MORE_DATA {
        return None;
    }
    for _ in 0..READ_ATTEMPTS {
        let units = usize::try_from(size).ok()?.div_ceil(size_of::<u64>());
        let mut buffer = vec![0u64; units.max(1)];
        let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        // SAFETY: `buffer` is 8-aligned, which the item type needs, and holds at least
        // the `size` bytes declared.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, items)
        };
        if status == PDH_MORE_DATA {
            continue;
        }
        if status != ERROR_SUCCESS {
            return None;
        }
        // SAFETY: on success the buffer starts with `count` initialised items, whose
        // names point into the rest of the same buffer, still alive here.
        let slice = unsafe { std::slice::from_raw_parts(items, usize::try_from(count).ok()?) };
        return Some(
            slice
                .iter()
                .filter(|item| {
                    matches!(
                        item.FmtValue.CStatus,
                        PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA
                    )
                })
                .map(|item| {
                    // SAFETY: `szName` is the NUL-terminated name PDH wrote into the
                    // buffer; the status was checked, so the double member is the one set.
                    unsafe { (read_wide(item.szName), item.FmtValue.Anonymous.doubleValue) }
                })
                .collect(),
        );
    }
    None
}

impl Query {
    /// `None` when the engine counter is missing, as on a machine without a WDDM GPU.
    pub(super) fn open() -> Option<Self> {
        let mut handle: PDH_HQUERY = ptr::null_mut();
        // SAFETY: a null data source means live data; `handle` is a valid out pointer.
        if unsafe { PdhOpenQueryW(ptr::null(), 0, &mut handle) } != ERROR_SUCCESS {
            return None;
        }
        let Some(engine) = add_counter(handle, ENGINE_PATH) else {
            // SAFETY: `handle` was opened above and is not used afterwards.
            unsafe {
                PdhCloseQuery(handle);
            }
            return None;
        };
        let query = Self {
            handle,
            engine,
            dedicated: add_counter(handle, DEDICATED_PATH),
            shared: add_counter(handle, SHARED_PATH),
        };
        query.collect();
        Some(query)
    }

    fn collect(&self) -> bool {
        // SAFETY: `self.handle` is an open query.
        unsafe { PdhCollectQueryData(self.handle) == ERROR_SUCCESS }
    }

    pub(super) fn sample(&mut self) -> Option<GpuLoad> {
        if !self.collect() {
            return None;
        }
        let utilization_percent = utilization_percent(&read_array(self.engine)?)?;
        let memory = |counter: Option<PDH_HCOUNTER>| {
            counter
                .and_then(read_array)
                .and_then(|instances| memory_bytes(&instances))
        };
        Some(GpuLoad {
            utilization_percent,
            dedicated_used_bytes: memory(self.dedicated),
            shared_used_bytes: memory(self.shared),
        })
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: `self.handle` is an open query that this value owns; closing it also
        // releases its counters.
        unsafe {
            PdhCloseQuery(self.handle);
        }
    }
}
