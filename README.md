# RAMTest

A native Windows memory stress tester: a minimalist alternative to Karhu RAM
Test. It allocates real physical memory, writes patterns, reads every word back
and compares, and reports coverage honestly. No account, no cloud, no network.

The engine is a separate Rust crate with no Tauri or Windows dependency, so
every pattern, the memory planner, the history store and the exports are unit
tested on any platform. The desktop app is a thin Tauri 2 host around it.

---

## Repository layout

```
crates/ramtest-engine/   the engine: allocation, patterns, coverage, runner, SQLite history, benchmark, export
crates/ramtest-cli/      `ramtest-cli`: scriptable test runner with meaningful exit codes
src-tauri/               Tauri 2 host: commands, Windows specifics (affinity, beep, HWiNFO), icons
src/                     React + TypeScript + Tailwind + shadcn/ui + Recharts interface
.github/workflows/       CI: engine tests on Linux, Windows build, release assets
```

---

## What the engine actually does

**Allocation.** `Region::allocate` takes a 4 KiB-aligned, zero-filled block from
the OS. Each worker owns exactly one region; no two threads share a buffer. The
memory planner (`memory::plan`) refuses an explicit request larger than what is
available after the reserve — at least 512 MiB and at least 15 % of available
memory stay with Windows. Automatic mode takes about 55 % of what is available.
Workers are reduced until each has at least 4 MiB, because a smaller share fits
in cache and would verify cache rather than RAM.

**Accesses.** Every read and write is a volatile pointer operation or a vector
kernel call over the real allocation — the optimiser can neither remove nor
merge them. Nothing in the engine simulates a loop.

**Coverage.** Coverage is the share of **4 KiB pages that were read back and
compared at least once** since the run started. A page is marked only after a
verification, never after a write. Because every pattern visits the whole
allocation with an index-driven rule (strided blocks, walking bits, carry
chains, address-derived data), coverage cannot be earned by re-testing a small
region, and because each worker's region is far larger than cache and is walked
in full passes, the pages are exercised from DRAM.

Each worker's bitmap is atomic and shared with the run, so the Testing page can
draw a live heatmap of the allocation: the `coverage_snapshot` command returns
the state of every page (not verified / partially verified / verified / a
mismatch was recorded), grouped into a bounded grid of cells per worker.

**Stop semantics.** A run that finished every iteration with no mismatch is
`completed` (a pass). A run stopped by the user, by a duration limit or by a
coverage target is `stopped` / `duration reached` / `coverage reached` — never
a pass. Any mismatch makes it `errors found`.

### Patterns

| Pattern | What it does |
| --- | --- |
| `pseudorandom` | Writes pseudo-random 64-bit words, reads back and compares. |
| `moving_inversions` | Fills, inverts every word *through memory* (read, invert, write), verifies against the pure inverted pattern, then adds one to the whole region as a big integer with a carry chain, so a cell that cannot carry is caught. Data-dependent writes expose faulty reads. |
| `walking_ones` / `walking_zeros` | A single set (or clear) bit at each of the 64 bit positions — 64 full passes each. |
| `checkerboard` | Alternating `0x5555…`/`0xAAAA…` words, then the complement of the whole pattern. |
| `address_dependent` | Each word holds a keyed hash of its own address: catches aliasing and address-line faults. |
| `block_stride` | 2 KiB blocks walked with stride 17 (coprime with 256), so consecutive accesses never share a cache set, bank or row region. |
| `retention` | Writes, holds (other workers keep hammering their regions), reads through the region, then verifies — exposes cells that cannot hold a value. |

### RNG

A word's value is a keyed SplitMix64 hash of its index (`rng::mix`), so it can be
recomputed in any order without replaying a stream. The base key comes from the
configured RNG: `seeded` (exactly reproducible), `fast` (ChaCha8 from the seed),
or `system` (OS entropy).

### Runtime instruction-set dispatch

The binary is built for baseline x86-64. CPUID is read at start (`arch::detect`)
and the kernel is chosen at runtime:

