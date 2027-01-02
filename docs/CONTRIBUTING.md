# Contributing & Building RinGoTo

This document covers building **RinGoTo** from source, running automated tests and emulator benchmarks, MC68000/Aun coding rules, and cutting releases. For end-user installation and usage instructions, see [README.md](../README.md).

---

## Prerequisites

- **Rust toolchain** (stable with Rust 2024 edition support, `>= 1.85`) — required to build the [Aun](https://github.com/toyoshim-i/aun) compiler (`third_party/aun`) and the optional `msx68k-runner` harness.
- No external Motorola 68000 assembler or linker is required; `aun` includes its own integrated `m68k` assembler and Human68k `.X` linker.

---

## Building from Source

### 1. Clone and Initialize Submodules

To build `RINGOTO.X` and run `aun test`, only `third_party/aun` is required:

```sh
git clone https://github.com/toyoshim-i/RinGoTo.git
cd RinGoTo
git submodule update --init third_party/aun
```

To also run the automated `msx68k-runner` emulator tests or regenerate 6502 test vectors from upstream JSONs, initialize all submodules:

```sh
git submodule update --init --recursive
```

### 2. Build the Aun Compiler

```sh
cargo build --release --manifest-path third_party/aun/Cargo.toml --bin aun
```

### 3. Run Host Unit Tests

`aun test` executes all built-in host unit tests (including 6502 SingleStepTests vectors, MMU/Language Card logic, Disk II 6-and-2 nibblizer/LRU cache, audio pitch tables, input decoding, timing accumulator, and OSD helpers):

```sh
third_party/aun/target/release/aun test aun.toml
```

### 4. Build `RINGOTO.X`

```sh
third_party/aun/target/release/aun build --release --format x -o build aun.toml
cp build/main.x build/RINGOTO.X
```

This generates:
- `build/main.x` (copied to `build/RINGOTO.X`) — Human68k relocatable `.X` executable
- `build/main.asm` — generated Motorola 68000 assembly (useful for profiling and MC68000 legality audits)
- `build/main.sym` — symbol table

---

## Automated Verification (`msx68k-runner`)

`tools/msx68k-runner` drives `third_party/msx68k` headlessly to boot Human68k + `RINGOTO.X`, exercise the UI, capture screenshots, and benchmark cycle-accurate execution at 10 MHz, 16 MHz, and 24 MHz.

Place the following host files locally (ignored by `.gitignore`):
- `roms/IPLROM.DAT`, `roms/CGROM.DAT` — X68000 IPL and character generator ROMs
- `disks/HUMAN302.XDF` — Human68k v3.02 boot floppy image
- `build/APPLE2.ROM`, `build/DISK2.ROM` — Apple II and Disk II ROMs

Then build and run the harness:

```sh
cargo build --release --manifest-path tools/msx68k-runner/Cargo.toml

# Verify OPT.1 TVRAM menu, Shift-JIS file browser, and Cold Reset
tools/msx68k-runner/target/release/msx68k-runner --test-menu . build

# Benchmark 6502 execution speed at 10 MHz / 16 MHz / 24 MHz
tools/msx68k-runner/target/release/msx68k-runner --bench . build
```

---

## Architecture & Coding Guidelines

See [docs/DESIGN.md](DESIGN.md) for the full design rationale. Key invariants every change must maintain:

1. **Strict MC68000 Instruction Legality**:
   - All generated and inline assembly must be 100% legal on an original Motorola 68000 **and** 68060 accelerators:
     - Never use address registers (`An`/`SP`) as operands to ALU (`AND`/`OR`/`EOR`), bit (`BTST`/`BCHG`/`BCLR`/`BSET`), shift/rotate (`LSL`/`LSR`/`ASL`/`ASR`/`ROL`/`ROR`), single-operand (`CLR`/`NEG`/`NOT`/`TST`/`EXT`/`SWAP`/`TAS`/`Scc`), or `.b` (`MOVE.B`/`ADD.B`/`SUB.B`/`CMP.B`) instructions.
     - Never emit `MOVEP` (unimplemented on 68060).
     - Never use self-modifying code.
   - Always check `build/main.asm` after editing inline assembly (this is also enforced automatically in `.github/workflows/release.yml`).
2. **Accelerator Cache Safety (DMA Isolation)**:
   - Never pass `.bss` or emulator RAM addresses directly to Human68k DOS `_READ`/`_WRITE` calls. All file I/O must go through `src/dma_io.aun`, which bounces data through a separate 4 KB `_MALLOC2` (mode 2) buffer at the top of conventional memory so DMA never degrades write-back caches on PhantomX / 68040 / 68060 accelerators.
3. **Aun `m68k` Calling Convention Discipline**:
   - Prefer `<= 3` scalar arguments on non-inlined Aun functions called from hot paths so arguments remain in registers (`d0–d2`) without spilling to the stack.
   - Keep `cpu6502_m68k.aun` register-saving (`movem.l`) minimal on slow-path bridges and verify cycle impacts with `msx68k-runner --bench`.
4. **Hardware Cleanup on Exit**:
   - Any hardware register, interrupt vector (`_VDISPST`), OPM channel, Cynthia sprite attribute, or PPI Pin 8 state touched at runtime must be cleanly restored before returning to Human68k.

---

## Cutting a Release

Releases are built and published automatically by [`.github/workflows/release.yml`](../.github/workflows/release.yml):

1. Push a `v*` tag (for example, `v0.1.0`):

   ```sh
   git tag v0.1.0
   git push origin v0.1.0
   ```

2. GitHub Actions automatically:
   - Builds `aun` from `third_party/aun`
   - Runs `aun test aun.toml`
   - Builds `RINGOTO.X` (`aun build --release --format x`)
   - Validates the Human68k `HU` header and audits `build/main.asm` for illegal MC68000 instructions
   - Publishes `RINGOTO.X`, `RinGoTo-<tag>.zip`, and `SHA256SUMS.txt` to GitHub Releases with auto-generated release notes

You can also trigger the workflow manually from the **Actions** tab (`workflow_dispatch`) to either produce a test artifact (leave `tag` empty) or publish/update a specific release tag.
