//! The allocation a worker tests, and the access primitives used on it.
//!
//! Every access goes through a volatile pointer operation or a vector kernel, so
//! the optimiser can neither elide nor merge them: a memory test whose loads
//! were optimised away would be a loop doing nothing.
//!
//! Reads and writes are `&self`/`&mut self` methods on the region, and the
//! engine keeps exactly one `Region` per worker — no two threads ever hold the
//! same region, which is why the unsafe reads below are not a data race.

use std::alloc::{alloc_zeroed, dealloc, Layout};
use std::ptr::NonNull;

use crate::arch::{self, AccessMode};
use crate::config::Kernel;
use crate::error::EngineError;

/// The coverage granularity: one bit per 4 KiB page of the allocation.
pub const PAGE_BYTES: usize = 4096;
pub const PAGE_WORDS: usize = PAGE_BYTES / 8;

/// Buffers are 4 KiB aligned, so they can be mlocked and page-mapped cleanly.
const ALIGNMENT: usize = 4096;

/// A page-aligned, zero-filled block of memory owned by one worker.
pub struct Region {
    ptr: NonNull<u64>,
    layout: Layout,
    words: usize,
}

// The region is moved to its worker thread before it is touched, and only that
// thread ever reads or writes it afterwards.
unsafe impl Send for Region {}

impl Region {
    /// Allocate `bytes`, rounded up to whole pages, zero-filled and committed.
    ///
    /// Allocation uses `alloc_zeroed`, which on Windows maps and commits
    /// private pages (the zero fill is done by the OS on first touch). Failure
    /// is reported, never hidden by retrying a smaller size behind the caller's
    /// back.
    pub fn allocate(bytes: usize) -> Result<Self, EngineError> {
        let requested_mib = (bytes as u64 + (1 << 20) - 1) >> 20;
        let rounded = bytes
            .max(PAGE_BYTES)
            .checked_add(ALIGNMENT - 1)
            .ok_or(EngineError::AllocationFailed {
                requested_mib,
            })?
            & !(ALIGNMENT - 1);

        let layout = Layout::from_size_align(rounded, ALIGNMENT).map_err(|_| {
            EngineError::AllocationFailed {
                requested_mib,
            }
        })?;

        let raw = unsafe { alloc_zeroed(layout) } as *mut u64;
        let ptr = NonNull::new(raw).ok_or(EngineError::AllocationFailed {
            requested_mib,
        })?;

        Ok(Self {
            ptr,
            layout,
            words: rounded / 8,
        })
    }

    #[inline]
    pub fn words(&self) -> usize {
        self.words
    }

    pub fn bytes(&self) -> usize {
        self.words * 8
    }

    /// The address of the first word, as the CPU sees it. Used as the base of
    /// every reported fault address.
    #[inline]
    pub fn base_address(&self) -> u64 {
        self.ptr.as_ptr() as usize as u64
    }

    /// Fault every page in before the test starts, so a page-fault storm does
    /// not distort the first sweep's throughput.
    pub fn touch(&mut self) {
        let ptr = self.ptr.as_ptr();
        for i in 0..self.words {
            unsafe { core::ptr::write_volatile(ptr.add(i), 0) };
        }
        for i in 0..self.words {
            unsafe { core::ptr::read_volatile(ptr.add(i)) };
        }
    }

    /// Read one word.
    ///
    /// # Panics
    /// Debug builds assert the index is inside the region.
    #[inline]
    pub fn read(&self, index: usize, access: AccessMode) -> u64 {
        debug_assert!(index < self.words);
        let p = unsafe { self.ptr.as_ptr().add(index) };
        match access {
            AccessMode::Normal => unsafe { core::ptr::read_volatile(p) },
            AccessMode::Streaming => unsafe { arch::stream_load(p) },
        }
    }

    /// Write one word.
    #[inline]
    pub fn write(&mut self, index: usize, value: u64, access: AccessMode) {
        debug_assert!(index < self.words);
        let p = unsafe { self.ptr.as_ptr().add(index) };
        match access {
            AccessMode::Normal => unsafe { core::ptr::write_volatile(p, value) },
            AccessMode::Streaming => unsafe { arch::stream_store(p, value) },
        }
    }

    /// Write `len` words with values produced from their absolute word index.
    pub fn fill_with<F>(&mut self, start: usize, len: usize, mut generate: F, access: AccessMode, kernel: Kernel)
    where
        F: FnMut(usize) -> u64,
    {
        let mut values = [0u64; 8];
        let mut i = 0;
        while i < len {
            let n = core::cmp::min(8, len - i);
            for k in 0..n {
                values[k] = generate(start + i + k);
            }
            let dst = unsafe { self.ptr.as_ptr().add(start + i) };
            arch::fill_block(dst, &values, n, access, kernel);
            i += n;
        }
    }

    /// Write `len` words with the same value.
    pub fn fill_const(&mut self, start: usize, len: usize, value: u64, access: AccessMode, kernel: Kernel) {
        debug_assert!(start + len <= self.words);
        let dst = unsafe { self.ptr.as_ptr().add(start) };
        arch::fill_const_block(dst, value, len, access, kernel);
    }

    /// Compare `len` words against values produced from their absolute index.
    ///
    /// Returns the absolute word index of the first mismatch, or `None`.
    pub fn verify_with<F>(
        &self,
        start: usize,
        len: usize,
        mut generate: F,
        access: AccessMode,
        kernel: Kernel,
    ) -> Option<usize>
    where
        F: FnMut(usize) -> u64,
    {
        let mut expected = [0u64; 8];
        let mut i = 0;
        while i < len {
            let n = core::cmp::min(8, len - i);
            for k in 0..n {
                expected[k] = generate(start + i + k);
            }
            let src = unsafe { self.ptr.as_ptr().add(start + i) };
            let mismatch = arch::compare_block(src, &expected, n, access, kernel);
            if mismatch < n {
                return Some(start + i + mismatch);
            }
            i += n;
        }
        None
    }

    /// Invert every word in place, reading through memory first.
    pub fn invert(&mut self, start: usize, len: usize, access: AccessMode) {
        for i in start..(start + len) {
            let value = self.read(i, access);
            self.write(i, !value, access);
        }
    }

    /// Add `1` to the whole range as one little-endian big integer, writing
    /// every word through memory, so the carry crosses word boundaries.
    ///
    /// Returns the carry that would have left the range.
    pub fn increment(&mut self, start: usize, len: usize, access: AccessMode) -> bool {
        let mut carry = 1u64;
        for i in start..(start + len) {
            let value = self.read(i, access);
            let (sum, overflow) = value.overflowing_add(carry);
            self.write(i, sum, access);
            carry = u64::from(overflow);
            if carry == 0 {
                break;
            }
        }
        carry != 0
    }
}

impl Drop for Region {
    fn drop(&mut self) {
        unsafe { dealloc(self.ptr.as_ptr() as *mut u8, self.layout) };
    }
}
