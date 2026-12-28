#!/usr/bin/env python3
"""Generate compact Aun test vectors from third_party/65x02/6502/v1/*.json
for all 151 official NMOS 6502 opcodes."""

import json
import os
import sys

OFFICIAL_OPCODES = [
    # Load/Store
    0xA9, 0xA5, 0xB5, 0xAD, 0xBD, 0xB9, 0xA1, 0xB1,
    0xA2, 0xA6, 0xB6, 0xAE, 0xBE,
    0xA0, 0xA4, 0xB4, 0xAC, 0xBC,
    0x85, 0x95, 0x8D, 0x9D, 0x99, 0x81, 0x91,
    0x86, 0x96, 0x8E,
    0x84, 0x94, 0x8C,
    # Transfers
    0xAA, 0xA8, 0x8A, 0x98, 0xBA, 0x9A,
    # Stack
    0x48, 0x08, 0x68, 0x28,
    # Logical
    0x29, 0x25, 0x35, 0x2D, 0x3D, 0x39, 0x21, 0x31,
    0x49, 0x45, 0x55, 0x4D, 0x5D, 0x59, 0x41, 0x51,
    0x09, 0x05, 0x15, 0x0D, 0x1D, 0x19, 0x01, 0x11,
    0x24, 0x2C,
    # Arithmetic
    0x69, 0x65, 0x75, 0x6D, 0x7D, 0x79, 0x61, 0x71,
    0xE9, 0xE5, 0xF5, 0xED, 0xFD, 0xF9, 0xE1, 0xF1,
    0xC9, 0xC5, 0xD5, 0xCD, 0xDD, 0xD9, 0xC1, 0xD1,
    0xE0, 0xE4, 0xEC,
    0xC0, 0xC4, 0xCC,
    # Inc/Dec
    0xE6, 0xF6, 0xEE, 0xFE,
    0xC6, 0xD6, 0xCE, 0xDE,
    0xE8, 0xC8, 0xCA, 0x88,
    # Shifts/Rotates
    0x0A, 0x06, 0x16, 0x0E, 0x1E,
    0x4A, 0x46, 0x56, 0x4E, 0x5E,
    0x2A, 0x26, 0x36, 0x2E, 0x3E,
    0x6A, 0x66, 0x76, 0x6E, 0x7E,
    # Jumps/Calls
    0x4C, 0x6C, 0x20, 0x60, 0x40,
    # Branches
    0x90, 0xB0, 0xF0, 0x30, 0xD0, 0x10, 0x50, 0x70,
    # Flags
    0x18, 0xD8, 0x58, 0xB8, 0x38, 0xF8, 0x78,
    # System
    0x00, 0xEA,
]

assert len(OFFICIAL_OPCODES) == 151


