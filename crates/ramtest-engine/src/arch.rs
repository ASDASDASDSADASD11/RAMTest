//! CPU capability detection and the widest integer kernel this machine can run.
//!
//! Dispatch is done at runtime with CPUID, never at compile time: the binary is
//! built for baseline x86-64 and only calls a wider kernel after the CPU has
//! reported that it implements it. The scalar kernel is always available, so the
//! engine runs on any CPU and in any VM.
//!
//! AVX alone has no 256-bit integer instructions, so `Avx` resolves to the SSE2
//! integer kernel. AVX-512 needs 512-bit kernels compiled with the `avx512`
//! feature: without it, `Avx512` resolves to the AVX2 kernel and the report says
//! so instead of pretending it ran 512-bit code.

use serde::{Deserialize, Serialize};

use crate::config::{InstructionSet, Kernel};
use crate::error::EngineError;

/// Normal cached access, or cache-bypass access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AccessMode {
    #[default]
    Normal,
    /// Non-temporal stores and CLFLUSH after every read. Best effort: the CPU,
    /// the OS page cache or a hypervisor may still retain lines.
    Streaming,
}

/// What this CPU reports, gathered once at startup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CpuCapabilities {
    pub arch: String,
    pub brand: String,
    pub logical_cpus: usize,
    pub sse2: bool,
    pub avx: bool,
    pub avx2: bool,
    pub avx512: bool,
    /// Whether cache-bypass access can be attempted at all on this platform.
    pub streaming: bool,
}

impl CpuCapabilities {
    /// A capabilities value for a machine that reports nothing (unknown CPU,
    /// unsupported architecture): everything falls back to scalar.
    pub fn scalar_only() -> Self {
        Self {
            arch: std::env::consts::ARCH.to_string(),
            brand: String::from("unknown"),
            logical_cpus: std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1),
            sse2: false,
            avx: false,
            avx2: false,
            avx512: false,
            streaming: cfg!(target_arch = "x86_64"),
        }
    }

    pub fn best_kernel(&self) -> Kernel {
        if self.avx2 {
            Kernel::Avx2
        } else if self.sse2 {
            Kernel::Sse2
        } else {
            Kernel::Scalar
        }
    }

    pub fn describe(&self) -> String {
        format!(
            "{} — {} logical CPUs, SSE2 {}, AVX {}, AVX2 {}, AVX-512 {}, cache bypass {}",
            self.brand,
            self.logical_cpus,
            yes_no(self.sse2),
            yes_no(self.avx),
            yes_no(self.avx2),
            yes_no(self.avx512),
            yes_no(self.streaming)
        )
    }
}

fn yes_no(v: bool) -> &'static str {
    if v {
        "yes"
    } else {
        "no"
    }
}

/// Read CPUID once. On any architecture other than x86 this reports scalar.
#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub fn detect() -> CpuCapabilities {
    use raw_cpuid::CpuId;

    let cpuid = CpuId::new();
    let feature = cpuid.get_feature_info();
    let extended = cpuid.get_extended_feature_info();

    let sse2 = feature.as_ref().map(|f| f.has_sse2()).unwrap_or(false);
    let avx = feature.as_ref().map(|f| f.has_avx()).unwrap_or(false);
    let avx2 = extended.as_ref().map(|f| f.has_avx2()).unwrap_or(false);
    let avx512 = extended.as_ref().map(|f| f.has_avx512f()).unwrap_or(false);

    let brand = cpuid
        .get_processor_brand_string()
        .map(|b| b.as_str().trim().to_string())
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| String::from("unknown x86 CPU"));

    let mut caps = CpuCapabilities {
        arch: std::env::consts::ARCH.to_string(),
        brand,
        logical_cpus: std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1),
        sse2,
        avx,
        avx2,
        avx512,
        streaming: cfg!(target_arch = "x86_64"),
    };

    // AVX2 without OS support for the wider register state would fault on the
    // first 256-bit instruction. raw-cpuid cannot see XCR0, so trust the CPUID
    // hierarchy: AVX2 implies AVX, and Windows enables XMM/YMM state for AVX.
    if !avx {
        caps.avx2 = false;
    }
    if !caps.avx2 {
        caps.avx512 = false;
    }
    caps
}

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
pub fn detect() -> CpuCapabilities {
    CpuCapabilities::scalar_only()
}