- `Auto` → AVX2 kernel when the CPU reports AVX2, else SSE2, else scalar;
- `Scalar` → always available, portable everywhere;
- `SSE2` / `AVX2` → refused with an error when the CPU does not report it;
- `AVX` → uses the SSE2 integer kernel (AVX has no 256-bit integer instructions);
- `AVX-512` → detected and reported; the 512-bit kernels are compiled only with
  the `avx512` Cargo feature (off by default so the crate builds on stable
  toolchains). Without it, an AVX-512 request runs the AVX2 kernel and the run
  carries a note saying so.

A vector kernel is only called after `is_x86_feature_detected!` confirms it, and
the scalar kernel is the fallback everywhere. **The engine never executes an
instruction the CPU has not reported.**

### Cache-bypass mode

On x86-64, bypass uses non-temporal stores (`_mm_stream_si64`) for writes and a
`CLFLUSH` after every read, so lines are not left in cache. It is **best effort
and cannot be guaranteed**: a CPU, a hypervisor or the OS may still retain lines,
and reads always pass through the cache hierarchy. `require` makes the run fail
to start instead of falling back; without it, the fallback is recorded in the
run's note.

### Pause, resume, stop, restart

Pause/resume/stop are atomics checked at every 4 KiB page boundary, so they take
effect within a page, not a sweep. Workers keep their buffers while paused.
`Test::join` releases every buffer; dropping a `Test` stops and joins its threads
so nothing is left allocated.

### Errors

Every mismatch increments a global counter and is recorded with: error number,
timestamp, elapsed time, coverage at that moment, worker, pattern, expected,
actual, XOR, address, page and word offset. The first 200 are kept as full
records; past that the run is marked truncated while the count keeps rising.

---

## Interface

- **Testing** (landing page) — starts a Standard test with no configuration at
  all. Large coverage ring, allocation/threads/duration/throughput/coverage/
  errors tiles, a per-page coverage heatmap, live throughput chart, run
  summary, optional HWiNFO sensors, and the expandable error log with copy and
  CSV/JSON export. The heatmap draws the allocation as a grid of 4 KiB pages
  that fills in as pages are verified, marks pages that produced a mismatch in
  the danger colour, and on hover shows the page range, its verified state and
  any error record on it (for allocations larger than the grid's cell budget a
  cell groups consecutive pages and the tooltip says how many).
- **Benchmark** — write/read/copy bandwidth and dependent-load latency, labelled
  *synthetic*, with a comparison chart and table against previous runs (stored
  locally).
- **History** — every finished run in SQLite: list, details, side-by-side
  compare, replay configuration, delete, clear, export CSV/JSON.
- **Settings** — memory, threads, affinity, instruction set, cache mode,
  stop-on-first-error, duration/coverage limits, pattern selection, iterations,
  retention hold, RNG and seed, beeps, autostart, HWiNFO, reduce motion, and
  named profiles (Quick, Standard, Extended, Maximum Coverage, Custom).
- **About** — what the test does, what coverage means, what a mismatch does and
  does not prove, machine details, data folder.

Dark by default, near-black surfaces, hairline borders, one restrained gold
accent, no gradients.

---

## Building

Requirements:

- Windows 10/11 x64 (to run); Windows 10+ with WebView2 (installed on Windows 11
  and current Windows 10) to run the desktop app
- Rust stable (MSVC toolchain) and the Visual Studio C++ build tools
- Node.js 20+
- For the installer: Tauri downloads NSIS itself during `tauri build`
- No other runtime dependency: SQLite is compiled in (`rusqlite` bundled)

```powershell
npm install
npm run build          # interface → dist/

# development (hot reload, needs the interface dev server)
npm run tauri dev

# release: portable exe + NSIS installer
npm run tauri build
#   portable exe : target/release/ramtest.exe
#   installer    : target/release/bundle/nsis/RAMTest_0.1.0_x64-setup.exe

# command line tool
cargo build --release -p ramtest-cli
#   target/release/ramtest-cli.exe

# engine tests (any platform)
cargo test -p ramtest-engine
```

