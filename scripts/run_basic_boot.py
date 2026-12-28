#!/usr/bin/env python3
"""Boot an Apple II Plus 12KB ROM ($D000-$FFFF) on RinGoTo's Aun 6502+MMU core
via `aun test`, verify `APPLE ][` banner & `]` prompt, and execute `PRINT 1+2`."""

import os
import subprocess
import sys
import tempfile


def main():
    repo = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    rom_path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(repo, "APPLE2.ROM")
    aun_bin = os.path.join(repo, "third_party", "aun", "target", "release", "aun")

    rom = open(rom_path, "rb").read()
    if len(rom) != 12288:
        print(f"Expected 12288-byte Apple II Plus ROM, got {len(rom)}", file=sys.stderr)
        sys.exit(1)

    rows = []
    for i in range(0, len(rom), 32):
        rows.append(",".join(f"{b}u8" for b in rom[i : i + 32]))
    rom_body = ",\n".join(rows)

    # Apple II TEXT row base addresses for rows 0..23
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

const ROM_IMG: [u8; 12288] = [
{rom_body}
];

const TEXT_ROW_BASE: [u16; 24] = [
    0x0400u16, 0x0480u16, 0x0500u16, 0x0580u16, 0x0600u16, 0x0680u16, 0x0700u16, 0x0780u16,
    0x0428u16, 0x04A8u16, 0x0528u16, 0x05A8u16, 0x0628u16, 0x06A8u16, 0x0728u16, 0x07A8u16,
    0x0450u16, 0x04D0u16, 0x0550u16, 0x05D0u16, 0x0650u16, 0x06D0u16, 0x0750u16, 0x07D0u16,
];

static mut BOOT_MMU: Mmu;

pub fn main() {{}}

fn run_steps(cpu: &mut Cpu6502, n: u32) {{
    let mut i: u32 = 0u32;
    while i < n {{
        cpu.step(&mut BOOT_MMU);
        i = i +% 1u32;
    }}
}}

fn send_key(cpu: &mut Cpu6502, ch: u8) {{
    BOOT_MMU.press_key(ch);
    // Run until Monitor RDKEY clears strobe ($C000 bit 7) + processes character
    run_steps(cpu, 20000u32);
    BOOT_MMU.release_key();
}}

fn row_contains(row: u16, pat: &const [u8]) -> bool {{
    let base: u16 = TEXT_ROW_BASE[row];
    let plen: u16 = pat.len() as u16;
    let mut col: u16 = 0u16;
    while col + plen <= 40u16 {{
        let mut matched: bool = true;
        let mut j: u16 = 0u16;
        while j < plen {{
            // Apple II normal ASCII has high bit set (0x80 | ascii), flashing/inverse masked with 0x3F/0x7F
            let screen_ch: u8 = BOOT_MMU.read_u8(base +% col +% j) & 0x7Fu8;
            if screen_ch != pat[j] {{
                matched = false;
                break;
            }}
            j = j +% 1u16;
        }}
        if matched {{
            return true;
        }}
        col = col +% 1u16;
    }}
    false
}}

#[test]
fn apple2_plus_rom_boots_basic_and_runs_print() {{
    BOOT_MMU.reset();
    let mut i: u16 = 0u16;
    while i < 12288u16 {{
        BOOT_MMU.set_rom_byte(i, ROM_IMG[i]);
        i = i +% 1u16;
    }}

    let mut cpu: Cpu6502 = Cpu6502::new();
    cpu.reset(&mut BOOT_MMU);
    assert!(cpu.pc == 0xFA62u16);

    // Boot Autostart Monitor -> Applesoft BASIC prompt ("]")
    run_steps(&mut cpu, 200000u32);

    // Verify "APPLE ][" banner on row 0 and "]" prompt on screen
    assert!(row_contains(0u16, "APPLE ]["));
    assert!(!BOOT_MMU.is_text_main_clean());

    // Type "PRINT 1+2" + CR (0x0D)
    let cmd: &const [u8] = "PRINT 1+2\\r";
    let mut k: u16 = 0u16;
    while k < (cmd.len() as u16) {{
        send_key(&mut cpu, cmd[k]);
        k = k +% 1u16;
    }}
    run_steps(&mut cpu, 100000u32);

    // Verify both the typed command and the evaluated result "3" appear on screen
    let mut saw_cmd: bool = false;
    let mut saw_res: bool = false;
    let mut r: u16 = 0u16;
    while r < 24u16 {{
        if row_contains(r, "]PRINT 1+2") {{
            saw_cmd = true;
        }}
        if (BOOT_MMU.read_u8(TEXT_ROW_BASE[r]) & 0x7Fu8) == b'3'
            && (BOOT_MMU.read_u8(TEXT_ROW_BASE[r] +% 1u16) & 0x7Fu8) == b' ' {{
            saw_res = true;
        }}
        r = r +% 1u16;
    }}
    assert!(saw_cmd);
    assert!(saw_res);
}}
"""

    with tempfile.TemporaryDirectory(prefix="ringoto_boot_") as tmpdir:
        src_dir = os.path.join(tmpdir, "src")
        os.makedirs(src_dir)
        for mod_name in ("cpu6502.aun", "mmu.aun", "video_dirty.aun"):
            os.symlink(os.path.join(repo, "src", mod_name), os.path.join(src_dir, mod_name))
        with open(os.path.join(src_dir, "main.aun"), "w") as f:
            f.write(src)
        toml_path = os.path.join(tmpdir, "aun.toml")
        with open(toml_path, "w") as f:
            f.write('entry = "src/main.aun"\n')
        res = subprocess.run([aun_bin, "test", toml_path], text=True)
        sys.exit(res.returncode)


if __name__ == "__main__":
    main()
