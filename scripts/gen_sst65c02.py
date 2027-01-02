#!/usr/bin/env python3
"""Generate compact Aun test vectors from third_party/65x02/wdc65c02/v1/*.json
covering all 254 testable WDC 65C02 opcodes (all 256 except empty CB/DB)."""

import json
import os
import sys

SKIP_OPCODES = {0xCB, 0xDB}


def load_first_n(path: str, n: int) -> list:
    with open(path, "r") as f:
        raw = f.read(131072)
    dec = json.JSONDecoder()
    idx = raw.find("{")
    cases = []
    while idx != -1 and len(cases) < n:
        obj, end = dec.raw_decode(raw, idx)
        cases.append(obj)
        idx = raw.find("{", end)
    return cases


def pack_cases(sst_dir: str, cases_per_op: int) -> tuple[bytes, int]:
    buf = bytearray()
    total = 0
    for op in range(256):
        if op in SKIP_OPCODES:
            continue
        path = os.path.join(sst_dir, f"{op:02x}.json")
        cases = load_first_n(path, cases_per_op)
        for c in cases:
            ini = c["initial"]
            fin = c["final"]
            cyc = len(c["cycles"])
            buf.append(op)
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
            total += 1
    return bytes(buf), total


def main():
    repo = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    sst_dir = os.path.join(repo, "third_party", "65x02", "wdc65c02", "v1")
    out_path = os.path.join(repo, "src", "sst_65c02_test.aun")
    cases_per_op = int(sys.argv[1]) if len(sys.argv) > 1 else 4
    data, total = pack_cases(sst_dir, cases_per_op)

    lines = [
        "// Auto-generated from third_party/65x02/wdc65c02/v1/*.json by scripts/gen_sst65c02.py",
        f"// WDC 65C02 opcodes: 254 x {cases_per_op} cases = {total} test vectors ({len(data)} bytes)",
        "",
        "use super::cpu6502::Cpu6502;",
        "use super::mmu::Mmu;",
        "",
        f"const SST_C02_CASE_COUNT: u16 = {total}u16;",
        f"const SST_C02_DATA: [u8; {len(data)}] = [",
    ]
    for i in range(0, len(data), 16):
        chunk = ", ".join(f"0x{b:02X}u8" for b in data[i : i + 16])
        lines.append(f"    {chunk},")
    lines.extend([
        "];",
        "",
        "static mut SST_C02_MMU: Mmu;",
        "",
        "#[test]",
        "fn sst_wdc65c02_all_254_opcodes() {",
        "    SST_C02_MMU.reset();",
        "    SST_C02_MMU.set_flat_mode(true);",
        "    let mut cpu: Cpu6502 = Cpu6502::new();",
        "    cpu.set_65c02(true);",
        "    let mut off: u32 = 0u32;",
        "    let mut idx: u16 = 0u16;",
        "    while idx < SST_C02_CASE_COUNT {",
        "        let _op: u8 = SST_C02_DATA[off]; off = off +% 1u32;",
        "        let ipc_lo: u16 = SST_C02_DATA[off] as u16; off = off +% 1u32;",
        "        let ipc_hi: u16 = SST_C02_DATA[off] as u16; off = off +% 1u32;",
        "        cpu.pc = ipc_lo | (ipc_hi << 8u16);",
        "        cpu.sp = SST_C02_DATA[off]; off = off +% 1u32;",
        "        cpu.a = SST_C02_DATA[off]; off = off +% 1u32;",
        "        cpu.x = SST_C02_DATA[off]; off = off +% 1u32;",
        "        cpu.y = SST_C02_DATA[off]; off = off +% 1u32;",
        "        cpu.p = SST_C02_DATA[off]; off = off +% 1u32;",
        "        let n_ini: u8 = SST_C02_DATA[off]; off = off +% 1u32;",
        "        let mut k: u8 = 0u8;",
        "        while k < n_ini {",
        "            let alo: u16 = SST_C02_DATA[off] as u16; off = off +% 1u32;",
        "            let ahi: u16 = SST_C02_DATA[off] as u16; off = off +% 1u32;",
        "            let v: u8 = SST_C02_DATA[off]; off = off +% 1u32;",
        "            SST_C02_MMU.write_u8(alo | (ahi << 8u16), v);",
        "            k = k +% 1u8;",
        "        }",
        "        let start_cyc: u32 = cpu.total_cycles;",
        "        cpu.step(&mut SST_C02_MMU);",
        "        let got_cyc: u8 = (cpu.total_cycles -% start_cyc) as u8;",
        "        let fpc_lo: u16 = SST_C02_DATA[off] as u16; off = off +% 1u32;",
        "        let fpc_hi: u16 = SST_C02_DATA[off] as u16; off = off +% 1u32;",
        "        let exp_pc: u16 = fpc_lo | (fpc_hi << 8u16);",
        "        let exp_sp: u8 = SST_C02_DATA[off]; off = off +% 1u32;",
        "        let exp_a: u8 = SST_C02_DATA[off]; off = off +% 1u32;",
        "        let exp_x: u8 = SST_C02_DATA[off]; off = off +% 1u32;",
        "        let exp_y: u8 = SST_C02_DATA[off]; off = off +% 1u32;",
        "        let exp_p: u8 = SST_C02_DATA[off]; off = off +% 1u32;",
        "        let exp_cyc: u8 = SST_C02_DATA[off]; off = off +% 1u32;",
        "        assert!(cpu.pc == exp_pc);",
        "        assert!(cpu.sp == exp_sp);",
        "        assert!(cpu.a == exp_a);",
        "        assert!(cpu.x == exp_x);",
        "        assert!(cpu.y == exp_y);",
        "        assert!(cpu.p == exp_p);",
        "        assert!(got_cyc == exp_cyc);",
        "        let n_fin: u8 = SST_C02_DATA[off]; off = off +% 1u32;",
        "        let mut m: u8 = 0u8;",
        "        while m < n_fin {",
        "            let alo: u16 = SST_C02_DATA[off] as u16; off = off +% 1u32;",
        "            let ahi: u16 = SST_C02_DATA[off] as u16; off = off +% 1u32;",
        "            let ev: u8 = SST_C02_DATA[off]; off = off +% 1u32;",
        "            assert!(SST_C02_MMU.read_u8(alo | (ahi << 8u16)) == ev);",
        "            m = m +% 1u8;",
        "        }",
        "        idx = idx +% 1u16;",
        "    }",
        "}",
        "",
    ])
    with open(out_path, "w") as f:
        f.write("\n".join(lines))
    print(f"Wrote {out_path}: {total} cases, {len(data)} bytes")


if __name__ == "__main__":
    main()
