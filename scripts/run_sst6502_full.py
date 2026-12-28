#!/usr/bin/env python3
"""Run ALL 1,510,000 SingleStepTests/65x02 NMOS 6502 test cases (151 official
opcodes x 10,000 cases) in parallel via `aun test`."""

from concurrent.futures import ThreadPoolExecutor, as_completed
import json
import os
import subprocess
import sys
import tempfile
import time

from gen_sst6502 import OFFICIAL_OPCODES


def build_op_source(op: int, cases: list) -> tuple[str, int]:
    buf = bytearray()
    for c in cases:
        ini = c["initial"]
        fin = c["final"]
        cyc = len(c["cycles"])
        buf.append(ini["pc"] & 0xFF)
        buf.append((ini["pc"] >> 8) & 0xFF)
        buf.append(ini["s"])
        buf.append(ini["a"])
        buf.append(ini["x"])
        buf.append(ini["y"])
        buf.append(ini["p"])
        buf.append(len(ini["ram"]))
        for addr, val in ini["ram"]:
            buf.append(addr & 0xFF)
            buf.append((addr >> 8) & 0xFF)
            buf.append(val)
        buf.append(fin["pc"] & 0xFF)
        buf.append((fin["pc"] >> 8) & 0xFF)
        buf.append(fin["s"])
        buf.append(fin["a"])
        buf.append(fin["x"])
        buf.append(fin["y"])
        buf.append(fin["p"])
        buf.append(cyc)
        buf.append(len(fin["ram"]))
        for addr, val in fin["ram"]:
            buf.append(addr & 0xFF)
            buf.append((addr >> 8) & 0xFF)
            buf.append(val)

    # Emit compact array literal (32 bytes per line for fast parsing)
    rows = []
    for i in range(0, len(buf), 32):
        rows.append(",".join(f"{b}u8" for b in buf[i : i + 32]))
    arr_body = ",\n".join(rows)

    src = f"""target x68000 : m68k {{
    space Rom @ 0x000000..0x03FFFF;
    space Ram @ 0x040000..0x1FEFFF;
    stack Ssp @ 0x1FF000..0x1FFFFE;
}}

mod cpu6502;
mod mmu;
mod video_dirty;

use cpu6502::Cpu6502;
use mmu::Mmu;

const CASE_COUNT: u16 = {len(cases)}u16;
const DATA: [u8; {len(buf)}] = [
{arr_body}
];

static mut TEST_MMU: Mmu;

pub fn main() {{}}

#[test]
fn sst_op_{op:02x}() {{
    TEST_MMU.reset();
    TEST_MMU.set_flat_mode(true);
    let mut cpu: Cpu6502 = Cpu6502::new();
    let mut off: u32 = 0u32;
    let mut idx: u16 = 0u16;
    while idx < CASE_COUNT {{
        let ipc_lo: u16 = DATA[off] as u16; off = off +% 1u32;
        let ipc_hi: u16 = DATA[off] as u16; off = off +% 1u32;
        cpu.pc = ipc_lo | (ipc_hi << 8u16);
        cpu.sp = DATA[off]; off = off +% 1u32;
        cpu.a = DATA[off]; off = off +% 1u32;
        cpu.x = DATA[off]; off = off +% 1u32;
        cpu.y = DATA[off]; off = off +% 1u32;
        cpu.p = DATA[off]; off = off +% 1u32;
        let n_ini: u8 = DATA[off]; off = off +% 1u32;
        let mut k: u8 = 0u8;
        while k < n_ini {{
            let alo: u16 = DATA[off] as u16; off = off +% 1u32;
            let ahi: u16 = DATA[off] as u16; off = off +% 1u32;
            let v: u8 = DATA[off]; off = off +% 1u32;
            TEST_MMU.write_u8(alo | (ahi << 8u16), v);
            k = k +% 1u8;
        }}
        let start_cyc: u32 = cpu.total_cycles;
        cpu.step(&mut TEST_MMU);
        let got_cyc: u8 = (cpu.total_cycles -% start_cyc) as u8;
        let fpc_lo: u16 = DATA[off] as u16; off = off +% 1u32;
        let fpc_hi: u16 = DATA[off] as u16; off = off +% 1u32;
        let exp_pc: u16 = fpc_lo | (fpc_hi << 8u16);
        let exp_sp: u8 = DATA[off]; off = off +% 1u32;
        let exp_a: u8 = DATA[off]; off = off +% 1u32;
        let exp_x: u8 = DATA[off]; off = off +% 1u32;
        let exp_y: u8 = DATA[off]; off = off +% 1u32;
        let exp_p: u8 = DATA[off]; off = off +% 1u32;
        let exp_cyc: u8 = DATA[off]; off = off +% 1u32;
        assert!(cpu.pc == exp_pc);
        assert!(cpu.sp == exp_sp);
        assert!(cpu.a == exp_a);
        assert!(cpu.x == exp_x);
        assert!(cpu.y == exp_y);
        assert!(cpu.p == exp_p);
        assert!(got_cyc == exp_cyc);
        let n_fin: u8 = DATA[off]; off = off +% 1u32;
        let mut m: u8 = 0u8;
        while m < n_fin {{
            let alo: u16 = DATA[off] as u16; off = off +% 1u32;
            let ahi: u16 = DATA[off] as u16; off = off +% 1u32;
            let ev: u8 = DATA[off]; off = off +% 1u32;
            assert!(TEST_MMU.read_u8(alo | (ahi << 8u16)) == ev);
            m = m +% 1u8;
        }}
        idx = idx +% 1u16;
    }}
}}
"""
    return src, len(cases)