/// The instruction set and kernel a request resolves to.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedIsa {
    pub requested: InstructionSet,
    pub kernel: Kernel,
    /// Set when the request could not be met exactly (e.g. AVX-512 without
    /// 512-bit kernels in this build). Shown in the UI and written to the run.
    pub note: Option<String>,
}

/// Resolve a request against the CPU. A request for an instruction set the CPU
/// does not implement is refused rather than silently downgraded — the engine
/// must never execute an instruction the machine cannot run.
pub fn resolve(selected: InstructionSet, caps: &CpuCapabilities) -> Result<ResolvedIsa, EngineError> {
    let scalar = |note: Option<String>| {
        Ok(ResolvedIsa {
            requested: selected,
            kernel: Kernel::Scalar,
            note,
        })
    };

    match selected {
        InstructionSet::Auto => {
            let mut note = None;
            let kernel = if caps.avx2 && cfg!(feature = "avx512") && caps.avx512 {
                Kernel::Avx512
            } else if caps.avx2 {
                if caps.avx512 {
                    note = Some(String::from(
                        "AVX-512 detected; this build runs the 256-bit kernel (built without the avx512 feature)",
                    ));
                }
                Kernel::Avx2
            } else {
                caps.best_kernel()
            };
            Ok(ResolvedIsa {
                requested: selected,
                kernel,
                note,
            })
        }
        InstructionSet::Scalar => scalar(None),
        InstructionSet::Sse2 => {
            if caps.sse2 {
                Ok(ResolvedIsa {
                    requested: selected,
                    kernel: Kernel::Sse2,
                    note: None,
                })
            } else {
                Err(EngineError::UnsupportedInstruction("SSE2"))
            }
        }
        InstructionSet::Avx => {
            if caps.avx {
                Ok(ResolvedIsa {
                    requested: selected,
                    kernel: Kernel::Sse2,
                    note: Some(String::from(
                        "AVX has no 256-bit integer instructions; the SSE2 integer kernel is used",
                    )),
                })
            } else {
                Err(EngineError::UnsupportedInstruction("AVX"))
            }
        }
        InstructionSet::Avx2 => {
            if caps.avx2 {
                Ok(ResolvedIsa {
                    requested: selected,
                    kernel: Kernel::Avx2,
                    note: None,
                })
            } else {
                Err(EngineError::UnsupportedInstruction("AVX2"))
            }
        }
        InstructionSet::Avx512 => {
            if !caps.avx512 {
                return Err(EngineError::UnsupportedInstruction("AVX-512"));
            }
            if cfg!(feature = "avx512") {
                Ok(ResolvedIsa {
                    requested: selected,
                    kernel: Kernel::Avx512,
                    note: None,
                })
            } else if caps.avx2 {
                Ok(ResolvedIsa {
                    requested: selected,
                    kernel: Kernel::Avx2,
                    note: Some(String::from(
                        "AVX-512 detected; this build has no 512-bit kernel, so 256-bit kernels are used",
                    )),
                })
            } else {
                Err(EngineError::UnsupportedInstruction("AVX-512"))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Cache-bypass access primitives
// ---------------------------------------------------------------------------

/// Non-temporal store: the line is not left in cache for later writes.
///
/// # Safety
/// `p` must point to a writable, suitably aligned-tolerated `u64`.
#[cfg(target_arch = "x86_64")]
#[inline]
pub unsafe fn stream_store(p: *mut u64, v: u64) {
    use core::arch::x86_64::_mm_stream_si64;
    _mm_stream_si64(p as *mut i64, v as i64);
}

/// Read a word and flush its cache line, so the next read must come from
/// DRAM rather than from cache.
///
/// # Safety
/// `p` must point to a readable `u64` in mapped memory. `_mm_clflush` faults
/// on unmapped addresses, so callers must only pass pointers into a live region.
#[cfg(target_arch = "x86_64")]
#[inline]
pub unsafe fn stream_load(p: *const u64) -> u64 {
    use core::arch::x86_64::{_mm_clflush, _mm_cvtsi128_si64, _mm_loadl_epi64};
    let value = _mm_cvtsi128_si64(_mm_loadl_epi64(p as *const _)) as u64;
    _mm_clflush(p as *const u8);
    value
}

#[cfg(not(target_arch = "x86_64"))]
#[inline]
pub unsafe fn stream_store(p: *mut u64, v: u64) {
    core::ptr::write_volatile(p, v);
}

#[cfg(not(target_arch = "x86_64"))]
#[inline]
pub unsafe fn stream_load(p: *const u64) -> u64 {
    core::ptr::read_volatile(p)
}

/// Issue a store fence (no-op where the platform has none).
#[inline]
pub fn fence() {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        core::arch::x86_64::_mm_sfence();
    }
}

// ---------------------------------------------------------------------------
// Vector kernels: compare / fill up to eight words per call
// ---------------------------------------------------------------------------

/// Compare up to eight words against `expected`, returning the index of the
/// first mismatch, or `len` when they all match.
///
/// # Safety
/// `src` must point to at least `len` initialised words; `len <= 8`.
pub fn compare_block(
    src: *const u64,
    expected: &[u64; 8],
    len: usize,
    access: AccessMode,
    kernel: Kernel,
) -> usize {
    debug_assert!(len <= 8);
    #[cfg(not(target_arch = "x86_64"))]
    let _ = kernel;

    if access == AccessMode::Streaming {
        return unsafe { compare_streaming(src, expected, len) };
    }

    #[cfg(target_arch = "x86_64")]
    {
        match kernel {
            Kernel::Avx2 | Kernel::Avx512 if is_avx2() => unsafe {
                return compare_avx2(src, expected, len);
            },
            Kernel::Sse2 if is_sse2() => unsafe { return compare_sse2(src, expected, len) },
            _ => {}
        }
    }

    unsafe { compare_scalar(src, expected, len) }
}

/// Fill up to eight words with the matching entries of `values`.
///
/// # Safety
/// `dst` must point to at least `len` writable words; `len <= 8`.
pub fn fill_block(
    dst: *mut u64,
    values: &[u64; 8],
    len: usize,
    access: AccessMode,
    kernel: Kernel,
) {
    debug_assert!(len <= 8);
    #[cfg(not(target_arch = "x86_64"))]
    let _ = kernel;

    if access == AccessMode::Streaming {
        unsafe { fill_block_streaming(dst, values, len) };
        return;
    }

    #[cfg(target_arch = "x86_64")]
    {
        match kernel {
            Kernel::Avx2 | Kernel::Avx512 if is_avx2() => unsafe {
                fill_avx2(dst, values, len);
                return;
            },
            Kernel::Sse2 if is_sse2() => unsafe {
                fill_sse2(dst, values, len);
                return;
            },
            _ => {}
        }
    }

    unsafe { fill_scalar(dst, values, len) }
}

/// Fill `len` words with one repeated value.
///
/// # Safety
/// `dst` must point to `len` writable words.
pub fn fill_const_block(
    dst: *mut u64,
    value: u64,
    len: usize,
    access: AccessMode,
    kernel: Kernel,
) {
    #[cfg(not(target_arch = "x86_64"))]
    let _ = kernel;

    if access == AccessMode::Streaming {
        unsafe {
            for i in 0..len {
                stream_store(dst.add(i), value);
            }
        }
        return;
    }

    #[cfg(target_arch = "x86_64")]
    {
        match kernel {
            Kernel::Avx2 | Kernel::Avx512 if is_avx2() => unsafe {
                fill_const_avx2(dst, value, len);
                return;
            },
            Kernel::Sse2 if is_sse2() => unsafe {
                fill_const_sse2(dst, value, len);
                return;
            },
            _ => {}
        }
    }

    unsafe {
        for i in 0..len {
            core::ptr::write_volatile(dst.add(i), value);
        }
    }
}

#[inline]
unsafe fn compare_scalar(src: *const u64, expected: &[u64; 8], len: usize) -> usize {
    for i in 0..len {
        if core::ptr::read_volatile(src.add(i)) != expected[i] {
            return i;
        }
    }
    len
}

#[inline]
unsafe fn compare_streaming(src: *const u64, expected: &[u64; 8], len: usize) -> usize {
    for i in 0..len {
        if stream_load(src.add(i)) != expected[i] {
            return i;
        }
    }
    len
}

#[inline]
unsafe fn fill_scalar(dst: *mut u64, values: &[u64; 8], len: usize) {
    for i in 0..len {
        core::ptr::write_volatile(dst.add(i), values[i]);
    }
}

#[inline]
unsafe fn fill_block_streaming(dst: *mut u64, values: &[u64; 8], len: usize) {
    for i in 0..len {
        stream_store(dst.add(i), values[i]);
    }
}

// --- x86 / x86-64 ---------------------------------------------------------

#[cfg(target_arch = "x86_64")]
#[inline]
fn is_sse2() -> bool {
    is_x86_feature_detected!("sse2")
}

#[cfg(target_arch = "x86_64")]
#[inline]
fn is_avx2() -> bool {
    is_x86_feature_detected!("avx2")
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sse2")]
unsafe fn compare_sse2(src: *const u64, expected: &[u64; 8], len: usize) -> usize {
    use core::arch::x86_64::{
        __m128i, _mm_cmpeq_epi32, _mm_loadu_si128, _mm_movemask_epi8,
    };
    let mut i = 0;
    // Two words (128 bits) per iteration: compare both halves as 32-bit dwords,
    // which is equivalent to comparing the pair of u64 values.
    while i + 2 <= len {
        let a = _mm_loadu_si128(src.add(i) as *const __m128i);
        let b = _mm_loadu_si128(expected.as_ptr().add(i) as *const __m128i);
        let eq = _mm_cmpeq_epi32(a, b);
        if _mm_movemask_epi8(eq) != 0xFFFF {
            if core::ptr::read_volatile(src.add(i)) != expected[i] {
                return i;
            }
            if core::ptr::read_volatile(src.add(i + 1)) != expected[i + 1] {
                return i + 1;
            }
        }
        i += 2;
    }
    while i < len {
        if core::ptr::read_volatile(src.add(i)) != expected[i] {
            return i;
        }
        i += 1;
    }
    len
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn compare_avx2(src: *const u64, expected: &[u64; 8], len: usize) -> usize {
    use core::arch::x86_64::{
        __m256i, _mm256_cmpeq_epi64, _mm256_castsi256_pd, _mm256_loadu_si256, _mm256_movemask_pd,
    };
    let mut i = 0;
    while i + 4 <= len {
        let a = _mm256_loadu_si256(src.add(i) as *const __m256i);
        let b = _mm256_loadu_si256(expected.as_ptr().add(i) as *const __m256i);
        let eq = _mm256_cmpeq_epi64(a, b);
        let mask = _mm256_movemask_pd(_mm256_castsi256_pd(eq));
        if mask != 0b1111 {
            for k in i..(i + 4) {
                if core::ptr::read_volatile(src.add(k)) != expected[k] {
                    return k;
                }
            }
        }
        i += 4;
    }
    while i < len {
        if core::ptr::read_volatile(src.add(i)) != expected[i] {
            return i;
        }
        i += 1;
    }
    len
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sse2")]
unsafe fn fill_sse2(dst: *mut u64, values: &[u64; 8], len: usize) {
    use core::arch::x86_64::{__m128i, _mm_loadu_si128, _mm_storeu_si128};
    let mut i = 0;
    while i + 2 <= len {
        let v = _mm_loadu_si128(values.as_ptr().add(i) as *const __m128i);
        _mm_storeu_si128(dst.add(i) as *mut __m128i, v);
        i += 2;
    }
    while i < len {
        core::ptr::write_volatile(dst.add(i), values[i]);
        i += 1;
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn fill_avx2(dst: *mut u64, values: &[u64; 8], len: usize) {
    use core::arch::x86_64::{__m256i, _mm256_loadu_si256, _mm256_storeu_si256};
    let mut i = 0;
    while i + 4 <= len {
        let v = _mm256_loadu_si256(values.as_ptr().add(i) as *const __m256i);
        _mm256_storeu_si256(dst.add(i) as *mut __m256i, v);
        i += 4;
    }
    while i < len {
        core::ptr::write_volatile(dst.add(i), values[i]);
        i += 1;
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sse2")]
unsafe fn fill_const_sse2(dst: *mut u64, value: u64, len: usize) {
    use core::arch::x86_64::{__m128i, _mm_set1_epi64x, _mm_storeu_si128};
    let v = _mm_set1_epi64x(value as i64);
    let mut i = 0;
    while i + 2 <= len {
        _mm_storeu_si128(dst.add(i) as *mut __m128i, v);
        i += 2;
    }
    while i < len {
        core::ptr::write_volatile(dst.add(i), value);
        i += 1;
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn fill_const_avx2(dst: *mut u64, value: u64, len: usize) {
    use core::arch::x86_64::{__m256i, _mm256_set1_epi64x, _mm256_storeu_si256};
    let v = _mm256_set1_epi64x(value as i64);
    let mut i = 0;
    while i + 4 <= len {
        _mm256_storeu_si256(dst.add(i) as *mut __m256i, v);
        i += 4;
    }
    while i < len {
        core::ptr::write_volatile(dst.add(i), value);
        i += 1;
    }
}
