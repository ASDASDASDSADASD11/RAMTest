//! Coverage: which parts of an allocation have been verified at least once,
//! and which pages produced a mismatch.
//!
//! Coverage is counted in 4 KiB pages. A page is marked when a verification
//! sweep *compares* a word in it — writing alone does not count, because a
//! written value that is never read back proves nothing about the cell.
//!
//! The walk is deliberately order-independent: every algorithm visits the whole
//! range with an index-driven pattern (striding blocks, walking bits, carries),
//! so coverage cannot be earned by hammering one small region, and consecutive
//! reads of neighbouring words are interleaved with a full pass over memory, so
//! a cache-resident subset cannot be verified repeatedly instead of DRAM. See
//! `README.md` for the measured-throughput and coverage caveats.
//!
//! The bitmap is atomic so the running workers can mark pages without locks
//! while the interface takes a snapshot for the coverage heatmap.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub const PAGE_WORDS: usize = crate::region::PAGE_WORDS;

/// One worker's verification and error bitmaps, one bit per 4 KiB page.
pub struct CoverageMap {
    bits: Vec<AtomicU64>,
    error_bits: Vec<AtomicU64>,
    pages: usize,
    verified: AtomicUsize,
    error_pages: AtomicUsize,
}

impl CoverageMap {
    pub fn new(words: usize) -> Self {
        let pages = words.div_ceil(PAGE_WORDS).max(1);
        let words_needed = pages.div_ceil(64);
        let mut bits = Vec::with_capacity(words_needed);
        let mut error_bits = Vec::with_capacity(words_needed);
        for _ in 0..words_needed {
            bits.push(AtomicU64::new(0));
            error_bits.push(AtomicU64::new(0));
        }
        Self {
            bits,
            error_bits,
            pages,
            verified: AtomicUsize::new(0),
            error_pages: AtomicUsize::new(0),
        }
    }

    pub fn pages(&self) -> usize {
        self.pages
    }

    #[inline]
    fn locate(&self, word_index: usize) -> Option<(usize, u64)> {
        let page = word_index / PAGE_WORDS;
        if page >= self.pages {
            return None;
        }
        Some((page / 64, 1u64 << (page % 64)))
    }