`src-tauri/build.rs` draws the application icons at build time (PNG at several
sizes plus `icon.ico`) and then runs `tauri-build`, so no binary icons are
committed.

### Portable mode

Local data (history SQLite, settings) lives next to the executable when any of
these is true: `RAMTEST_DATA_DIR` is set, `RAMTEST_PORTABLE=1`, a file named
`ramtest.portable` sits next to the exe (the release zip contains one), or a
`data` folder already exists there. Otherwise it lives in
`%APPDATA%\RAMTest`. Nothing is ever sent anywhere.

### Command line

```
ramtest-cli run --memory 4096 --threads 8 --algorithm all --duration 3600 --json result.json --csv errors.csv
ramtest-cli run --profile extended --keep-going
ramtest-cli run --percent 60 --isa avx2 --bypass --require-bypass
ramtest-cli history --limit 20
ramtest-cli benchmark --memory 512
ramtest-cli info
```

Exit codes: `0` pass (every iteration finished, no mismatch), `1` mismatches
found, `2` configuration refused (bad value, memory too small, unsupported
instruction set), `3` stopped before finishing (duration or coverage limit),
`4` internal failure.

---

## HWiNFO sensors (optional)

When HWiNFO is running with shared memory support, RAMTest maps
`Global\HWiNFO_SENS_SM2` read-only and picks CPU temperature, CPU package
power, CPU clock and DIMM temperature by their labels and units. Fields HWiNFO
does not publish stay blank; when the section is absent or has another layout,
nothing is shown. The integration is never required for a test.

---

## Continuous integration

`.github/workflows/build.yml`:

1. **engine** (ubuntu-latest) — `cargo test -p ramtest-engine` and builds the
   CLI, proving the engine has no Windows or Tauri dependency.
2. **windows** (windows-latest) — builds the interface, runs the engine tests on
   Windows, runs `tauri build` (portable exe + NSIS installer), builds the CLI,
   collects `RAMTest-<version>-portable.exe`, `RAMTest-<version>-portable.zip`
   (exe + CLI + `ramtest.portable` marker), `RAMTest-<version>-setup.exe` and
   `ramtest-cli-<version>.exe`, uploads them as workflow artifacts, and
   publishes them as GitHub release assets under the tag `v<version>` (or the
   pushed `v*` tag). Releases:
   <https://github.com/ASDASDASDSADASD11/RAMTest/releases>.

---

## What was and was not verified

This source was written without a Windows machine and without running a Rust or
Node toolchain, so:

- **Not compiled here.** The CI workflow above is the first place it compiles.
  Expect possible fix-ups on the first run; the engine is the part most likely
  to compile cleanly first because it is pure Rust with bundled SQLite.
- **Engine logic is covered by unit tests** that CI runs on Linux and Windows:
  every pattern is tested for silence on healthy memory and for detecting a
  single flipped bit injected between write and read-back; coverage is tested to
  require a read-back; the memory planner, history round-trip, export escaping,
  RNG determinism and gate stop-on-error are tested.
- **HWiNFO integration** was written against the published shared-memory layout
  but could not be exercised against a running HWiNFO. It fails closed (shows
  nothing) when the layout differs.
- **AVX-512 512-bit kernels** are not included in the default build (the crate
  builds with the AVX2 kernels for an AVX-512 request and says so in the run
  note); the `avx512` Cargo feature exists for that work but is untested.
- **Cache bypass, CPU affinity, thread priority, beeps and the NSIS bundling**
  are Windows-only paths that CI builds but that were not exercised at runtime.

## Known limitations

- The address reported for a fault is the process-visible virtual address, not
  the physical DIMM/row/column (a user-mode program cannot read that mapping).
- The benchmark is synthetic and depends on cache, thread count and system load.
- Pause/resume/stop take effect at page boundaries; a pattern in the middle of
  a page finishes that page first.