def pack_cases(sst_dir: str, cases_per_op: int) -> tuple[bytes, int]:
    buf = bytearray()
    total = 0
    for op in sorted(OFFICIAL_OPCODES):
        path = os.path.join(sst_dir, f"{op:02x}.json")
        with open(path, "r") as f:
            cases = json.load(f)
        for c in cases[:cases_per_op]:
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
    sst_dir = os.path.join(repo, "third_party", "65x02", "6502", "v1")
    out_path = os.path.join(repo, "src", "sst_6502_test.aun")
    cases_per_op = int(sys.argv[1]) if len(sys.argv) > 1 else 8
    data, total = pack_cases(sst_dir, cases_per_op)

    lines = [
        "// Auto-generated from third_party/65x02/6502/v1/*.json by scripts/gen_sst6502.py",
        f"// Official NMOS 6502 opcodes: 151 x {cases_per_op} cases = {total} test vectors ({len(data)} bytes)",
        "",
        "use super::cpu6502::Cpu6502;",
        "use super::mmu::Mmu;",
        "",
        f"const SST_CASE_COUNT: u16 = {total}u16;",
        f"const SST_DATA: [u8; {len(data)}] = [",
    ]
    for i in range(0, len(data), 16):
        chunk = ", ".join(f"0x{b:02X}u8" for b in data[i : i + 16])
        lines.append(f"    {chunk},")
    lines.extend([
        "];",
        "",
        "static mut SST_MMU: Mmu;",
        "",
        "#[test]",
        "fn sst_6502_official_151_opcodes() {",
        "    SST_MMU.reset();",
        "    SST_MMU.set_flat_mode(true);",
        "    let mut cpu: Cpu6502 = Cpu6502::new();",
        "    let mut off: u32 = 0u32;",
        "    let mut idx: u16 = 0u16;",
        "    while idx < SST_CASE_COUNT {",
        "        let _op: u8 = SST_DATA[off]; off = off +% 1u32;",
        "        let ipc_lo: u16 = SST_DATA[off] as u16; off = off +% 1u32;",
        "        let ipc_hi: u16 = SST_DATA[off] as u16; off = off +% 1u32;",
        "        cpu.pc = ipc_lo | (ipc_hi << 8u16);",
        "        cpu.sp = SST_DATA[off]; off = off +% 1u32;",
        "        cpu.a = SST_DATA[off]; off = off +% 1u32;",
        "        cpu.x = SST_DATA[off]; off = off +% 1u32;",
        "        cpu.y = SST_DATA[off]; off = off +% 1u32;",
        "        cpu.p = SST_DATA[off]; off = off +% 1u32;",
        "        let n_ini: u8 = SST_DATA[off]; off = off +% 1u32;",
        "        let mut k: u8 = 0u8;",
        "        while k < n_ini {",
        "            let alo: u16 = SST_DATA[off] as u16; off = off +% 1u32;",
        "            let ahi: u16 = SST_DATA[off] as u16; off = off +% 1u32;",
        "            let v: u8 = SST_DATA[off]; off = off +% 1u32;",
        "            SST_MMU.write_u8(alo | (ahi << 8u16), v);",
        "            k = k +% 1u8;",
        "        }",
        "        let start_cyc: u32 = cpu.total_cycles;",
        "        cpu.step(&mut SST_MMU);",
        "        let got_cyc: u8 = (cpu.total_cycles -% start_cyc) as u8;",
        "        let fpc_lo: u16 = SST_DATA[off] as u16; off = off +% 1u32;",
        "        let fpc_hi: u16 = SST_DATA[off] as u16; off = off +% 1u32;",
        "        let exp_pc: u16 = fpc_lo | (fpc_hi << 8u16);",
        "        let exp_sp: u8 = SST_DATA[off]; off = off +% 1u32;",
        "        let exp_a: u8 = SST_DATA[off]; off = off +% 1u32;",
        "        let exp_x: u8 = SST_DATA[off]; off = off +% 1u32;",
        "        let exp_y: u8 = SST_DATA[off]; off = off +% 1u32;",
        "        let exp_p: u8 = SST_DATA[off]; off = off +% 1u32;",
        "        let exp_cyc: u8 = SST_DATA[off]; off = off +% 1u32;",
        "        assert!(cpu.pc == exp_pc);",
        "        assert!(cpu.sp == exp_sp);",
        "        assert!(cpu.a == exp_a);",
        "        assert!(cpu.x == exp_x);",
        "        assert!(cpu.y == exp_y);",
        "        assert!(cpu.p == exp_p);",
        "        assert!(got_cyc == exp_cyc);",
        "        let n_fin: u8 = SST_DATA[off]; off = off +% 1u32;",
        "        let mut m: u8 = 0u8;",
        "        while m < n_fin {",
        "            let alo: u16 = SST_DATA[off] as u16; off = off +% 1u32;",
        "            let ahi: u16 = SST_DATA[off] as u16; off = off +% 1u32;",
        "            let ev: u8 = SST_DATA[off]; off = off +% 1u32;",
        "            assert!(SST_MMU.read_u8(alo | (ahi << 8u16)) == ev);",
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