    /// Mark the page holding `word_index` as verified.
    #[inline]
    pub fn mark(&self, word_index: usize) {
        let Some((word, mask)) = self.locate(word_index) else {
            return;
        };
        let slot = &self.bits[word];
        if slot.load(Ordering::Relaxed) & mask != 0 {
            return;
        }
        let previous = slot.fetch_or(mask, Ordering::Relaxed);
        if previous & mask == 0 {
            self.verified.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Mark the page holding `word_index` as having produced a mismatch.
    #[inline]
    pub fn mark_error(&self, word_index: usize) {
        let Some((word, mask)) = self.locate(word_index) else {
            return;
        };
        let slot = &self.error_bits[word];
        if slot.load(Ordering::Relaxed) & mask != 0 {
            return;
        }
        let previous = slot.fetch_or(mask, Ordering::Relaxed);
        if previous & mask == 0 {
            self.error_pages.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Pages verified so far.
    pub fn verified_pages(&self) -> usize {
        self.verified.load(Ordering::Relaxed)
    }

    /// Pages that produced at least one mismatch.
    pub fn error_pages(&self) -> usize {
        self.error_pages.load(Ordering::Relaxed)
    }

    /// Is this page (0-based within the worker's region) verified?
    #[inline]
    pub fn is_verified(&self, page: usize) -> bool {
        if page >= self.pages {
            return false;
        }
        (self.bits[page / 64].load(Ordering::Relaxed) >> (page % 64)) & 1 == 1
    }

    /// Did this page produce a mismatch?
    #[inline]
    pub fn is_error(&self, page: usize) -> bool {
        if page >= self.pages {
            return false;
        }
        (self.error_bits[page / 64].load(Ordering::Relaxed) >> (page % 64)) & 1 == 1
    }

    /// Fraction verified, 0.0..=1.0.
    pub fn fraction(&self) -> f64 {
        if self.pages == 0 {
            return 0.0;
        }
        self.verified_pages() as f64 / self.pages as f64
    }
}

/// The bitmaps of a run, kept after it ends so the heatmap can still be drawn.
///
/// Cloning it is cheap: the maps are shared with the workers through `Arc`.
#[derive(Clone)]
pub struct CoverageSource {
    pub maps: Vec<Arc<CoverageMap>>,
    pub bases: Vec<u64>,
    pub shares: Vec<u64>,
}

impl CoverageSource {
    pub fn empty() -> Self {
        Self {
            maps: Vec::new(),
            bases: Vec::new(),
            shares: Vec::new(),
        }
    }

    /// Build the heatmap grid: the whole allocation split into cells, each
    /// cell covering `stride_pages` consecutive 4 KiB pages.
    ///
    /// `columns` and `max_cells` are hints from the interface; the grid never
    /// exceeds `max_cells` cells (and is clamped to a sane range), so a 64 GiB
    /// allocation costs the same payload as a 64 MiB one. `stride_pages` says
    /// how many pages a cell covers — it is 1 whenever the allocation is small
    /// enough for one cell per page.
    pub fn snapshot(&self, columns: usize, max_cells: usize) -> CoverageSnapshot {
        let columns = columns.clamp(16, 256);
        let max_cells = max_cells.clamp(256, 65_536);

        let mut total_pages = 0usize;
        let mut workers = Vec::with_capacity(self.maps.len());
        for (index, map) in self.maps.iter().enumerate() {
            let pages = map.pages();
            workers.push(WorkerCoverage {
                worker: index,
                base_address: self.bases.get(index).copied().unwrap_or(0),
                bytes: self
                    .shares
                    .get(index)
                    .copied()
                    .unwrap_or((pages * PAGE_WORDS * 8) as u64),
                pages,
                first_page: total_pages,
                verified_pages: map.verified_pages(),
                error_pages: map.error_pages(),
            });
            total_pages += pages;
        }

        let stride = ((total_pages + max_cells - 1) / max_cells).max(1);
        let used_cells = ((total_pages + stride - 1) / stride).max(1);
        let rows = used_cells.div_ceil(columns).max(1);
        let cell_count = rows * columns;

        let mut verified_counts = vec![0u32; cell_count];
        let mut error_counts = vec![0u32; cell_count];

        for worker in &workers {
            let Some(map) = self.maps.get(worker.worker) else {
                continue;
            };
            for local in 0..worker.pages {
                let global = worker.first_page + local;
                let cell = global / stride;
                if cell >= cell_count {
                    continue;
                }
                if map.is_error(local) {
                    error_counts[cell] += 1;
                    verified_counts[cell] += 1;
                } else if map.is_verified(local) {
                    verified_counts[cell] += 1;
                }
            }
        }

        let mut cells = String::with_capacity(cell_count);
        for cell in 0..cell_count {
            let start = cell * stride;
            let end = ((cell + 1) * stride).min(total_pages);
            let size = end.saturating_sub(start);
            let state = if error_counts[cell] > 0 {
                '3'
            } else if size == 0 || verified_counts[cell] == 0 {
                '0'
            } else if verified_counts[cell] as usize >= size {
                '2'
            } else {
                '1'
            };
            cells.push(state);
        }

        let verified_pages = workers.iter().map(|worker| worker.verified_pages).sum();
        let error_pages = workers.iter().map(|worker| worker.error_pages).sum();

        CoverageSnapshot {
            columns,
            rows,
            stride_pages: stride,
            cells,
            total_pages,
            verified_pages,
            error_pages,
            workers,
        }
    }
}

/// Where one worker's region sits inside the whole allocation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkerCoverage {
    pub worker: usize,
    pub base_address: u64,
    pub bytes: u64,
    pub pages: usize,
    /// Global page index where this worker's region starts.
    pub first_page: usize,
    pub verified_pages: usize,
    pub error_pages: usize,
}

/// The heatmap grid, one character per cell:
/// `0` not verified, `1` partially verified, `2` fully verified,
/// `3` a mismatch was recorded in the cell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoverageSnapshot {
    pub columns: usize,
    pub rows: usize,
    /// 4 KiB pages covered by one cell (1 means one page per cell).
    pub stride_pages: usize,
    pub cells: String,
    pub total_pages: usize,
    pub verified_pages: usize,
    pub error_pages: usize,
    pub workers: Vec<WorkerCoverage>,
}

impl CoverageSnapshot {
    /// The state of one cell: 0..=3 as documented on [`CoverageSnapshot`].
    pub fn cell(&self, index: usize) -> u8 {
        self.cells
            .as_bytes()
            .get(index)
            .map(|byte| byte.saturating_sub(b'0'))
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marking_is_idempotent_and_per_page() {
        let map = CoverageMap::new(4 * PAGE_WORDS);
        assert_eq!(map.pages(), 4);
        map.mark(0);
        map.mark(1);
        assert_eq!(map.verified_pages(), 1);
        map.mark(PAGE_WORDS);
        assert_eq!(map.verified_pages(), 2);
        assert!((map.fraction() - 0.5).abs() < f64::EPSILON);
        // Out of range marks are ignored, not panics.
        map.mark(usize::MAX / 2);
        assert_eq!(map.verified_pages(), 2);
        assert!(map.is_verified(0));
        assert!(!map.is_verified(2));
    }

    #[test]
    fn error_pages_are_tracked_separately() {
        let map = CoverageMap::new(4 * PAGE_WORDS);
        map.mark(0);
        map.mark_error(0);
        map.mark_error(PAGE_WORDS * 3);
        map.mark_error(PAGE_WORDS * 3);
        assert_eq!(map.verified_pages(), 1);
        assert_eq!(map.error_pages(), 2);
        assert!(map.is_error(0));
        assert!(map.is_error(3));
        assert!(!map.is_error(1));
        // Marking an error does not fake coverage: page 3 is an error but was
        // never verified.
        assert!(!map.is_verified(3));
    }

    #[test]
    fn snapshot_marks_the_whole_allocation_as_cells() {
        let map = Arc::new(CoverageMap::new(16 * PAGE_WORDS));
        for page in 0..8 {
            map.mark(page * PAGE_WORDS);
        }
        map.mark_error(6 * PAGE_WORDS);

        let source = CoverageSource {
            maps: vec![map],
            bases: vec![0x1000],
            shares: vec![(16 * PAGE_WORDS * 8) as u64],
        };
        let snapshot = source.snapshot(16, 256);

        assert_eq!(snapshot.total_pages, 16);
        assert_eq!(snapshot.stride_pages, 1);
        assert_eq!(snapshot.verified_pages, 8);
        assert_eq!(snapshot.error_pages, 1);
        assert_eq!(snapshot.workers.len(), 1);
        assert_eq!(snapshot.workers[0].first_page, 0);
        assert_eq!(snapshot.workers[0].base_address, 0x1000);
        for page in 0..8 {
            let expected = if page == 6 { 3 } else { 2 };
            assert_eq!(snapshot.cell(page), expected, "page {page}");
        }
        for page in 8..16 {
            assert_eq!(snapshot.cell(page), 0, "page {page}");
        }
        assert_eq!(snapshot.cell(10_000), 0);
    }

    #[test]
    fn large_allocations_are_grouped_into_a_bounded_grid() {
        // 8 GiB in one region: two million pages must not become two million
        // cells.
        let pages = 8 * 1024 * 1024 / 4;
        let map = Arc::new(CoverageMap::new(pages * PAGE_WORDS));
        for page in 0..(pages / 2) {
            map.mark(page * PAGE_WORDS);
        }
        map.mark_error((pages - 1) * PAGE_WORDS);

        let source = CoverageSource {
            maps: vec![map],
            bases: vec![0x1000],
            shares: vec![8u64 << 30],
        };
        let snapshot = source.snapshot(192, 12_288);

        assert_eq!(snapshot.total_pages, pages);
        assert!(snapshot.cells.len() <= 12_288, "cells: {}", snapshot.cells.len());
        assert_eq!(snapshot.columns, 192);
        assert!(snapshot.stride_pages > 1);
        assert_eq!(snapshot.error_pages, 1);

        // The first cell is fully verified, the cell holding the last page
        // carries the error, a cell in the unverified half is empty, and the
        // padding cells after the allocation stay empty.
        assert_eq!(snapshot.cell(0), 2);
        let error_cell = (pages - 1) / snapshot.stride_pages;
        assert_eq!(snapshot.cell(error_cell), 3);
        let middle = snapshot.cells.len() / 2 + 1;
        assert_eq!(snapshot.cell(middle), 0);
        let last = snapshot.cells.len() - 1;
        assert!(last > error_cell);
        assert_eq!(snapshot.cell(last), 0);
    }

    #[test]
    fn snapshot_splits_across_workers() {
        let first = Arc::new(CoverageMap::new(4 * PAGE_WORDS));
        let second = Arc::new(CoverageMap::new(4 * PAGE_WORDS));
        first.mark(0);
        second.mark(0);
        second.mark_error(PAGE_WORDS);

        let source = CoverageSource {
            maps: vec![first, second],
            bases: vec![0x1000, 0x5000],
            shares: vec![(4 * PAGE_WORDS * 8) as u64, (4 * PAGE_WORDS * 8) as u64],
        };
        let snapshot = source.snapshot(16, 256);
        assert_eq!(snapshot.total_pages, 8);
        assert_eq!(snapshot.workers.len(), 2);
        assert_eq!(snapshot.workers[0].first_page, 0);
        assert_eq!(snapshot.workers[1].first_page, 4);
        assert_eq!(snapshot.cell(0), 2);
        assert_eq!(snapshot.cell(4), 2);
        assert_eq!(snapshot.cell(5), 3);
        assert_eq!(snapshot.cell(1), 0);
    }
}
