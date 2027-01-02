# RinGoTo — Design Specification for an Apple II / IIe Emulator on X68000

December 28, 2026 · @toyoshim

## Purpose and Assumptions

Build a cycle-accurate Apple II series emulator on real Sharp X68000 hardware using **Aun (`toyoshim-i/aun`, `m68k` backend)** that achieves full real-time synchronization on hosts with sufficient speed. On slower hosts, execution must still remain completely accurate, simply running slower than real time.

**Guest**: The first milestone targets an Apple II Plus equivalent (6502, 48 KB RAM + 16 KB Language Card, 2× Disk II drives, speaker, paddles). With **Apple IIe (Enhanced IIe: 65C02, 128 KB Main/Aux RAM, 80-column text, DHGR/DLGR, MouseText, internal/slot ROM switching) planned from the outset**, the foundational architecture is designed so it will not need a rewrite (128 KB physical memory layout, MMU page-table switching, physical-address dirty tracking, swappable 6502/65C02 dispatch tables, and two decoupled video renderers).

**Host**: Runs as a `.X` executable on Human68k and operates the hardware directly in supervisor mode. Interrupt vectors and CRTC settings are cleanly restored upon exit. At least 2 MB of RAM is recommended (128 KB guest RAM + ~470 KB for two nibblized disks + LUTs fit under ~1 MB). Users supply their own Apple II / IIe ROM images.