def run_one_opcode(repo: str, aun_bin: str, sst_dir: str, op: int) -> tuple[int, int, bool, str]:
    json_path = os.path.join(sst_dir, f"{op:02x}.json")
    with open(json_path, "r") as f:
        cases = json.load(f)
    src, count = build_op_source(op, cases)

    with tempfile.TemporaryDirectory(prefix=f"sst_{op:02x}_") as tmpdir:
        src_dir = os.path.join(tmpdir, "src")
        os.makedirs(src_dir)
        for mod_name in ("cpu6502.aun", "mmu.aun", "video_dirty.aun"):
            os.symlink(os.path.join(repo, "src", mod_name), os.path.join(src_dir, mod_name))
        with open(os.path.join(src_dir, "main.aun"), "w") as f:
            f.write(src)
        toml_path = os.path.join(tmpdir, "aun.toml")
        with open(toml_path, "w") as f:
            f.write('entry = "src/main.aun"\n')
        res = subprocess.run(
            [aun_bin, "test", toml_path],
            capture_output=True,
            text=True,
        )
        ok = res.returncode == 0
        out = (res.stdout + res.stderr).strip()
        return op, count, ok, out


def main():
    os.nice(10)
    repo = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    aun_bin = os.path.join(repo, "third_party", "aun", "target", "release", "aun")
    sst_dir = os.path.join(repo, "third_party", "65x02", "6502", "v1")
    workers = int(sys.argv[1]) if len(sys.argv) > 1 else 2
    ops = sorted(OFFICIAL_OPCODES)

    t0 = time.monotonic()
    total_cases = 0
    passed_ops = 0
    failures = []

    print(f"Running {len(ops)} official NMOS 6502 opcodes with {workers} workers...", flush=True)
    with ThreadPoolExecutor(max_workers=workers) as ex:
        futs = [ex.submit(run_one_opcode, repo, aun_bin, sst_dir, op) for op in ops]
        for fut in as_completed(futs):
            op, count, ok, out = fut.result()
            total_cases += count
            if ok:
                passed_ops += 1
            else:
                failures.append((op, out))
                print(f"FAIL op 0x{op:02X}: {out}", flush=True)

    dt = time.monotonic() - t0
    print(f"Done in {dt:.1f}s: {passed_ops}/{len(ops)} opcodes passed ({total_cases:,} cases total)")
    if failures:
        print(f"Failed opcodes ({len(failures)}): " + ", ".join(f"0x{op:02X}" for op, _ in sorted(failures)))
        sys.exit(1)


if __name__ == "__main__":
    main()
