# RinGoTo — Architecture & Design Specification

December 28, 2026 (updated January 2, 2027) · @toyoshim

## Purpose and Scope

Build a cycle-accurate Apple II / IIe emulator on real Sharp X68000 hardware using **Aun (`toyoshim-i/aun`, `m68k` backend)** that achieves full real-time synchronization on fast hosts while remaining functionally accurate on slower models.

**Guest**: Implements an Apple II Plus with core Apple IIe 128 KB MMU foundations (MOS 6502, 48 KB Main RAM + 48 KB Aux RAM + 16 KB Language Card, 40-column TEXT/LORES/MIXED/HIRES video, Slot 6 Disk II ×2, Slot 7 ProDOS/SmartPort HDD ×2, speaker audio, Game I/O paddles and buttons, `$C010–$C01F` soft-switch readbacks, and `$C019` VBL). Remaining Enhanced IIe features (65C02, 16/32 KB IIe ROM banking, MouseText, 80-column text, DHGR/DLGR) are tracked under [Future Work](#future-work).

**Host**: Runs as a standalone Human68k `.X` executable (`RINGOTO.X`) in supervisor mode, directly controlling X68000 video, audio, input, and VSYNC hardware and cleanly restoring CRTC, VICON, OPM, Cynthia sprites, PPI Pin 8, and `_VDISPST` state on exit. Total static footprint is **~385 KB** (`text` ~60.4 KB, `data` ~0.1 KB, `bss` ~324.7 KB) plus a dedicated 4 KB `_MALLOC2` DMA bounce buffer, fitting comfortably in conventional memory on 2 MB+ machines without requiring High Memory. Users supply `APPLE2.ROM` (12 KB) and `DISK2.ROM` (256 B).

**Implementation Strategy**:
- System modules (MMU, video, OSD, Disk II, Slot 7 HDD, DMA bounce I/O, OPM audio, Game I/O, TVRAM menu, timing, and host unit tests) are written in **Aun** (`third_party/aun`).
- The MOS 6502 interpreter (`src/cpu6502_m68k.aun`) is written in hand-tuned Motorola 68000 assembly dedicating all 15 registers to 6502 state, page tables, and fast I/O paths; a portable pure-Aun reference core (`src/cpu6502.aun`) is maintained alongside it for host-side `aun test` execution.

---

## Design Principles

On slower X68000 models, the primary bottleneck is 6502 interpreter throughput rather than display bus bandwidth. Optimization effort concentrates on the CPU core and hot I/O paths while keeping video and peripheral logic simple.

1. **Correctness is driven by emulated time.** CPU execution, Disk II platter rotation, speaker pitch intervals, paddle RC timers, and default `$C019` VBL all run from the 6502 cycle counter. (Optional host-VBLANK `$C019` modes are exposed for slower hosts.)
2. **Display and host I/O run in real time.** Screen commits, keyboard/controller scanning, OSD updates, and audio silence gating follow host VSYNC. Even when emulated time lags behind, real-time host responsiveness never stalls.
3. **Render only modified screen regions.** Writes to Apple video memory record per-scanline dirty ranges (`[min_col, max_col]`) and dirty-row bitmaps keyed on physical memory. Static frames perform **0 words** of VRAM writes.
4. **Perform mode and page flips in hardware.** Switching between HIRES Page 1, HIRES Page 2, TEXT/LORES, and MIXED overlays toggles `VICON R2` across four 16-color GVRAM pages with zero redraw.
5. **Evaluate I/O lazily.** Disk II rotation, paddle timers, and `$C019` VBL compute state on demand from the cycle counter at the moment of access.
6. **Follow strict MC68000 and accelerator conventions.** Emit only strictly legal plain MC68000 instructions (no `An` on ALU/bit/shift/byte/`Scc`/single-op instructions, no `MOVEP` unimplemented on 68060), keep the hot interpreter compact for I-cache residency, and avoid runtime self-modifying code.
7. **Isolate host storage DMA from emulator memory.** On write-back accelerators (such as PhantomX), any RAM touched by DMAC during Human68k DOS `_READ`/`_WRITE` is demoted to non-cacheable / write-through. All DOS file I/O routes through a dedicated 4 KB `_MALLOC2(mode=2)` bounce buffer at the top of conventional memory (`src/dma_io.aun`) so emulator `.bss` and Apple RAM stay fully cacheable.

---

## Overall Architecture

The system separates an **Emulated-Time Domain** from a **Real-Time Domain**, bridged by the 128 KB Apple physical memory slab with dirty ranges, soft-switch state, realtime `$C030` speaker notifications, and the isolated 4 KB DMA bounce buffer.

```mermaid
flowchart LR
  subgraph EMU["Emulated-Time Domain"]
    CPU["6502 Core (m68k asm)<br/>Cycle Counter"]
    MEM["MMU / 128KB Slab<br/>Soft Switches"]
    DSK["Slot 6 Disk II<br/>Lazy Rotation + LRU"]
    HDD["Slot 7 ProDOS /<br/>SmartPort HDD"]
  end
  subgraph IF["Interface"]
    SH["Apple Physical RAM 128KB<br/>Per-Row Dirty Ranges"]
    EV["Speaker ($C030)<br/>Realtime Cycle Hook"]
    DMA["4KB Top-of-Memory<br/>DMA Bounce Buffer"]
  end
  subgraph RT["Real-Time Domain"]
    VS["_VDISPST VSYNC ISR<br/>Tick Counter"]
    LOOP["Main Loop<br/>TimeKeeper / Budget"]
    VID["Video Commit<br/>GVRAM + TVRAM + OSD"]
    AUD["YM2151 (OPM)<br/>Realtime FM Audio"]
    INP["Keyboard / Joypad /<br/>Mouse / CyberStick"]
  end
  CPU --> MEM --> SH --> VID
  MEM --> DSK --> DMA
  MEM --> HDD --> DMA
  MEM --> EV --> AUD
  VS --> LOOP --> CPU
  INP --> MEM
```

Execution runs in a single main loop (`src/main.aun`). The IOCS `_VDISPST` interrupt handler (`src/vsync_x68k.aun`) only increments a monotonic `VSYNC_TICKS` counter (with MFP GPIP polling fallback if `_VDISPST` is unavailable). Because the ISR touches no OS state, Human68k DOS file I/O executes safely without temporarily unhooking VSYNC.

| Component | Domain | Time Base |
| --- | --- | --- |
| 6502 CPU, MMU, soft switches | Emulated time | 6502 cycle counter |
| Disk II rotation & 1.0 s motor-off delay | Emulated time | Elapsed cycles from base / motor-off |
| Speaker `$C030` pitch intervals, paddle RC timers | Emulated time | 6502 cycle counter |
| `$C019` VBL status | Configurable | `CYCLE` (`cycles mod 17,030`) or `HOST 1/1` / `HOST 1/2` |
| `FLASH` blink phase | Real time | Every 15 host VSYNCs (~3.7 Hz toggle) |
| Video commit, key/controller scan, OSD, audio silence gate | Real time | Host VSYNC (`55.537 Hz` at `384×256`) |

---

## Time Management

The main loop observes `VSYNC_TICKS` deltas and feeds them to `TimeKeeper` (`src/timing.aun`), which rations 6502 cycles proportional to real time while the CPU consumes them in bounded slices.

- **Cycle ration**: Apple II effective clock is ~1,020,484 Hz (17,030 cycles/frame, ~59.92 Hz). In X68000 `384×256` 31.5 kHz mode (~55.537 Hz VSYNC), each VSYNC grants `18,374.85` cycles using a fixed-point `1/1000` error-accumulating adder to eliminate long-term drift. Debt is clamped at 2 Apple II frames (`34,060` cycles) to prevent runaway catch-up after pauses or lag spikes.
- **Slice budget**: CPU execution slices are capped at `2,048` cycles, balancing interpreter dispatch overhead against responsive VSYNC handling. Absolute cycle timestamps inside a slice are computed as `slice_end - cycles_left`.
- **State machine**: `SyncCtrl` (`SYNC / LAG / TURBO`) is modeled as an Aun `machine`. `TURBO` is explicitly toggled from the `OPT.1` System Menu (`[T] SPEED`) rather than auto-triggered by Disk II motor state; video frame skipping is configured independently via `[F] VIDEO SKIP` (`1/1`, `1/2`, `1/3`).

```mermaid
stateDiagram-v2
  SYNC: "SYNC (Tracking cycle budget)"
  LAG: "LAG (Emulated time lagging)"
  TURBO: "TURBO (Uncapped speed)"
  SYNC --> LAG: Debt exceeds 1 frame
  LAG --> SYNC: Debt cleared
  SYNC --> TURBO: Menu SPEED = TURBO
  LAG --> TURBO: Menu SPEED = TURBO
  TURBO --> SYNC: Menu SPEED = SYNC
```

| State | CPU | Video | Audio |
| --- | --- | --- | --- |
| `SYNC` | Executes rationed cycles; idles until next VSYNC when ahead | Committed per `VIDEO SKIP` (`1/1`, `1/2`, `1/3`) | Realtime YM2151 (OPM) or OFF |
| `LAG` | Runs continuously; debt capped at 2 frames (`34,060` cyc) | Committed per `VIDEO SKIP` (dirty ranges only) | Realtime OPM: pitch stays accurate, tempo stretches |
| `TURBO` | Ignores cycle budget; runs at full host speed | Committed per `VIDEO SKIP` | Realtime OPM or OFF |

---

## MOS 6502 CPU Core (`src/cpu6502_m68k.aun`)

All 15 non-stack Motorola 68000 registers are dedicated to the 6502 interpreter for the duration of a slice.

### 68000 Register Allocation

| 68000 Register | Role |
| --- | --- |
| `A0` | 6502 `PC` held as a host pointer (`(a0)+` fetch across 256B-aligned Apple RAM/ROM banks) |
| `A1` | Scratch effective-address / page pointer |
| `A2` / `A3` | Zero-page base / Stack-page base (`ALTZP` switches Main/Aux) |
| `A4` | `RD_PAGE_TBL[0]` (`FastCtx` negative offsets `-64(a4)..-4(a4)`) |
| `A5` | `WR_PAGE_TBL[0]` (`PC_DELTA_TBL` at `1024(a5)`, extended context at `2048(a5)..2092(a5)`; Aun BSS `a5` saved at `-64(a4)`) |
| `A6` | `__c65_jtbl` (256-entry signed-word jump table base) |
| `D0` / `D1` | Scratch / opcode / low address byte / page index / data byte |
| `D2` / `D3` / `D4` | `A`, `X`, `Y` (upper 24 bits always 0) |
| `D5` | Lazy `N`/`Z` result (`d5.w` bit 15 = `N`; `d5.b == 0` iff `Z = 1`) |
| `D6` | `SP` (`0..255`) in upper word \| `P` flags (`D`, `I`, `V`, `C`) in lower byte |
| `D7` | Remaining cycles in current slice (signed 16-bit) |

### Key Implementation Details

- **Dispatch and cache footprint**: A 256-entry signed-word offset jump table (`__c65_jtbl`) dispatches all 151 official NMOS 6502 opcodes. The complete core including fast I/O handlers and macro-fusion spans **`11.5 KB`**, with the hot dispatch loop and core opcodes packed into the leading `~7.5 KB` (fitting inside a 68060 8 KB I-cache).
- **256-byte aligned slab & PC handling**: Because every bank in `APPLE_SLAB` starts on a 256-byte boundary, `(phys_pc & 0xFF) == (virt_pc & 0xFF)`, eliminating virtual-delta reads on branch page-crossing checks. Normal RAM/ROM page tables hold pure page base pointers indexed by unsigned byte offset (no `+65536` sign-extension bias is required for general accesses; a `+$3000` bias is used specifically in O(1) dynamic Language Card `$D0–$DF` `0(a1, d0.w)` accesses).
- **Fast path vs. slow path (bit 31 trap)**:
  - Normal RAM uses positive pointers; ROM writes point to a positive 256-byte `DUMMY_WR_PAGE` and are discarded on the fast path.
  - Negative pointers (`bit 31 = 1`) trap to slow/specialized handlers only for **video dirty writes** (`$0400–$07FF`, `$2000–$5FFF`), **I/O (`$C000–$C0FF`)**, and **dynamic Language Card `$D0–$DF`** banks.
- **Arithmetic and wraparound**: Native `ADDX.B` + `MOVE SR, D0` yields branchless binary `ADC`/`SBC`; `D = 1` branches to a cycle- and flag-accurate NMOS 6502 BCD helper. Zero-page wraps (`(zp,X)`/`(zp),Y`), `JMP ($xxFF)` page wrap, and `$0100–$01FF` stack wrap are strictly enforced.
- **Stackless m68k fast I/O paths**: Hot I/O registers bypass the generic Aun slow-path bridge directly in assembly:
  - `$C000` keyboard latch read
  - `$C030–$C03F` OPM speaker hook
  - `$C061–$C063` (`$C069–$C06B`) pushbuttons
  - `$C064–$C067` (`$C06C–$C06F`) & `$C070` paddle timers using VSYNC-precomputed `u16` thresholds (`MULU.W`)
  - `$C083` / `$C08B` Language Card Bank 1 ↔ Bank 2 switches in dynamic mode (7 instructions)
  - `$C0EC` Disk II nibble latch reads with cached track pointer and rotation state
- **Cycle-exact macro-fusion**:
  - Tight delay loops (`DEX`/`DEY`/`INX`/`INY`/`SBC; BNE`)
  - Monitor ROM `WAIT ($FCA8)` loop
  - Disk II nibble-ready spin-wait loops (`LDA $C08C,X` / `LDA $C08C,Y` / `LDA $C0EC; BPL *-3`)

---

## Memory Map, MMU, and Soft Switches (`src/mmu.aun`)

### Contiguous Physical Memory Slab (`APPLE_SLAB`, 143,872 B, 256B-aligned)

- **Main RAM 64 KB**: `$0000–$BFFF` (48 KB) + LC Bank 2 & `$E000–$FFFF` contiguous (12 KB) + LC Bank 1 (4 KB)
- **Aux RAM 64 KB**: Identical layout to Main RAM (`RAMRD`/`RAMWRT`/`80STORE`/`ALTZP`)
- **ROMs**: System ROM `$D000–$FFFF` (12 KB, `APPLE2.ROM`) + Slot 6 Disk II Boot ROM `$C600–$C6FF` (256 B, `DISK2.ROM`) + built-in Slot 7 ProDOS/SmartPort Boot ROM `$C700–$C7FF` (256 B)

| Region | Read | Write |
| --- | --- | --- |
| `$0000–$01FF` ZP / Stack | Direct via `A2`/`A3` (`ALTZP` Main/Aux) | Direct via `A2`/`A3` |
| `$0200–$BFFF` RAM | Direct via `RD_PAGE_TBL` (`RAMRD`) | Direct via `WR_PAGE_TBL` (`RAMWRT`) |
| `$0400–$07FF` TEXT1 / LORES1 | Direct (`80STORE`+`PAGE2` override) | Store + physical dirty tracking (`TextDirty`) |
| `$2000–$5FFF` HIRES1 / HIRES2 | Direct (`80STORE`+`HIRES`+`PAGE2` override) | Store + physical dirty tracking (`HiresDirty`) |
| `$C000–$C0FF` I/O | Fast assembly paths + `Mmu::read_io` | Fast assembly paths + `Mmu::write_io` |
| `$C600–$C6FF` / `$C700–$C7FF` | Slot 6 Disk II ROM / Slot 7 ProDOS ROM | Discard page (positive pointer) |
| `$D000–$FFFF` | System ROM or LC RAM (follows `ALTZP`) | LC RAM or discard page |

### Language Card Acceleration & Soft Switches
- **Language Card (`$C080–$C08F`)**: Implements the two-read write-enable state machine. `sync_lc_only()` differentially updates only `$D0–$DF` (16 pages) or `$D0–$FF` (48 pages) instead of rebuilding all 256 pages. When frequent Bank 1 ↔ Bank 2 thrashing is detected (e.g., *Ultima IV* title screen), the core automatically enters **O(1) dynamic `$D0–$DF` mode**—switching `$C083`/`$C08B` in 7 instructions—and automatically restores direct page tables on a quiet VSYNC or upon code execution entering `$D000–$DFFF`.
- **IIe Soft-Switch Readbacks**: `$C010` (Any-Key-Down), `$C011–$C018`, `$C019` (VBL with `CYCLE` / `HOST 1/1` / `HOST 1/2`), and `$C01A–$C01F` read back directly from `SoftSwitches`.

---

## Video Output, Menu Overlay, and OSD

### 1. Dirty Tracking (`src/video_dirty.aun`)
- Writes that do not change the stored byte are skipped immediately.
- Actual changes update the row's `[min_col, max_col]` bounds and set the row bit in a dirty bitmap (`24` bits = 1 longword for TEXT; `192` bits = 6 longwords for HIRES).
- On VSYNC, an all-zero bitmap returns immediately (**0 VRAM writes on static frames**).

### 2. Standard Renderer (`src/video_x68k.aun`, `384×256` 31.5 kHz, 16-Color, 4 Pages)
Displays the `280×192` Apple II screen centered at `(52, 32)` inside `384×256`:

| Graphic Plane | Contents | Visibility Condition (`VICON R2`) |
| --- | --- | --- |
| Page 0 (`$C00000`) | `HIRES PAGE1` | `HIRES` and `PAGE1` |
| Page 1 (`$C80000`) | `HIRES PAGE2` | `HIRES` and `PAGE2` |
| Page 2 (`$D00000`) | `TEXT` / `LORES` (24 rows) | `TEXT` or `GR` (`LORES`) |
| Page 3 (`$D80000`) | Bottom 4 text rows mirror | `HIRES` and `MIXED` (overlaid via VICON; top 160 lines transparent `0`) |

- **Palette**: Maps all 16 Apple II LORES colors directly to X68000 `GPAL` (HIRES 6 colors and text white are subsets).
- **Precomputed 16B-aligned LUTs**:
  - `TEXT_LUT`: 128 glyphs (64 normal + 64 inverse) × 8×8 words (`16 KB`).
  - `HIRES_LUT`: 2,048 entries (`col_odd | right_bit | cur_byte | left_bit`) × 8 words (`32 KB`), indexed via `lsl.w #4`.
  - 7-pixel columns transfer via `move.l` ×3 + `move.w` ×1 (4 bus writes per column).
- **Mode switches & `FLASH`**: Switching between `TEXT` and `LORES` redraws Page 2 once; switching HIRES pages or `MIXED` only updates `VICON R2`. `FLASH` characters invert every 15 host VSYNCs (`render_text_flash`).

### 3. TVRAM Menu Overlay & Cynthia Sprite OSD
- **TVRAM System Menu (`src/menu_x68k.aun`)**: Opened via `OPT.1`. Renders native 8×16 ANK + 16×16 Shift-JIS via IOCS `_FNTGET` on TVRAM (`VICON R2 = $0020`, hiding GVRAM and sprites without touching GVRAM contents), including a directory-walking image browser (`<EJECT>`), per-drive `[RO]`/`[RW]` toggle, `SPEED`, `VBL`, `VIDEO SKIP`, `INPUT`, `AUDIO`, `OSD`, Cold Reset, and Quit.
- **Cynthia Hardware Sprite OSD (`src/osd_x68k.aun`)**: Renders procedural 16×16 PCG badges (`D1`, `D2`, `H1`, `H2` in gray/green/red) and a `0–999%` speed indicator (32-VSYNC window with an early 8-VSYNC sample) in the unused 32 px bottom border using sprite palette blocks 1–6 (leaving TVRAM palette block 0 untouched).

---

## Storage (`src/disk2.aun`, `src/prodos_hd.aun`, `src/dma_io.aun`)

### Slot 6 Disk II (2 Drives)
- Supports 35-track (`143,360` B) and 36-track (`147,456` B) `.dsk`/`.do`/`.po` floppy images with automatic DOS 3.3 / ProDOS sector-interleave detection.
- **8-track/drive LRU cache**: Uses 16 cache slots × `6,656` nibbles (`106.5 KB` total in `.bss`) backed by Human68k DOS file handles through `dma_io`, encoding tracks on demand via a single-pass LUT 6-and-2 nibblizer rather than loading entire disks into RAM upfront.
- **Cycle-accurate rotation & motor timing**: Computes nibble index lazily as `((now - base_cycle) >> 5) mod 6656` (32 cycles/nibble, bit 7 cleared on same-nibble re-read, periodic base normalization to prevent 16-bit division overflow), tracks 4-phase half-track stepper movement (`$C0E0–$C0E7`), and emulates the authentic 1.0 s (`1,020,484` cycles) Disk II motor-off spin-down delay.
- **Write-back**: Dirty tracks are 6-and-2 denibblized and flushed back through `dma_io` on cache eviction, motor-off completion, eject, or exit (unless write-protected `[RO]`).

### Slot 7 ProDOS / SmartPort HDD (2 Drives)
- Built-in 256-byte boot & driver ROM (`$C700–$C7FF`) exposing both the ProDOS Block Device entry (`$C780`) and SmartPort entry (`$C783`) via `$C0F0–$C0F3` I/O triggers.
- Supports raw `.po` / `.hdv` block images up to 32 MB (`65,535` × 512-byte blocks) and `.2mg` images (including large multi-title volumes such as *Total Replay*), with direct Human68k DOS file passthrough via `dma_io` and a **4 KB (8-block) cluster-aligned read-ahead cache**.

---

## Audio, Keyboard, and Game I/O

### Realtime YM2151 (OPM) Speaker Driver (`src/audio_x68k.aun`)
- Every 2 `$C030–$C03F` toggles computes the full wave period `T = dt1 + dt2` (keeping pitch stable on non-50% duty-cycle pulses and asymmetric tone loops) and converts `f = 1,020,484 / T` directly into X68000 4.000 MHz YM2151 `(KC, KF)` via a division-free 64-entry `log2` LUT.
- Uses OPM channel 7 (`CON=4`, `M1 MUL=2 -> C1 MUL=1` odd-harmonic square-wave patch; never writes register `$1B` CT2 / FDC Ready).
- Writes OPM registers only when `(KC, KF)` changes or on silence-to-tone transitions; VSYNC silences the channel when no toggles occurred. Musical pitch stays accurate even when running below 100% speed (`LAG`).

### Keyboard & Game I/O (`src/input_x68k.aun`)
- **Keyboard**: Polled on host VSYNC via IOCS `_B_KEYSNS`/`_B_KEYINP`, mapping X68000 keys and arrows to `$C000`/`$C010`. `OPT.1` opens the System Menu.
- **Pushbuttons (`$C061–$C063`)**: `XF1`/`XF3` → PB0 (Open-Apple), `XF2`/`XF4` → PB1 (Solid-Apple), `XF5` → PB2 are always OR'd across all input modes.
- **Three explicit Game I/O modes** (`[I] INPUT` in menu):
  - `JOYPAD (2P+XF)` *(default when CyberStick absent)*: 2-port Atari digital joypads via IOCS `_JOYGET(0)/(1)` with PPI Port C bit 4 (Pin 8 COM/GND) forced LOW (`$08 -> $E9A007`).
  - `MOUSE (1P+XF)`: IOCS `_MS_GETDT` relative movement clamped `0..255` → 1X/1Y, Left/Right → PB0/PB1.
  - `CYBERSTICK (+XF)` *(auto-selected if detected on Port 1 at startup)*: Standard non-extended 6-byte (12-nibble) protocol on 8255 PPI Port 1 (`$E9A001/$E9A007` BSR) providing 4-axis analog stick/throttle + buttons without disturbing ADPCM Port C bits 0–3.
- **Analog paddle timers (`$C064–$C067`, `$C070`)**: Thresholds are precomputed once per VSYNC using native `MULU.W` and read via stackless m68k fast paths.

---

## Measured Performance and Footprint

### Static Memory Footprint (`RINGOTO.X`)
- `.text`: `60.4 KB` (`61,800 B`, of which the 6502 core + fast I/O is `11.5 KB`)
- `.data`: `0.1 KB` (`142 B`)
- `.bss`: `324.7 KB` (`332,532 B`, covering 144 KB `APPLE_SLAB`, 106.5 KB Disk II LRU cache, 48 KB video LUTs, 4 KB HDD cache, and working state)
- Total conventional RAM: **`385.2 KB`** + 4 KB `_MALLOC2` DMA bounce buffer

### Measured Execution Speed

| Tier | Host Hardware / Profile | Measured Speed | Notes |
| --- | --- | --- | --- |
| A | X68000 10 MHz (`msx68k --bench`) | ~253 kHz (~25%) | Runs DOS 3.3 / ProDOS accurately in `LAG`; `VIDEO SKIP` `1/2`–`1/3` helpful |
| B | X68000 XVI 16 MHz (`msx68k --bench`) | ~413 kHz (~41%) | Responsive gameplay with OPM FM pitch preserved |
| B+ | 24 MHz 68000 (`msx68k --bench`) | ~448 kHz (~44%) | Cycle-accurate baseline with VRAM/I/O wait states |
| C / D | PhantomX / fast 68030–060 accelerators | 95–100% `SYNC` | Verified on real PhantomX hardware (*Lode Runner*, *Wizardry I*, *Ultima IV*, *Total Replay*) |

---

## Testing and Verification Strategy

1. **Host unit tests (`aun test aun.toml`)**: 12 automated suites covering all 151 official 6502 opcodes (`SingleStepTests/65x02` vectors embedded in `src/sst_6502_test.aun`), MMU/Language Card state machine, Disk II 6-and-2 nibblizer/denibblizer & LRU cache, Slot 7 ProDOS/SmartPort HDD, OPM pitch LUT, input decoding, `TimeKeeper`/`SyncCtrl`, and OSD formatting.
2. **Headless emulator verification (`tools/msx68k-runner`)**: Drives `third_party/msx68k` with Human68k v3.02 to validate the `OPT.1` TVRAM menu, Shift-JIS file browser, Cold Reset (`--test-menu`), and 10/16/24 MHz cycle-accurate benchmarks (`--bench`).
3. **CI & MC68000 legality audit (`.github/workflows/release.yml`)**: Automatically builds `aun`, runs `aun test`, builds `RINGOTO.X`, verifies the Human68k `HU` header, audits `build/main.asm` for illegal MC68000 instructions / `MOVEP`, and publishes releases on `v*` tags.
4. **Real X68000 / PhantomX hardware**: Final verification of CRTC display sync, OPM audio, CyberStick/Joypad/Mouse hardware, SCSI/SMB DMA cache stability, and real-time gameplay speed.

---

## Future Work

Items from the original design plan or discovered during audits that are not yet implemented:

### Correctness & Accelerator Hardening
- **`TEXT` / `LORES` Page 2 (`$0800–$0BFF`)**: Extend write dirty tracking (`cpu6502_m68k.aun` / `mmu.aun`) and Page 2 redrawing (`video_x68k.aun`) beyond Page 1 (`$0400–$07FF`).
- **Floating bus (`$C0xx` undefined reads)**: Lazily compute the video scanner byte from `cycles mod 17,030` instead of returning `0`, for titles that synchronize via floating-bus video reads.
- **Zero `.text` writes in VSYNC setup**: Eliminate the one-time startup write to `__vdisp_cnt_ptr(pc)` in `src/vsync_x68k.aun` by referencing `VSYNC_TICKS` purely via data memory for strict 68040/060 copy-back cache hygiene.

### Full Enhanced Apple IIe Support
- **65C02 CPU core**: Add the 65C02 opcode dispatch table, new instructions, `JMP ($xxFF)` fix, and 65C02 BCD flags/+1 cycle behavior (verified against Klaus Dormann 65C02 functional tests).
- **16 KB / 32 KB Enhanced IIe ROM & `$C100–$CFFF` banking**: Wire `INTCXROM`, `SLOTC3ROM`, and `INTC8ROM` (with `$C3xx`/`$CFFF` hooks) into the m68k page tables and support loading 16 KB / 32 KB IIe ROM images.
- **Base page-table templates for IIe Aux switching**: Pre-build Main/Aux page-table templates so rapid `RAMRD` / `RAMWRT` / `80STORE` / `ALTZP` toggles avoid full 256-page `sync_ctx()` rebuilds (extending the differential/dynamic pattern already built for Language Card `$D0–$DF`).
- **`AltCharSet` / MouseText (`$C00E`/`$C00F`)**: Add a second `TEXT_LUT` glyph set (+16–28 KB) so MouseText characters render without blinking when `ALTCHARSET` is enabled.
- **Hi-Res Renderer (`768×512`, 16-color, 1 page)**: Support 80-column text (`560×192`) and DHGR / DLGR (`560×192` 16-color) via `560×384` (2× vertical) dirty-tracked software compositing.

### Storage Extensions
- **`.nib` image support & non-standard write-back protection**: Support loading raw `.nib` images directly and warn or export `.nib` if non-standard track formats are written to a `.dsk` image.
- **Bit-level `WOZ` support**: Add ~4-cycle/bit sequencer emulation for copy-protected titles (targeting fast Tier D accelerators).

### Display & Audio Options
- **`512×256` CRTC fallback**: Add a switchable `512×256` CRTC mode for monitors or scan converters that do not lock onto `384×256`.
- **Monochrome palette toggle**: Instant palette swap for green/amber/white monochrome display.
- **Optional ADPCM speaker audio & OPM noise/click shaping**: 15.6 kHz square-wave ADPCM DMA from a dedicated main-memory buffer for hosts running at sustained 100% speed, plus optional OPM noise/click synthesis for irregular speaker patterns.