**Implementation Language and Optimization Policy**:
- Write in **pure Aun** by default (making full use of Aun's whole-program optimization, static RAM placement, and first-class state machines).
- Only consider localized inline assembly optimization if Phase 0–1 measurements show that generated code falls short of performance targets in areas such as 6502 fixed register allocation, indexed addressing, or VRAM transfer loops.
- Keep the Aun compiler checked out in `third_party/aun`, developing while inspecting actual compiler capabilities, syntax, and generated code, and filing issues for missing features or improvements backed by concrete measurements.

**Success Criteria**:
- DOS 3.3 and ProDOS disk images boot cleanly on all target machines, including 10 MHz models (regardless of speed).
- X68030-class machines and above sustain 100% real-time speed without breaking speaker audio.
- Static frames perform **0 words** of VRAM writes.
- Subsequent phases naturally extend to Enhanced IIe (65C02 / 128 KB / 80-column / DHGR).

---

## Design Principles

On slower machines, the bottleneck is consistently 6502 core throughput rather than display bus bandwidth. Concentrate optimization effort on the CPU core while keeping video and I/O simple.

1. **Correctness is determined solely by emulated time.** Everything that affects program behavior—disks, speaker, paddles, VBL/floating bus—operates strictly on the 6502/65C02 cycle counter, never wall-clock time.
2. **Display and host I/O run in real time.** Screen commits, keyboard scanning, and audio output follow host VSYNC. Even when emulated time lags behind, real-time tasks continue uninterrupted.
3. **Render only modified screen regions.** Writes to Apple video memory merely record per-scanline dirty ranges in physical memory; on VSYNC, those spans are straightforwardly drawn to graphic VRAM. Because the writer is a 1 MHz 6502, the per-frame mutation volume has a natural upper bound—no shadow-buffer comparisons or draw-budget throttling are needed.
4. **Perform mode/page switches via hardware registers (standard path).** Switching among 40-column TEXT / LORES / HIRES and flipping pages uses hardware display ON/OFF across 4 16-color GVRAM pages, requiring zero redraw.
5. **Evaluate I/O lazily.** Device state is computed on demand from the cycle counter at the instant an I/O address is accessed, minimizing periodic events.
6. **Follow accelerator-safe conventions.** No self-modifying code. Never use instructions unimplemented on 68060 (such as `MOVEP`). Keep the core and dispatch tables small enough to stay cache-resident. Place working memory in high memory when available.
7. **Avoid DMA in principle.** Memory regions touched by DMA are marked non-cacheable by accelerator cache controllers, DMA speed offers little advantage over CPU transfers, and high memory is invisible to the DMAC. Restrict DMA to ADPCM audio output only, using a dedicated buffer in main memory kept separate from the core and lookup tables.

---

## Overall Architecture

Divide the system into an **Emulated-Time Domain** and a **Real-Time Domain**, restricting their interface to three shared structures: Apple physical memory with dirty ranges, soft-switch state, and timestamped event queues.

```mermaid
flowchart LR
  subgraph EMU["Emulated-Time Domain"]
    CPU["6502 / 65C02 Core<br/>Cycle Counter"]
    MEM["MMU / Memory Map<br/>Soft Switches"]
    DSK["Disk II<br/>Lazy Evaluation"]
  end
  subgraph IF["Interface"]
    SH["Apple Physical RAM 128KB<br/>Per-Row Dirty Ranges"]
    EV["Speaker<br/>Toggle Timestamps"]
  end
  subgraph RT["Real-Time Domain"]
    VS["VSYNC Interrupt<br/>Cycle Budget"]
    VID["Video Commit<br/>Standard / Hi-Res Renderer"]
    AUD["Audio Output<br/>FM / ADPCM"]
    KEY["Key / Joypad Scan"]
  end
  CPU --> MEM --> SH --> VID
  MEM --> DSK
  MEM --> EV --> AUD
  VS --> CPU
  KEY --> MEM
```

Execution runs in a single main loop while keeping interrupt handlers minimal. The VSYNC interrupt simply increments the frame counter, adds to the cycle budget, and sets a flag. All heavy work occurs in the main loop at CPU slice boundaries.

| Component | Domain | Time Base |
| --- | --- | --- |
| 6502/65C02, MMU, soft switches | Emulated time | Cycle counter |
| Disk II rotational position | Emulated time | Elapsed cycles since motor ON |
| Speaker toggle timestamps, paddle timers | Emulated time | Cycle counter |
| VBL phase (incl. `$C019`), floating bus | Emulated time | `cycles mod 17,030` |
| `FLASH` blink phase | Emulated time | Emulated frame count (applied on VSYNC) |
| Video commit, key scanning, audio output | Real time | Host VSYNC |

---

## Time Management

The VSYNC interrupt "rations" cycles proportional to real time, and the CPU core "consumes" them. As long as the CPU keeps up with the ration, both domains stay synchronized; when it falls behind, only emulated time slows down.

**Representing emulated time**: Subtract instruction cycles from the remaining slice budget and exit the slice when the counter goes negative. Absolute time is computed as `slice_end_time - remaining_cycles`. I/O handlers receive a constant intra-instruction cycle offset so mid-instruction bus accesses have exact timestamps.

**Cycle ration**: The Apple II effective clock is ~1,020,484 Hz, with 17,030 cycles per frame (~59.92 Hz). X68000 VSYNC runs at ~55.46 Hz (31 kHz mode) or ~61.46 Hz (15 kHz mode), so the rates do not match directly. In 31 kHz mode, each VSYNC grants roughly 18,400 cycles. Fractional remainders are absorbed with an error-accumulating adder to eliminate long-term drift.

**Slices**: Slice length is the minimum of "cycles until the next emulated event" and an upper cap. On slower machines, capping slices around 512–1,024 cycles ensures real-time processing starts within a few milliseconds of VSYNC. On faster machines, the cap can extend up to a full frame.

```mermaid
stateDiagram-v2
  SYNC: "SYNC (Tracking cycle budget)"
  LAG: "LAG (Emulated time lagging)"
  TURBO: "TURBO (Ignoring cycle budget)"
  SYNC --> LAG: Debt exceeds 1 frame
  LAG --> SYNC: Debt cleared
  SYNC --> TURBO: Disk motor ON (optional)
  TURBO --> SYNC: Motor OFF
```

This `SYNC / LAG / TURBO` state machine is modeled using Aun's first-class `machine` construct.

| State | CPU | Video | Audio |
| --- | --- | --- | --- |
| `SYNC` | Executes rationed cycles, waits for VSYNC when ahead | Committed every VSYNC | FM synth (default) or ADPCM |
| `LAG` | Runs continuously; debt capped at 2 frames | Committed every VSYNC (dirty ranges only) | FM synth: pitch stays accurate, only tempo stretches |
| `TURBO` | Ignores budget, runs full speed | Once every few frames | Muted |

**Keep emulated events minimal**: The only scheduled events are slice caps, frame boundaries (every 17,030 cycles), and future interrupt sources (Mouse card, Mockingboard). Disks, speaker, and paddles use lazy evaluation with no scheduled events.

---

## 6502 / 65C02 CPU Core

Most total execution time is spent here. Start with a pure Aun implementation, then optimize (either via Aun compiler improvements or localized assembly) based on Phase 0–1 benchmarks and generated-assembly inspection.

### Target 68000 Register Allocation

| 68000 Register | Purpose |
| --- | --- |
| `A0` | 6502 `PC` held as a host pointer; fetches via `(a0)+` |
| `A1` | Scratch pointer for effective-address calculation |
| `A2` / `A3` | Zero-page base / Stack-page base (IIe `ALTZP` handled by swapping bases) |
| `A4` / `A5` | Read page table / Write page table |
| `A6` | Jump table base |
| `D0` | Opcode / scratch (upper bits always 0) |
| `D1–D4` | `A`, `X`, `Y`, `SP` (`SP` upper byte kept 0 to guarantee `$0100–$01FF` wrap) |
| `D5` | Last result byte for lazy `N`/`Z` flag evaluation |
| `D6` | `C`, `V`, `D`, `I` flags |
| `D7` | Remaining cycles in current slice |

### Key Design Details

- **Dispatch strategy**: A **256-entry word offset table** is the primary candidate—it lets 6502 and 65C02 (Enhanced IIe) share handler bodies while swapping tables, and keeps the core + table compact enough for CPU caches (targeting `<= 8 KB` total). Phase 0 benchmarks Aun's `match` codegen against fixed-stride dispatch.
- **Cycle accounting**: Each instruction handler subtracts its base cycle count; extra cycles for page crossings, taken branches, and 65C02 BCD are subtracted only on those paths. The loop exits the slice once `D7` goes negative.
- **PC handling**: `PC` advances directly as a host pointer and is only re-resolved through the page table on control transfers (`JMP`/`JSR`/`RTS`/`RTI`/branches) and bank switches. Language Card Bank 2 (`$D000–$DFFF`) is placed contiguously immediately before `$E000–$FFFF`.
- **68000 index sign-extension trick**: When page-table entries store `page_base - page_addr` so a 16-bit guest address can index directly via `(a1, d0.w)`, the 68000 sign-extends `d0.w` (making `$8000–$FFFF` negative). **Pre-compensating entries at `$8000` and above by adding `+65536` when building the page table** allows `.w` indexing to work accurately without zero-extending the upper word.
- **Fast path vs. slow path (sign-bit check)**:
  - Normal RAM uses positive pointers; ROM writes point to a real 256-byte dummy discard page with a positive pointer so they are harmlessly absorbed on the fast path.
  - Negative pointers (`bit 31 = 1`) trigger the slow path **only** for **video writes** and **I/O (`$C000–$C0FF` plus IIe `$C3xx`/`$CFFF` hooks)**.
  - Memory allocation at startup (including high memory) verifies that `bit 31 == 0` for all allocated addresses.
- **6502 / 65C02 specifics**:
  - **Decimal Mode (`ADC`/`SBC`)**: Because 68000 `ABCD`/`SBCD` differ in `N`/`V`/`Z` semantics, branch to a dedicated helper when `D = 1` to accurately implement both NMOS 6502 and 65C02 (valid `N`/`V`/`Z`, `+1` cycle).
  - **Wraparound rules**: Strictly enforce zero-page wrap for `(zp,X)` / `(zp),Y`, NMOS 6502 `JMP ($xxFF)` page-boundary wrap (fixed on 65C02), and stack `$0100–$01FF` wrap.
- **Verification**: Pass Klaus Dormann's 6502 / 65C02 functional tests and cross-check instruction cycle counts against reference cycle-accurate traces.

---

## Memory Map, MMU, and Soft Switches (IIe 128 KB Ready)

Maintain separate 256-entry Read and Write page tables so bank switching only updates table entries (or swaps table templates) without copying memory.

### Physical Memory Layout (128 KB Allocated Upfront)

- **Main RAM 64 KB**: `$0000–$BFFF` (48 KB) + LC Bank 1 (4 KB) + LC Bank 2 (4 KB) + LC `$E000–$FFFF` (8 KB)
- **Aux RAM 64 KB**: Symmetrical layout to Main RAM (unused in II Plus mode, enabled in IIe mode)
- **ROM**: II Plus (12 KB) or Enhanced IIe (16 KB / 32 KB including internal `$C100–$CFFF`) + Slot ROMs (Disk II, etc.)

| Region | Read | Write |
| --- | --- | --- |
| `0000h–01FFh` ZP/Stack | Direct via `A2`/`A3` (`ALTZP` switches Main/Aux) | Direct via `A2`/`A3` |
| `0200h–BFFFh` RAM | Direct via page table (`RAMRD` Main/Aux) | Direct via page table (`RAMWRT` Main/Aux) |
| TEXT/LORES `0400h–0BFFh` | Direct (`80STORE`+`PAGE2` overrides) | Store + physical-address dirty tracking |
| HIRES `2000h–5FFFh` | Direct (`80STORE`+`HIRES`+`PAGE2` overrides) | Store + physical-address dirty tracking |
| I/O `C000h–C0FFh` | Handler table (256 entries) | Handler table (256 entries) |
| Slot / Internal ROM `C100h–CFFFh` | Via page table (`INTCXROM`/`SLOTC3ROM`/`INTC8ROM`, `$C3xx`/`$CFFF` hooks) | Discard page (positive pointer) |
| `D000h–FFFFh` | ROM or LC RAM (follows `ALTZP` for Main/Aux) | LC RAM or discard page |

### Accelerating IIe MMU Switching
In IIe 80-column text and DHGR rendering, `80STORE`/`PAGE2`/`RAMRD`/`RAMWRT`/`ALTZP` can toggle tens to hundreds of times per frame.
- **Base page-table templates**: Pre-build Main-based and Aux-based page-table templates so switching `RAMRD`/`RAMWRT` swaps a table pointer and patches only the `80STORE`/LC delta pages (4–48 pages) instead of rewriting all 190 pages.
- **Coupling `ALTZP` and LC**: Updating `ALTZP` updates not only `A2`/`A3`, but also the `$D000–$FFFF` Language Card mapping between Main and Aux.
- **Language Card**: Accurately model the `$C080–$C08F` two-read write-enable state machine and re-resolve the `PC` host pointer after switching.
- **Soft-switch readback (IIe)**: Return `$C011–$C01F` switch states (bit 7), `$C019` (VBL status), and `$C010` (Any-Key-Down) directly from the soft-switch state struct.
- **VBL and floating bus**: Lazily back-calculate video scanner position from `cycles mod 17,030` (zero steady-state overhead).

---

## Video Output (Decoupled Dirty Tracking & Dual Renderers)

Completely decouple Apple II write recording (keyed on physical memory) from VSYNC-time X68000 VRAM expansion (renderers).

### 1. Write-Side Dirty Tracking (Shared Across All Modes)
- Ignore writes that do not change the stored byte value.
- On an actual change, map the physical address (Main/Aux `TEXT1`/`TEXT2`/`HIRES1`/`HIRES2`) to its row and column, widen `[min_col, max_col]` for that row, and set the corresponding bit in a **dirty-row bitmap** (192 bits = 6 longwords for HIRES; 24 bits = 1 longword for TEXT).
- On VSYNC, if the bitmap is all zero, exit immediately—**detecting a 0-word static frame takes only a few instructions**.

### 2. Standard Renderer (`384×256` or `512×256`, 16-Color, 4 Pages)
Handles all Apple II Plus modes plus IIe 40-column TEXT / LORES / HIRES.

| Graphic Plane | Contents | Visibility Condition |
| --- | --- | --- |
| Page 0 | `HIRES PAGE1` | `HIRES` and `PAGE1` |
| Page 1 | `HIRES PAGE2` | `HIRES` and `PAGE2` |
| Page 2 | `TEXT`/`LORES` (all 24 rows) | `TEXT` or `GR` (`LORES`) |
| Page 3 | Mirror of bottom 4 text rows | `HIRES` and `MIXED` (composited in front of Page 0/1 via VICON; top 160 lines use color 0 transparent) |

- **Palette**: Map the 16 LORES colors directly to the 16 graphic palette entries; the 6 HIRES colors and white text are subsets. Monochrome display requires only a palette swap.
- **LUTs and transfers**:
  - **TEXT**: 256 glyphs × 7×8 words (~28 KB), structured to allow a second set (+28 KB) for IIe AltCharSet (MouseText, `$C00E/$C00F`).
  - **LORES**: 7×8 words (top 4 scanlines / bottom 4 scanlines filled in two colors).
  - **HIRES**: "left neighbor 1 bit + current byte 8 bits + right neighbor 1 bit + column parity 1 bit" = 2,048 entries of 7 pixels. Align each entry to **8 words (16 bytes, 32 KB total)** so lookup is a single `lsl.w #4`.
  - At 1 word per pixel, each 7-pixel cell transfers via `move.l` ×3 (2 pixels per write) + `move.w` ×1 (4 bus writes total) for bus efficiency.
- **`TEXT` / `GR` / `TEXT PAGE2` switching**: Because they share Page 2, redraw Page 2 in full only when switching between them (at most once per VSYNC).
- **`FLASH`**: Redraw only characters carrying the `FLASH` attribute on blink phase transitions (when AltCharSet is active, render as MouseText without blinking).
- **CRTC mode**: Target `384×256` as primary, with an option to switch to `512×256` for monitors or scan converters that do not sync to `384×256`.

### 3. Hi-Res Renderer (`768×512`, 16-Color, 1 Page — Later Phase)
Handles IIe **80-column text (`560×192`)** and **DHGR / DLGR (`560×192`, 16 colors)**.
- Because X68000 `768×512` 16-color mode provides only 1 graphic plane, display at `560×384` (2× vertical) and handle page flips and `MIXED` via dirty-tracked software compositing.
- Because dirty tracking is unified around Main/Aux physical memory, this renderer plugs in cleanly alongside the standard renderer.

### Other Planes
- **Text VRAM**: System settings menu and status overlays.
- **Sprites**: Disk activity LEDs, emulation speed (`%`), and LAG ratio readout.

---

## Disk II

Do not advance platter rotation via scheduled events; compute the rotational position from the cycle counter on demand when the data latch is read.

- **Stage 1 (Nibble-level)**: Load disk images into memory on mount; encode `.dsk`/`.do`/`.po` into 35 tracks × 6,656 nibbles (~233 KB) via 6-and-2 nibblization (supporting both DOS 3.3 and ProDOS sector interleaves). Use `.nib` images directly.
- **Position calculation and overflow prevention**: Compute byte index as `((current_cycles - base_cycles) >> 5) mod track_len`, where each nibble remains valid for 32 cycles. Re-reading the same nibble returns the byte with bit 7 cleared. Normalize `base_cycles` modulo track length on frame boundaries or motor ON to prevent 68000 `divu.w` overflow.
- **Head movement**: Track half-track position from stepper-phase `$C0E0–$C0E7` excitation sequences while preserving rotational phase across seeks.
- **Writing and write-back**: Writes modify the in-memory track and mark it dirty per track. Flush dirty tracks back via Human68k DOS calls after motor-off cooldown or on eject.
  - `.dsk` write-back decodes 6-and-2 sectors back to raw sectors. If non-standard formatting is written, save separately as `.nib` or warn the user to prevent corrupting the original image.
  - **OS interrupt safety**: Pause emulated time during DOS calls and temporarily restore the replaced VSYNC interrupt vector (or chain onto Human68k's existing VSYNC vector from the start).
- **Stage 2 (Bit-level — later phase)**: WOZ format and copy-protection support (~4 cycles/bit + logic state sequencer), optional for Tier D hosts.
- **Disk Turbo (optional)**: Disengage real-time pacing while the disk motor is spinning.

---

## Audio, Keyboard, and Other I/O

| Feature | Emulated-Time Side | Real-Time Side |
| --- | --- | --- |
| Speaker `$C030` | Record toggle intervals in cycles | FM synth (default) or ADPCM |
| Keyboard `$C000` / `$C010` | Latch, strobe clear, Any-Key-Down (`$C010` bit 7) | Scan keyboard each VSYNC and map to Apple II ASCII |
| Paddles `$C070`, `$C064–` | Record trigger timestamp; compare elapsed cycles on read | Map joystick/input axes to edge and center values |
| Buttons `$C061–` | Return button state flags (also Open/Closed Apple) | Reflect joystick triggers and `OPT.1`/`OPT.2` (or `XF1`/`XF2`) |

**FM Synth (Default)**:
- Prepare a square-wave-like patch using a 2:1 modulator-to-carrier odd-harmonic ratio.
- Sum two consecutive toggle intervals as the wave period, normalize it, and look up a 1-octave KC/KF table (targeting 4 MHz OPM).
- Update pitch at slice boundaries, writing OPM registers only on frequency changes or key ON/OFF. Even during `LAG`, pitch stays accurate while tempo stretches. High-variance intervals route to OPM noise; single clicks trigger a short decaying pulse.

**ADPCM (Optional — Tier C and above)**: Expand toggle timestamps into a 15.6 kHz square wave, encode ADPCM, and stream via DMA from a dedicated main-memory buffer.

---

## Performance Budget and Machine Tiers

The figures below are initial estimates to be replaced with Phase 0 measurements (`msx68k` cycle-accurate mode + real hardware).

| Tier | Target Hardware | Est. CPU Speed | Default Configuration |
| --- | --- | --- | --- |
| A | Original–PRO, 10 MHz 68000 | 20–30% | FM audio, slice cap 512, Disk Turbo enabled |
| B | XVI 16 MHz, overclocked models | 35–60% | FM audio |
| C | X68030, 68030 accelerators | 90–130% | Continuous `SYNC`, optional ADPCM, Disk Turbo |
| D | 040turbo, 060turbo, and faster | 300%+ | All of the above + bit-level disk, Hi-Res path (80-col/DHGR), full IIe |

**Memory placement**: Place the CPU core, lookup tables, and 128 KB Apple RAM in high memory when present. For main-memory-only accelerators, target `<= 8 KB` combined size for the core and jump table.

**Telemetry**: Continuously track emulation speed (`%`), VRAM words written per VSYNC, and `LAG` ratio, displayable in a screen corner via hardware sprites.

---

## Testing and Verification Strategy (Aun + msx68k + Real Hardware)

1. **`aun test` (host unit tests)**: Fast automated tests for pure logic—6-and-2 nibblization encode/decode, Language Card & IIe MMU state machines, cycle-ration error accumulation, and HIRES LUT generation.
2. **`msx68k` (integration testing & pre-hardware benchmarks)**:
   - Mount the built `.X` binary and test disks directly via `--remote-drive`.
   - Use `burst` mode for rapid regression runs of Klaus Dormann 6502/65C02 tests and DOS 3.3 / ProDOS booting.
   - Use `68000_10mhz` / `68000_16mhz` / `68000_24mhz` (with VRAM/I/O wait states and VICON contention) for relative performance evaluation and regression monitoring prior to real-machine testing.
   - Use `--gdb` for 68000-level debugging.
3. **Real X68000 hardware (Phase 0 and major milestones)**: Final verification of `384×256` CRTC monitor compatibility, actual 030/040/060 cache behavior, and high-memory speed.

---

## Development Phases and Milestones

| Phase | Scope | Exit Criteria |
| --- | --- | --- |
| 0 Bring-up & Profiling | Boot minimal `.X` built with Aun (`--format x`) on `msx68k`, measure GVRAM write bandwidth (with wait states), evaluate dispatch strategy & Aun codegen, verify `384×256` CRTC setup and high-memory detection | `.X` runs on `msx68k` and real hardware; update performance budget with measured numbers; decide inline assembly scope |
| 1 CPU Core | All official 6502 opcodes, cycle accounting, 128 KB-ready page tables, test harness | Pass Klaus Dormann 6502 functional test; cycle counts match reference traces |
| 2 Boot | ROM loading, soft switches, standard renderer TEXT output, keyboard | Interactive Applesoft BASIC prompt executes commands |
| 3 Time Management | VSYNC cycle ration, `SYNC`/`LAG`/`TURBO` state machine, debt cap, speed telemetry | Stable `LAG` on Tier A and stable `SYNC` on Tier C |
| 4 Disk II | Nibblization, lazy rotation (with normalization), stepper, write & write-back | DOS 3.3 and ProDOS boot and save reliably across all tiers |
| 5 Graphics | LORES, HIRES (16 B-aligned LUT), page flipping, MIXED, VBL & floating bus | Representative games render properly across all tiers without hanging on sync waits |
| 6 Audio & Input | FM synth speaker, paddles, buttons (Open/Closed Apple); ADPCM if time permits | FM synth maintains accurate pitch across all tiers |
| 7 IIe Core (40-col, 128 KB) | 65C02 table, Aux RAM (`RAMRD`/`RAMWRT`/`80STORE`/`ALTZP` template switching), `INTCXROM`/`INTC8ROM`, `$C01x` readback, AltCharSet (MouseText) | Pass Klaus Dormann 65C02 test; Enhanced IIe ROM and ProDOS 2.4 boot |
| 8 Optimization, Polish & Extensions | Tier defaults, settings menu, Hi-Res renderer (`768×512` 80-col/DHGR/DLGR), WOZ, mid-frame mode switches | Confirm practical performance; prioritize optional extensions individually |

---

## Risks and Open Items

| Risk | Impact | Mitigation |
| --- | --- | --- |
| Pure Aun codegen does not achieve ideal register residency in the 6502 core | Tiers A–C miss speed targets | Inspect assembly and benchmark in Phases 0–1; improve Aun or hand-optimize hot paths in localized assembly |
| Tier A (10 MHz 68000) stays at 20–30% | 10 MHz hosts limited mainly to functional verification | Determine practical minimum host tier from Phase 0 measurements; enable Disk Turbo on Tier A |
| `384×256` CRTC timing fails to sync on some monitors or upscalers | Default video mode unusable on affected displays | Provide fallback switch to `512×256` (BG/sprite-independent, register setup change only) |
| Mismatch between host VSYNC (55.46 / 61.46 Hz) and Apple II (59.92 Hz) | Periodic scroll judder | Accept periodic judder; eliminate long-term drift via error-accumulating cycle ration |
| Interference between Human68k DOS calls and custom VSYNC interrupt | Hangs or FDD faults during Disk II write-back | Temporarily restore VSYNC vector during DOS calls, or chain onto existing VSYNC vector (verify in Phase 0) |
| Accelerator differences (caches, high memory, unimplemented instructions, DMA cache-inhibit) | Environment-specific crashes or slowdowns | Ban self-modifying code and `MOVEP`; limit DMA to ADPCM only; validate CPU type, memory, and `bit 31 == 0` at startup |
| Instruction-level timing granularity breaks WOZ / copy protection | Some protected titles fail to boot | Preserve intra-instruction cycle offset on I/O paths from the initial design |
