//! Headless X68000 runner using `msx68k-bus` to boot Human68k v3.02,
//! launch `RINGOTO.X` from a mounted host directory, inject keys, and dump
//! GVRAM Page 2 as a PPM screenshot.

use msx68k_bus::scsi::{build_bootable_sxwin_scsi_hdd_with_files, ExtractedFile};
use msx68k_bus::{CpuSpeedMode, VmConfig, X68kVm};
use msx68k_cpu::Bus;
use std::path::PathBuf;

// X68000 JIS keyboard make scancodes for ASCII characters needed in test commands.
fn x68k_scancode(ch: u8) -> Option<(u8, bool)> {
    match ch {
        b'\r' | b'\n' => Some((0x1D, false)), // RETURN
        0x1B => Some((0x01, false)),          // ESC
        b' ' => Some((0x35, false)),          // SPACE
        b'1' => Some((0x02, false)),
        b'2' => Some((0x03, false)),
        b'3' => Some((0x04, false)),
        b'4' => Some((0x05, false)),
        b'5' => Some((0x06, false)),
        b'6' => Some((0x07, false)),
        b'7' => Some((0x08, false)),
        b'8' => Some((0x09, false)),
        b'9' => Some((0x0A, false)),
        b'0' => Some((0x0B, false)),
        b'-' => Some((0x0C, false)),
        b'=' => Some((0x0C, true)),           // Shift + '-' -> '=' on X68000 JIS
        b'.' => Some((0x32, false)),
        b'/' => Some((0x33, false)),
        b'?' => Some((0x33, true)),           // Shift + '/' -> '?' on X68000 JIS
        b'_' => Some((0x34, true)),           // Shift + '\' (ro) -> '_' on X68000 JIS
        b':' => Some((0x28, false)),
        b'+' => Some((0x27, true)),           // Shift + ';' -> '+' on X68000 JIS
        b'A' | b'a' => Some((0x1E, false)),
        b'B' | b'b' => Some((0x2E, false)),
        b'C' | b'c' => Some((0x2C, false)),
        b'D' | b'd' => Some((0x20, false)),
        b'E' | b'e' => Some((0x13, false)),
        b'F' | b'f' => Some((0x21, false)),
        b'G' | b'g' => Some((0x22, false)),
        b'H' | b'h' => Some((0x23, false)),
        b'I' | b'i' => Some((0x18, false)),
        b'J' | b'j' => Some((0x24, false)),
        b'K' | b'k' => Some((0x25, false)),
        b'L' | b'l' => Some((0x26, false)),
        b'M' | b'm' => Some((0x30, false)),
        b'N' | b'n' => Some((0x2F, false)),
        b'O' | b'o' => Some((0x19, false)),
        b'P' | b'p' => Some((0x1A, false)),
        b'Q' | b'q' => Some((0x11, false)),
        b'R' | b'r' => Some((0x14, false)),
        b'S' | b's' => Some((0x1F, false)),
        b'T' | b't' => Some((0x15, false)),
        b'U' | b'u' => Some((0x17, false)),
        b'V' | b'v' => Some((0x2D, false)),
        b'W' | b'w' => Some((0x12, false)),
        b'X' | b'x' => Some((0x2B, false)),
        b'Y' | b'y' => Some((0x16, false)),
        b'Z' | b'z' => Some((0x2A, false)),
        _ => None,
    }
}

fn press_scancode(vm: &mut X68kVm, code: u8, hold_steps: usize) {
    vm.bus.mfp.push_keyboard_byte(code);
    vm.run_steps(hold_steps);
    vm.bus.mfp.push_keyboard_byte(code | 0x80);
    vm.run_steps(hold_steps);
}

fn type_text(vm: &mut X68kVm, s: &str, steps_per_key: usize) {
    for &b in s.as_bytes() {
        if let Some((code, shift)) = x68k_scancode(b) {
            if shift {
                vm.bus.mfp.push_keyboard_byte(0x70); // SHIFT make
                vm.run_steps(20_000);
            }
            vm.bus.mfp.push_keyboard_byte(code);
            vm.run_steps(steps_per_key / 2);
            vm.bus.mfp.push_keyboard_byte(code | 0x80);
            vm.run_steps(steps_per_key / 2);
            if shift {
                vm.bus.mfp.push_keyboard_byte(0x70 | 0x80); // SHIFT break
                vm.run_steps(20_000);
            }
        }
    }
}

fn dump_gvram_page2_ppm(vm: &mut X68kVm, path: &PathBuf) -> usize {
    // Read X68000 graphic palette ($E82000..$E8201E)
    let mut pal = [(0u8, 0u8, 0u8); 16];
    for i in 0..16u32 {
        let w = vm.bus.read_u16(0x00E8_2000 + i * 2, true).unwrap_or(0);
        let g = (((w >> 11) & 0x1F) * 255 / 31) as u8;
        let r = (((w >> 6) & 0x1F) * 255 / 31) as u8;
        let b = (((w >> 1) & 0x1F) * 255 / 31) as u8;
        pal[i as usize] = (r, g, b);
    }

    let vicon_r2 = vm.bus.read_u16(0x00E8_2600, true).unwrap_or(0x0004);
    let mut tpal = [(0u8, 0u8, 0u8); 16];
    for i in 0..16u32 {
        let w = vm.bus.read_u16(0x00E8_2200 + i * 2, true).unwrap_or(0);
        let g = (((w >> 11) & 0x1F) * 255 / 31) as u8;
        let r = (((w >> 6) & 0x1F) * 255 / 31) as u8;
        let b = (((w >> 1) & 0x1F) * 255 / 31) as u8;
        tpal[i as usize] = (r, g, b);
    }
    let vicon_r0 = vm.bus.read_u16(0x00E8_2400, true).unwrap_or(0x0000);
    let mode_1024 = (vicon_r0 & 0x0004) != 0;
    let pages: [u32; 4] = [0x00C0_0000, 0x00C8_0000, 0x00D0_0000, 0x00D8_0000];
    let (rw, rh) = vm.bus.crtc.active_resolution();
    let w = (rw as usize).clamp(256, 768);
    let h = (rh as usize).clamp(192, 512);
    let mut non_black = 0usize;
    let mut rgb = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        let line_off = if mode_1024 { (y as u32) << 11 } else { (y as u32) << 10 };
        for x in 0..w {
            let x_off = (x as u32) << 1;
            let mut color = (0u8, 0u8, 0u8);
            let mut drawn = false;
            if (vicon_r2 & 0x0020) != 0 {
                let tx = ((x as u32) + (vm.bus.crtc.regs[10] as u32)) & 1023;
                let ty = ((y as u32) + (vm.bus.crtc.regs[11] as u32)) & 1023;
                let t_off = (ty << 7) + (tx >> 3);
                let bit = 7 - (tx & 7);
                let p0 = (vm.bus.read_u8(0x00E0_0000 + t_off, true).unwrap_or(0) >> bit) & 1;
                let p1 = (vm.bus.read_u8(0x00E2_0000 + t_off, true).unwrap_or(0) >> bit) & 1;
                let tidx = (p0 | (p1 << 1)) as usize;
                if tidx != 0 {
                    color = tpal[tidx];
                    drawn = true;
                }
            }
            if !drawn {
                if mode_1024 {
                    if (vicon_r2 & 0x0010) != 0 {
                        let v = (vm.bus.read_u16(0x00C0_0000 + line_off + x_off, true).unwrap_or(0) & 0x0F) as usize;
                        if v != 0 {
                            color = pal[v];
                            drawn = true;
                        }
                    }
                } else {
                    for p in (0..4).rev() {
                        if (vicon_r2 & (1u16 << p)) != 0 {
                            let v = (vm.bus.read_u16(pages[p] + line_off + x_off, true).unwrap_or(0) & 0x0F) as usize;
                            if v != 0 {
                                color = pal[v];
                                drawn = true;
                                break;
                            }
                        }
                    }
                }
            }
            if drawn {
                non_black += 1;
            }
            rgb.push(color.0);
            rgb.push(color.1);
            rgb.push(color.2);
        }
    }
    eprintln!("[runner] Active CRTC resolution: {rw}x{rh} VICON_R2=${vicon_r2:04X} (dumped {w}x{h})");
    let header = format!("P6\n{w} {h}\n255\n");
    let mut out = Vec::with_capacity(header.len() + rgb.len());
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(&rgb);
    std::fs::write(path, out).expect("write PPM");
    non_black
}

fn dump_tvram_ppm(vm: &mut X68kVm, path: &PathBuf) {
    let w = 768usize;
    let h = 512usize;
    let mut rgb = vec![0u8; w * h * 3];
    if let Some(tv) = vm.bus.tvram() {
        for y in 0..h {
            for x in 0..w {
                let byte_idx = y * 128 + (x >> 3);
                let bit = 7 - (x & 7);
                let p0 = (tv[byte_idx] >> bit) & 1;
                let p1 = (tv[0x20000 + byte_idx] >> bit) & 1;
                let v = if (p0 | p1) != 0 { 255u8 } else { 0u8 };
                let off = (y * w + x) * 3;
                rgb[off] = v;
                rgb[off + 1] = v;
                rgb[off + 2] = v;
            }
        }
    }
    let header = format!("P6\n{w} {h}\n255\n");
    let mut out = Vec::with_capacity(header.len() + rgb.len());
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(&rgb);
    std::fs::write(path, out).expect("write TVRAM PPM");
}

/// Build a 1024B/sector BlueSCSI-compatible X68000 bootable/mountable image
/// (`HD5_1024.hda` / `HD0_1024.hda`) matching real `FORMAT.X` (`X68SCSI1` 0x0400 +
/// `X68K` partition table + `SHARP/KG    1.00` BPB), optionally embedding a verified
/// `.SCHDISK` driver (`0x0C00..0x4000`) extracted from a real-hardware formatted `.hda`.
fn make_bluescsi_hda(
    human_xdf: &[u8],
    extra_files: Vec<(String, Vec<u8>)>,
    size_mb: usize,
    schdisk_driver: Option<&[u8]>,
) -> Vec<u8> {
    let mut extras = Vec::new();
    for (fname, data) in extra_files {
        let upper = fname.to_ascii_uppercase();
        let (stem, ext) = upper.split_once('.').unwrap_or((&upper, ""));
        let mut raw_name = [b' '; 8];
        let mut raw_ext = [b' '; 3];
        for (i, b) in stem.bytes().take(8).enumerate() {
            raw_name[i] = b;
        }
        for (i, b) in ext.bytes().take(3).enumerate() {
            raw_ext[i] = b;
        }
        extras.push(ExtractedFile {
            path_dirs: Vec::new(),
            raw_name,
            raw_ext,
            raw_name2: [0u8; 10],
            attr: 0x20, // Archive
            time: 0,
            date: 0x3921, // 2008-09-01
            data,
        });
    }

    let mut img = build_bootable_sxwin_scsi_hdd_with_files(human_xdf, &[], size_mb, extras);
    let total_1024_records = (img.len() / 1024) as u32;
    let last_1024_record = total_1024_records.saturating_sub(1);

    // 1. X68SCSI1 header (LBA 0): 1024 bytes/sector (0x0400), last_block, flags 0x0100
    img[0x08..0x0A].copy_from_slice(&0x0400u16.to_be_bytes());
    img[0x0A..0x0E].copy_from_slice(&last_1024_record.to_be_bytes());
    img[0x0E..0x10].copy_from_slice(&0x0100u16.to_be_bytes());

    // 2. X68K partition table (offset 0x800):
    //    Keep next_free (0x804) strictly < last_record (0x808), matching real FORMAT.X.
    let part_start_rec = u32::from_be_bytes(img[0x818..0x81C].try_into().unwrap());
    let part_size = (total_1024_records - part_start_rec).saturating_sub(0x20); // e.g. 0x3FC0 -> next_free=0x3FE0 < 0x3FFF
    let next_free = part_start_rec + part_size;
    img[0x804..0x808].copy_from_slice(&next_free.to_be_bytes());
    img[0x808..0x80C].copy_from_slice(&last_1024_record.to_be_bytes());
    img[0x80C..0x810].copy_from_slice(&last_1024_record.to_be_bytes());
    img[0x81C..0x820].copy_from_slice(&part_size.to_be_bytes());

    // 3. Partition Boot Sector (offset part_start_rec * 1024):
    //    Restore clean "SHARP/KG    1.00" signature at 0x02..0x12 and populate both
    //    16-bit BPB total_sectors (0x1A, required for <=65535-record volumes) and 32-bit (0x1E).
    let pboot_off = (part_start_rec as usize) * 1024;
    img[pboot_off + 0x02..pboot_off + 0x12].copy_from_slice(b"SHARP/KG    1.00");
    let total16: u16 = if part_size <= 0xFFFF { part_size as u16 } else { 0 };
    img[pboot_off + 0x1A..pboot_off + 0x1C].copy_from_slice(&total16.to_be_bytes());
    img[pboot_off + 0x1E..pboot_off + 0x22].copy_from_slice(&part_size.to_be_bytes());

    // 4. Embed .SCHDISK device driver at 0x0C00..0x4000 if provided from a reference .hda.
    if let Some(drv) = schdisk_driver {
        let len = drv.len().min(0x3400);
        img[0x0C00..0x0C00 + len].copy_from_slice(&drv[..len]);
        eprintln!("[bluescsi] Embedded .SCHDISK driver ({len} bytes from reference .hda)");
    }

    img
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--run-hda") {
        let hda_path = PathBuf::from(args.get(2).map(String::as_str).unwrap_or("build/HD5_1024.hda"));
        let cmd = args.get(3).map(String::as_str).unwrap_or("RINGOTO WIZBOOT.DSK WIZUSER.DSK");
        let out_ppm = PathBuf::from(args.get(4).map(String::as_str).unwrap_or("/tmp/hda_run.ppm"));
        let rounds: usize = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(18);
        let ipl = std::fs::read("roms/IPLROM.DAT").expect("read IPLROM.DAT");
        let cgrom = std::fs::read("roms/CGROM.DAT").expect("read CGROM.DAT");
        let human = std::fs::read("disks/HUMAN302.XDF").expect("read HUMAN302.XDF");
        let hda = std::fs::read(&hda_path).expect("read HDA");

        let mut vm = X68kVm::new(
            VmConfig::app_vm()
                .with_speed_mode(CpuSpeedMode::Burst)
                .with_ram_mb(4),
        );
        vm.bus.load_ipl_rom(&ipl);
        vm.bus.load_cgrom(&cgrom);
        assert!(vm.bus.insert_floppy(0, human, false));
        assert!(vm.bus.insert_scsi_hdd(5, hda));
        vm.bus.set_boot_from_scsi(false);
        vm.reset().unwrap();

        vm.run_steps(18_000_000);
        type_text(&mut vm, "C:\r", 400_000);
        vm.run_steps(2_000_000);
        eprintln!("[run-hda] Typing: {cmd}");
        type_text(&mut vm, &format!("{cmd}\r"), 400_000);

        for r in 0..rounds {
            vm.run_steps(20_000_000);
            let px = dump_gvram_page2_ppm(&mut vm, &out_ppm);
            // Inspect RINGOTO globals via a5/a4
            let rd32 = |vm: &mut X68kVm, a: u32| -> u32 {
                let b0 = vm.bus.read_u8(a, true).unwrap_or(0) as u32;
                let b1 = vm.bus.read_u8(a + 1, true).unwrap_or(0) as u32;
                let b2 = vm.bus.read_u8(a + 2, true).unwrap_or(0) as u32;
                let b3 = vm.bus.read_u8(a + 3, true).unwrap_or(0) as u32;
                (b0 << 24) | (b1 << 16) | (b2 << 8) | b3
            };
            let a4 = vm.cpu_state.a[4];
            let a5 = vm.cpu_state.a[5];
            let aun_a5 = if a5 == a4.wrapping_add(1024) { rd32(&mut vm, a4.wrapping_sub(64)) } else { a5 };
            let bss_base = aun_a5.wrapping_sub(32768);
            let data_base = bss_base.wrapping_sub(68);
            let a_pc = ((vm.bus.read_u8(data_base + 4, true).unwrap_or(0) as u16) << 8)
                | (vm.bus.read_u8(data_base + 5, true).unwrap_or(0) as u16);
            let a_cyc = rd32(&mut vm, data_base);
            let has_d1 = vm.bus.read_u8(aun_a5.wrapping_sub(32232), true).unwrap_or(0);
            let has_d2 = vm.bus.read_u8(aun_a5.wrapping_sub(32231), true).unwrap_or(0);
            let mut arg1 = Vec::new();
            for k in 0..24u32 {
                let c = vm.bus.read_u8(aun_a5.wrapping_sub(31922) + k, true).unwrap_or(0);
                if c == 0 { break; }
                arg1.push(c);
            }
            let mut trk0 = String::new();
            for k in 0..8u32 {
                let b = vm.bus.read_u8(aun_a5.wrapping_sub(24018) + k, true).unwrap_or(0);
                trk0.push_str(&format!("{b:02X}"));
            }
            let h0 = rd32(&mut vm, data_base + 28 + 8) as i32;
            let h1 = rd32(&mut vm, data_base + 28 + 12) as i32;
            let ht0 = vm.bus.read_u8(data_base + 28 + 18, true).unwrap_or(0);
            let mot = vm.bus.read_u8(data_base + 28 + 21, true).unwrap_or(0);
            eprintln!(
                "[run-hda] round {:2}/{}: m68k_PC=${:06X} 6502_PC=${:04X} cyc={} has=({},{}) arg1={:?} h=({},{}) ht0={} mot={} trk0={} px={}",
                r + 1, rounds, vm.cpu_state.pc, a_pc, a_cyc, has_d1, has_d2,
                String::from_utf8_lossy(&arg1), h0, h1, ht0, mot, trk0, px
            );
        }
        return;
    }

    if args.get(1).map(String::as_str) == Some("--verify-hda") {
        let hda_path = PathBuf::from(args.get(2).map(String::as_str).unwrap_or("build/HD5_1024.hda"));
        let ipl = std::fs::read("roms/IPLROM.DAT").expect("read IPLROM.DAT");
        let cgrom = std::fs::read("roms/CGROM.DAT").expect("read CGROM.DAT");
        let human = std::fs::read("disks/HUMAN302.XDF").expect("read HUMAN302.XDF");
        let hda = std::fs::read(&hda_path).expect("read HDA");

        let mut vm = X68kVm::new(
            VmConfig::app_vm()
                .with_speed_mode(CpuSpeedMode::Burst)
                .with_ram_mb(4),
        );
        vm.bus.load_ipl_rom(&ipl);
        vm.bus.load_cgrom(&cgrom);
        assert!(vm.bus.insert_floppy(0, human, false));
        assert!(vm.bus.insert_scsi_hdd(5, hda));
        vm.bus.set_boot_from_scsi(false);
        vm.reset().unwrap();

        vm.run_steps(18_000_000);
        // Check if Human68k mounted drive C: (SCSI ID 5) via DOS _FILES ("C:\*.*")
        let buf: u32 = 0x0032_0000;
        let path: u32 = buf + 0x100;
        for (i, b) in b"C:\\*.*\0".iter().enumerate() {
            vm.bus.write_u8(path + i as u32, *b, true).unwrap();
        }
        let code: u32 = 0x0030_0000;
        let stack: u32 = 0x0031_0000;
        vm.bus.write_u16(code, 0xFF4E, true).unwrap(); // DOS _FILES
        vm.bus.write_u16(code + 2, 0x60FE, true).unwrap();
        let mut a = buf.to_be_bytes().to_vec();
        a.extend_from_slice(&path.to_be_bytes());
        a.extend_from_slice(&0x37u16.to_be_bytes());
        for (i, b) in a.iter().enumerate() {
            vm.bus.write_u8(stack + i as u32, *b, true).unwrap();
        }
        vm.cpu_state.pc = code;
        vm.cpu_state.sr = 0x2700;
        vm.cpu_state.a[7] = stack;
        for _ in 0..1_000_000 {
            vm.step();
            if vm.cpu_state.pc == code + 2 {
                break;
            }
        }
        let ret = vm.cpu_state.d[0] as i32;
        if ret == 0 {
            let raw = &vm.bus.main_ram()[buf as usize + 30..buf as usize + 53];
            let name = String::from_utf8_lossy(raw.split(|b| *b == 0).next().unwrap());
            println!("[verify-hda] SUCCESS! Human68k mounted SCSI ID 5 as C:, first file = '{name}'");
        } else {
            println!("[verify-hda] FAILED! DOS _FILES(C:\\*.*) returned {ret}");
        }
        return;
    }

    if args.get(1).map(String::as_str) == Some("--test-menu") {
        let msx68k_dir = PathBuf::from(args.get(2).map(String::as_str).unwrap_or("."));
        let share_dir = PathBuf::from(args.get(3).map(String::as_str).unwrap_or("build"));
        let ipl = std::fs::read(msx68k_dir.join("roms/IPLROM.DAT")).expect("read IPLROM.DAT");
        let cgrom = std::fs::read(msx68k_dir.join("roms/CGROM.DAT")).expect("read CGROM.DAT");
        let human = std::fs::read(msx68k_dir.join("disks/HUMAN302.XDF")).expect("read HUMAN302.XDF");
        let mut vm = X68kVm::new(
            VmConfig::app_vm().with_speed_mode(CpuSpeedMode::Burst).with_ram_mb(4),
        );
        vm.bus.load_ipl_rom(&ipl);
        vm.bus.load_cgrom(&cgrom);
        assert!(vm.bus.insert_floppy(0, human, false));
        vm.bus.install_host_remote_drives(vec![share_dir.clone()]);
        vm.reset().unwrap();
        vm.run_steps(18_000_000);
        type_text(&mut vm, "C:\r", 400_000);
        vm.run_steps(2_000_000);
        type_text(&mut vm, "RINGOTO\r", 400_000);
        vm.run_steps(12_000_000);
        // Open OPT.1 ($72) menu, move cursor down & toggle SYNC -> TURBO via 'T' hotkey
        press_scancode(&mut vm, 0x72, 1_500_000);
        vm.run_steps(4_000_000);
        type_text(&mut vm, "jjt", 400_000);
        vm.run_steps(2_000_000);
        let px1 = dump_gvram_page2_ppm(&mut vm, &PathBuf::from("build/menu_main.ppm"));
        eprintln!("[menu] Main menu (after cursor move + TURBO toggle) px={px1}");
        // Open Drive 1 file browser, move down twice & up once to test partial row redraw
        type_text(&mut vm, "1", 400_000);
        vm.run_steps(4_000_000);
        type_text(&mut vm, "jjk", 400_000);
        vm.run_steps(2_000_000);
        let px2 = dump_gvram_page2_ppm(&mut vm, &PathBuf::from("build/menu_browse.ppm"));
        eprintln!("[menu] File browser (after jjk cursor move) px={px2}");
        // Back to main menu and trigger Cold Reset (R)
        type_text(&mut vm, "\x1br", 400_000);
        vm.run_steps(12_000_000);
        let px3 = dump_gvram_page2_ppm(&mut vm, &PathBuf::from("build/menu_reset.ppm"));
        eprintln!("[menu] After Cold Reset px={px3}, VICON_R2=${:04X}", vm.bus.read_u16(0x00E8_2600, true).unwrap_or(0));
        return;
    }

    if args.get(1).map(String::as_str) == Some("--diag-disk") {
        let share_dir = PathBuf::from(args.get(2).map(String::as_str).unwrap_or("build"));
        let launch_cmd = args.get(3).map(String::as_str).unwrap_or("RINGOTO DISK1.DSK");
        let max_ms = args.get(4).and_then(|s| s.parse::<u64>().ok()).unwrap_or(150);
        let ipl = std::fs::read("roms/IPLROM.DAT").expect("read IPLROM.DAT");
        let cgrom = std::fs::read("roms/CGROM.DAT").expect("read CGROM.DAT");
        let human = std::fs::read("disks/HUMAN302.XDF").expect("read HUMAN302.XDF");
        let mut vm = X68kVm::new(
            VmConfig::app_vm()
                .with_speed_mode(CpuSpeedMode::Burst)
                .with_ram_mb(4),
        );
        vm.bus.load_ipl_rom(&ipl);
        vm.bus.load_cgrom(&cgrom);
        assert!(vm.bus.insert_floppy(0, human, false));
        vm.bus.install_host_remote_drives(vec![share_dir]);
        vm.reset().unwrap();
        vm.run_steps(18_000_000);
        type_text(&mut vm, "C:\r", 400_000);
        vm.run_steps(2_000_000);
        type_text(&mut vm, &format!("{launch_cmd}\r"), 400_000);
        vm.run_steps(4_000_000);

        let rd_u32 = |vm: &mut X68kVm, a: u32| -> u32 {
            ((vm.bus.read_u8(a, true).unwrap_or(0) as u32) << 24)
                | ((vm.bus.read_u8(a + 1, true).unwrap_or(0) as u32) << 16)
                | ((vm.bus.read_u8(a + 2, true).unwrap_or(0) as u32) << 8)
                | (vm.bus.read_u8(a + 3, true).unwrap_or(0) as u32)
        };
        let mut aun_a5 = 0u32;
        for _ in 0..4000 {
            let pc = vm.cpu_state.pc;
            let a4 = vm.cpu_state.a[4];
            let a5 = vm.cpu_state.a[5];
            if pc < 0x00C0_0000 {
                let cand = if a5 == a4.wrapping_add(1024)
                    && (0x0001_0000..0x003F_0000).contains(&a4)
                {
                    rd_u32(&mut vm, a4.wrapping_sub(64))
                } else {
                    a5
                };
                if (0x0001_8000..0x003F_0000).contains(&cand) {
                    aun_a5 = cand;
                    break;
                }
            }
            vm.run_steps(2_000);
        }
        let d2_base = aun_a5.wrapping_sub(32768);
        let cpu_base = aun_a5.wrapping_sub(32688);
        let clk_addr = aun_a5.wrapping_sub(32650);
        let vsync_addr = aun_a5.wrapping_sub(32012);
        let mut prev_clk = rd_u32(&mut vm, clk_addr);
        let mut prev_acyc = rd_u32(&mut vm, cpu_base);
        let mut prev_trk = vm.bus.read_u8(d2_base + 22, true).unwrap_or(0) >> 1;
        let mut hist = Vec::new();
        let mut trk_counts = [0u32; 35];
        let mut pc_samples = Vec::new();
        let mut idle_streak = 0u32;
        for step in 0..max_ms {
            vm.run_steps(1_000_000);
            let clk = rd_u32(&mut vm, clk_addr);
            let acyc = rd_u32(&mut vm, cpu_base);
            let pc = ((vm.bus.read_u8(cpu_base + 4, true).unwrap_or(0) as u16) << 8)
                | (vm.bus.read_u8(cpu_base + 5, true).unwrap_or(0) as u16);
            let htrk = vm.bus.read_u8(d2_base + 22, true).unwrap_or(0);
            let mot = vm.bus.read_u8(d2_base + 25, true).unwrap_or(0);
            let pend = vm.bus.read_u8(d2_base + 26, true).unwrap_or(0);
            let trk = htrk >> 1;
            if pc_samples.len() < 30 {
                pc_samples.push((step, pc, trk, mot, acyc));
            }
            if clk != prev_clk {
                let d_acyc = acyc.wrapping_sub(prev_acyc);
                let d_clk = clk.wrapping_sub(prev_clk);
                if (trk as usize) < 35 {
                    trk_counts[trk as usize] += d_clk;
                }
                if hist.len() < 40 {
                    hist.push((step, prev_trk, trk, d_clk, d_acyc, acyc));
                }
                prev_clk = clk;
                prev_acyc = acyc;
                prev_trk = trk;
            }
            if step > 10 && (mot == 0 || pend != 0) && acyc > 1_000_000 {
                idle_streak += 1;
                if idle_streak >= 3 {
                    let vs = rd_u32(&mut vm, vsync_addr);
                    eprintln!(
                        "[diag] {launch_cmd}: motor idle at step={step} a_cyc={acyc} ({:.2}s Apple II) vsync={vs} ({:.2}s host) total_trk_sw={clk}",
                        acyc as f64 / 1_020_484.0,
                        vs as f64 / 55.537
                    );
                    break;
                }
            } else {
                idle_streak = 0;
            }
        }
        let acyc = rd_u32(&mut vm, cpu_base);
        let clk = rd_u32(&mut vm, clk_addr);
        let vs = rd_u32(&mut vm, vsync_addr);
        eprintln!(
            "[diag] FINAL {launch_cmd}: a_cyc={acyc} ({:.2}s Apple II) vsync={vs} ({:.2}s host) trk_sw={clk}",
            acyc as f64 / 1_020_484.0,
            vs as f64 / 55.537
        );
        eprintln!("[diag] First 30 track switches (step, old->new, d_sw, d_acyc, revs):");
        for (st, ot, nt, dc, da, ac) in hist.iter().take(30) {
            eprintln!("  step={st:3} T{ot:02}->T{nt:02} (+{dc} sw) d_acyc={da:7} ({:.2} revs) total={:.2}s", *da as f64 / 212992.0, *ac as f64 / 1_020_484.0);
        }
        let unique: usize = trk_counts.iter().filter(|&&c| c > 0).count();
        eprintln!("[diag] Unique tracks touched={unique}, top tracks: {:?}",
            trk_counts.iter().enumerate().filter(|&(_, &c)| c > 0).collect::<Vec<_>>());
        eprintln!("[diag] PC samples:");
        for (st, pc, trk, mot, ac) in &pc_samples {
            eprintln!("  step={st:2} PC=${pc:04X} T{trk:02} mot={mot} t={:.2}s", *ac as f64 / 1_020_484.0);
        }
        return;
    }

    if args.get(1).map(String::as_str) == Some("--boot-prodos") {
        let msx68k_dir = PathBuf::from(args.get(2).map(String::as_str).unwrap_or("."));
        let share_dir = PathBuf::from(args.get(3).map(String::as_str).unwrap_or("build"));
        let out_ppm = PathBuf::from(args.get(4).map(String::as_str).unwrap_or("build/prodos_screen.ppm"));
        let rounds: usize = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(15);
        let launch_cmd = args.get(6).map(String::as_str).unwrap_or("RINGOTO DISK1.DSK");

        let ipl = std::fs::read(msx68k_dir.join("roms/IPLROM.DAT")).expect("read IPLROM.DAT");
        let cgrom = std::fs::read(msx68k_dir.join("roms/CGROM.DAT")).expect("read CGROM.DAT");
        let human = std::fs::read(msx68k_dir.join("disks/HUMAN302.XDF")).expect("read HUMAN302.XDF");

        let mut vm = X68kVm::new(
            VmConfig::app_vm()
                .with_speed_mode(CpuSpeedMode::Burst)
                .with_ram_mb(4),
        );
        vm.bus.load_ipl_rom(&ipl);
        vm.bus.load_cgrom(&cgrom);
        assert!(vm.bus.insert_floppy(0, human, false));
        vm.bus.install_host_remote_drives(vec![share_dir.clone()]);
        vm.reset().unwrap();

        vm.run_steps(18_000_000);
        type_text(&mut vm, "C:\r", 400_000);
        vm.run_steps(2_000_000);
        type_text(&mut vm, &format!("{launch_cmd}\r"), 400_000);

        let mut idle_hits = 0usize;
        let mut aun_a5 = 0u32;
        for r in 0..rounds {
            vm.run_steps(20_000_000);
            let rd_u32 = |vm: &mut X68kVm, a: u32| -> u32 {
                let b0 = vm.bus.read_u8(a, true).unwrap_or(0) as u32;
                let b1 = vm.bus.read_u8(a + 1, true).unwrap_or(0) as u32;
                let b2 = vm.bus.read_u8(a + 2, true).unwrap_or(0) as u32;
                let b3 = vm.bus.read_u8(a + 3, true).unwrap_or(0) as u32;
                (b0 << 24) | (b1 << 16) | (b2 << 8) | b3
            };
            let rd_u16 = |vm: &mut X68kVm, a: u32| -> u16 {
                let b0 = vm.bus.read_u8(a, true).unwrap_or(0) as u16;
                let b1 = vm.bus.read_u8(a + 1, true).unwrap_or(0) as u16;
                (b0 << 8) | b1
            };
            if aun_a5 == 0 {
                for _ in 0..4000 {
                    let pc = vm.cpu_state.pc;
                    let a4 = vm.cpu_state.a[4];
                    let a5 = vm.cpu_state.a[5];
                    if pc < 0x00C0_0000 {
                        let cand = if a5 == a4.wrapping_add(1024)
                            && (0x0001_0000..0x003F_0000).contains(&a4)
                        {
                            rd_u32(&mut vm, a4.wrapping_sub(64))
                        } else {
                            a5
                        };
                        if (0x0001_8000..0x003F_0000).contains(&cand) {
                            aun_a5 = cand;
                            break;
                        }
                    }
                    vm.run_steps(2_000);
                }
            }
            let d2_base = aun_a5.wrapping_sub(32768);
            let cpu_base = aun_a5.wrapping_sub(32688);
            let clk_addr = aun_a5.wrapping_sub(32650);
            let vsync_addr = aun_a5.wrapping_sub(32012);
            let a_cyc = rd_u32(&mut vm, cpu_base);
            let a_pc = rd_u16(&mut vm, cpu_base + 4);
            let d2_htrk = vm.bus.read_u8(d2_base + 22, true).unwrap_or(0);
            let d2_mot = vm.bus.read_u8(d2_base + 25, true).unwrap_or(0);
            let d2_pos = rd_u16(&mut vm, d2_base + 20);
            let cache_clk = rd_u32(&mut vm, clk_addr);
            let vsyncs = rd_u32(&mut vm, vsync_addr);
            let px = dump_gvram_page2_ppm(&mut vm, &out_ppm);
            eprintln!(
                "[prodos] round {:2}/{}: PC=${:04X} a_cyc={} ({:.2}s) vsync={} ({:.2}s) htrk={} mot={} pos={} trk_sw={} px={}",
                r + 1,
                rounds,
                a_pc,
                a_cyc,
                a_cyc as f64 / 1_020_484.0,
                vsyncs,
                vsyncs as f64 / 55.537,
                d2_htrk,
                d2_mot,
                d2_pos,
                cache_clk,
                px
            );
            if r >= 40 && d2_mot == 0 && px > 500 {
                idle_hits += 1;
                if idle_hits >= 2 {
                    eprintln!("[prodos] Screen ready & motor idle; stopping early.");
                    break;
                }
            } else {
                idle_hits = 0;
            }
        }
        // Dump Apple II MAIN_RAM ($0800..$081F, $0900..$091F, $003A..$003B Monitor PCL/PCH)
        let bss_base = vm.cpu_state.a[5].wrapping_sub(32768);
        let main_ram = bss_base.wrapping_add(0x0000_C9AE);
        let pcl = vm.bus.read_u8(main_ram + 0x003A, true).unwrap_or(0);
        let pch = vm.bus.read_u8(main_ram + 0x003B, true).unwrap_or(0);
        eprintln!("[prodos] Monitor saved PC=${:02X}{:02X}", pch, pcl);
        for &base in &[0x0800u32, 0x0900u32, 0x2000u32] {
            let mut hex = String::new();
            for i in 0..16u32 {
                let v = vm.bus.read_u8(main_ram + base + i, true).unwrap_or(0);
                hex.push_str(&format!("{v:02X} "));
            }
            eprintln!("[prodos] RAM ${base:04X}: {hex}");
        }
        return;
    }

    if args.get(1).map(String::as_str) == Some("--test-v090") {
        let msx68k_dir = PathBuf::from(args.get(2).map(String::as_str).unwrap_or("."));
        let share_dir = PathBuf::from(args.get(3).map(String::as_str).unwrap_or("build"));
        let out_dir = PathBuf::from(args.get(4).map(String::as_str).unwrap_or("build"));
        let ipl = std::fs::read(msx68k_dir.join("roms/IPLROM.DAT")).expect("read IPLROM.DAT");
        let cgrom = std::fs::read(msx68k_dir.join("roms/CGROM.DAT")).expect("read CGROM.DAT");
        let human = std::fs::read(msx68k_dir.join("disks/HUMAN302.XDF")).expect("read HUMAN302.XDF");
        let mut vm = X68kVm::new(
            VmConfig::app_vm().with_speed_mode(CpuSpeedMode::Burst).with_ram_mb(4),
        );
        vm.bus.load_ipl_rom(&ipl);
        vm.bus.load_cgrom(&cgrom);
        assert!(vm.bus.insert_floppy(0, human, false));
        vm.bus.install_host_remote_drives(vec![share_dir.clone()]);
        vm.reset().unwrap();
        vm.run_steps(18_000_000);
        type_text(&mut vm, "C:\r", 400_000);
        vm.run_steps(2_000_000);
        // Launch with DISK1.DSK + TotalReplay5_1.po so D1 & H1 lamps + 6 setting icons + speed all show
        type_text(&mut vm, "RINGOTO DISK1.DSK TotalReplay5_1.po\r", 400_000);
        vm.run_steps(18_000_000);

        // Helper: composite 384x256 GVRAM + Cynthia hardware sprites ($EB0000/$EB8000/$E82200)
        let dump_composite = |vm: &mut X68kVm, path: &PathBuf| {
            let w = 384usize;
            let h = 256usize;
            let vicon_r2 = vm.bus.read_u16(0x00E8_2600, true).unwrap_or(0);
            let grb_to_rgb = |w: u16| -> (u8, u8, u8) {
                let g = (((w >> 11) & 31) * 255 / 31) as u8;
                let r = (((w >> 6) & 31) * 255 / 31) as u8;
                let b = (((w >> 1) & 31) * 255 / 31) as u8;
                (r, g, b)
            };
            let mut gpal = [(0u8, 0u8, 0u8); 16];
            for i in 0..16 {
                gpal[i] = grb_to_rgb(vm.bus.read_u16(0x00E8_2000 + (i as u32) * 2, true).unwrap_or(0));
            }
            let mut spal = [(0u8, 0u8, 0u8); 256];
            for i in 0..256 {
                spal[i] = grb_to_rgb(vm.bus.read_u16(0x00E8_2200 + (i as u32) * 2, true).unwrap_or(0));
            }
            let pages: [u32; 4] = [0x00C0_0000, 0x00C8_0000, 0x00D0_0000, 0x00D8_0000];
            let mut rgb = vec![0u8; w * h * 3];
            for y in 0..h {
                let line_off = (y as u32) * 1024;
                for x in 0..w {
                    let x_off = (x as u32) * 2;
                    for p in (0..4).rev() {
                        if (vicon_r2 & (1u16 << p)) != 0 {
                            let v = (vm.bus.read_u16(pages[p] + line_off + x_off, true).unwrap_or(0) & 0x0F) as usize;
                            if v != 0 {
                                let off = (y * w + x) * 3;
                                rgb[off] = gpal[v].0;
                                rgb[off + 1] = gpal[v].1;
                                rgb[off + 2] = gpal[v].2;
                                break;
                            }
                        }
                    }
                }
            }
            // Overlay Cynthia sprites 0..14 when VICON_R2 bit 6 (SP) is enabled
            let sp_en = (vicon_r2 & 0x0040) != 0 && (vm.bus.read_u16(0x00EB_0808, true).unwrap_or(0) & 0x0200) != 0;
            if sp_en {
                for s in (0..16u32).rev() {
                    let sx = vm.bus.read_u16(0x00EB_0000 + s * 8, true).unwrap_or(0);
                    let sy = vm.bus.read_u16(0x00EB_0002 + s * 8, true).unwrap_or(0);
                    let attr = vm.bus.read_u16(0x00EB_0004 + s * 8, true).unwrap_or(0);
                    let prw = vm.bus.read_u16(0x00EB_0006 + s * 8, true).unwrap_or(0);
                    if (prw & 3) == 0 { continue; }
                    let pat = (attr & 0xFF) as u32;
                    let pal_blk = ((attr >> 8) & 0x0F) as usize;
                    let x0 = (sx & 0x3FF) as i32 - 16;
                    let y0 = (sy & 0x3FF) as i32 - 16;
                    for dy in 0..16i32 {
                        let py = y0 + dy;
                        if py < 0 || py >= h as i32 { continue; }
                        for dx in 0..16i32 {
                            let px = x0 + dx;
                            if px < 0 || px >= w as i32 { continue; }
                            let woff = (pat << 6) + (((dx as u32) >> 3) << 5) + ((dy as u32) << 1) + (((dx as u32) & 7) >> 2);
                            let word = vm.bus.read_u16(0x00EB_8000 + woff * 2, true).unwrap_or(0);
                            let shift = (3 - ((dx as u32) & 3)) << 2;
                            let ci = ((word >> shift) & 0x0F) as usize;
                            if ci != 0 {
                                let c = spal[pal_blk * 16 + ci];
                                let off = (py as usize * w + px as usize) * 3;
                                rgb[off] = c.0;
                                rgb[off + 1] = c.1;
                                rgb[off + 2] = c.2;
                            }
                        }
                    }
                }
            }
            let header = format!("P6\n{w} {h}\n255\n");
            let mut out = Vec::with_capacity(header.len() + rgb.len());
            out.extend_from_slice(header.as_bytes());
            out.extend_from_slice(&rgb);
            std::fs::write(path, out).expect("write composite PPM");
        };

        let press_opt2_combo = |vm: &mut X68kVm, code: u8| {
            vm.bus.mfp.push_keyboard_byte(0x73); // OPT.2 make
            vm.run_steps(800_000);
            vm.bus.mfp.push_keyboard_byte(code); // key make
            vm.run_steps(1_500_000);
            vm.bus.mfp.push_keyboard_byte(code | 0x80); // key break
            vm.run_steps(800_000);
            vm.bus.mfp.push_keyboard_byte(0x73 | 0x80); // OPT.2 break
            vm.run_steps(1_500_000);
        };

        // Verify Human68k MCB shrink: read process PDB from $001C28 (Human68k current PDB ptr) or scan MCBs
        // Walk Human68k MCB chain starting from kernel low memory or locate RINGOTO's MCB via a4/a5 region
        let a4_reg = vm.cpu_state.a[4];
        let a5_reg = vm.cpu_state.a[5];
        let ref_addr = if (0x0001_0000..0x003F_0000).contains(&a4_reg) { a4_reg } else { a5_reg };
        // Scan backward in 16B steps for MCB where block_end > ref_addr and block_end - mcb < 600KB
        let mut found_mcb = None;
        let mut addr = ref_addr & !0xF;
        while addr >= 0x0001_0000 {
            let prev_mcb = ((vm.bus.read_u16(addr, true).unwrap_or(0) as u32) << 16)
                | (vm.bus.read_u16(addr + 2, true).unwrap_or(0) as u32);
            let bend = ((vm.bus.read_u16(addr + 8, true).unwrap_or(0) as u32) << 16)
                | (vm.bus.read_u16(addr + 10, true).unwrap_or(0) as u32);
            let next_mcb = ((vm.bus.read_u16(addr + 12, true).unwrap_or(0) as u32) << 16)
                | (vm.bus.read_u16(addr + 14, true).unwrap_or(0) as u32);
            if prev_mcb >= 0x0000_6000 && prev_mcb < addr && bend > ref_addr && bend <= 0x0040_0000
                && (next_mcb == 0 || (next_mcb >= bend && next_mcb < 0x0040_0000))
            {
                let sz = bend - (addr + 16);
                if sz >= 300_000 && sz <= 600_000 {
                    found_mcb = Some((addr + 16, bend, sz, next_mcb));
                    break;
                }
            }
            addr -= 16;
        }
        if let Some((pdb, bend, sz, next_mcb)) = found_mcb {
            let free_gap = if next_mcb > bend { next_mcb - bend } else { 0x0040_0000 - bend };
            eprintln!("[v090] MCB shrunk OK: pdb=${pdb:06X} end=${bend:06X} size={}B (~{}KB) free_after={}KB (next_mcb=${next_mcb:06X})",
                sz, sz / 1024, free_gap / 1024);
            assert!(free_gap >= 2_500_000, "Expected >=2.5MB freed after _SETBLOCK on 4MB VM");
        } else {
            panic!("[v090] Failed to confirm shrunk RINGOTO MCB (ref=${ref_addr:06X})");
        }

        // 1. Default COLOR mode + bottom OSD bar (all 14 sprites)
        let gp15_col = vm.bus.read_u16(0x00E8_201E, true).unwrap_or(0);
        let gp9_col = vm.bus.read_u16(0x00E8_2012, true).unwrap_or(0);
        let r2_0 = vm.bus.read_u16(0x00E8_2600, true).unwrap_or(0);
        dump_composite(&mut vm, &out_dir.join("v090_osd_color.ppm"));
        eprintln!("[v090] COLOR: GPAL[9]=${gp9_col:04X} GPAL[15]=${gp15_col:04X} VICON_R2=${r2_0:04X}");

        // 2. Live OPT.2 + C (COLOR -> WHITE), OPT.2 + T (TURBO), OPT.2 + A (AUDIO OFF)
        press_opt2_combo(&mut vm, 0x2C); // C -> WHITE
        let gp9_w = vm.bus.read_u16(0x00E8_2012, true).unwrap_or(0);
        let gp15_w = vm.bus.read_u16(0x00E8_201E, true).unwrap_or(0);
        press_opt2_combo(&mut vm, 0x15); // T -> TURBO
        press_opt2_combo(&mut vm, 0x1E); // A -> AUDIO OFF
        dump_composite(&mut vm, &out_dir.join("v090_osd_white_turbo.ppm"));
        eprintln!("[v090] WHITE+TURBO+MUTE: GPAL[9]=${gp9_w:04X} GPAL[15]=${gp15_w:04X}");
        assert_eq!(gp9_w, 0x9CE6, "OPT.2+C should switch to WHITE palette");

        // 3. Live OPT.2 + C (WHITE -> GREEN) + OPT.2 + V (VBL HOST 1/1) + OPT.2 + F (FRAME 1/2)
        press_opt2_combo(&mut vm, 0x2C); // C -> GREEN
        press_opt2_combo(&mut vm, 0x2D); // V -> HOST 1/1
        press_opt2_combo(&mut vm, 0x21); // F -> 1/2
        let gp15_g = vm.bus.read_u16(0x00E8_201E, true).unwrap_or(0);
        dump_composite(&mut vm, &out_dir.join("v090_osd_green.ppm"));
        eprintln!("[v090] GREEN: GPAL[15]=${gp15_g:04X}");
        assert_eq!(gp15_g, 0xF990, "OPT.2+C should switch to GREEN palette");

        // 4. Live OPT.2 + O (OSD OFF -> ON)
        press_opt2_combo(&mut vm, 0x19); // O -> OSD OFF
        let r2_off = vm.bus.read_u16(0x00E8_2600, true).unwrap_or(0);
        assert_eq!(r2_off & 0x0040, 0, "OPT.2+O should disable OSD sprite bit");
        press_opt2_combo(&mut vm, 0x19); // O -> OSD ON
        let r2_on = vm.bus.read_u16(0x00E8_2600, true).unwrap_or(0);
        assert_eq!(r2_on & 0x0040, 0x0040, "OPT.2+O should re-enable OSD sprite bit");
        eprintln!("[v090] OPT.2+O: VICON_R2 off=${r2_off:04X} on=${r2_on:04X}");

        // 5. Open OPT.1 menu and Quit cleanly via 'Q' -> verify return to Human68k prompt!
        press_scancode(&mut vm, 0x72, 1_500_000);
        vm.run_steps(4_000_000);
        dump_gvram_page2_ppm(&mut vm, &out_dir.join("v090_menu.ppm"));
        type_text(&mut vm, "q", 400_000);
        vm.run_steps(10_000_000);
        // Verify Human68k regained control cleanly (user mode SR bit 13 == 0 or prompt active, and can run DIR/MEM)
        type_text(&mut vm, "FREE\r", 400_000);
        vm.run_steps(8_000_000);
        dump_tvram_ppm(&mut vm, &out_dir.join("v090_exit_tvram.ppm"));
        eprintln!("[v090] After QUIT + FREE: PC=${:06X} SR=${:04X}", vm.cpu_state.pc, vm.cpu_state.sr);
        return;
    }

    if args.get(1).map(String::as_str) == Some("--bench") {
        let msx68k_dir = PathBuf::from(args.get(2).map(String::as_str).unwrap_or("."));
        let share_dir = PathBuf::from(args.get(3).map(String::as_str).unwrap_or("build"));
        let ipl = std::fs::read(msx68k_dir.join("roms/IPLROM.DAT")).expect("read IPLROM.DAT");
        let cgrom = std::fs::read(msx68k_dir.join("roms/CGROM.DAT")).expect("read CGROM.DAT");
        let human = std::fs::read(msx68k_dir.join("disks/HUMAN302.XDF")).expect("read HUMAN302.XDF");

        let mut vm = X68kVm::new(
            VmConfig::app_vm()
                .with_speed_mode(CpuSpeedMode::Burst)
                .with_ram_mb(4),
        );
        vm.bus.load_ipl_rom(&ipl);
        vm.bus.load_cgrom(&cgrom);
        assert!(vm.bus.insert_floppy(0, human, false));
        vm.bus.install_host_remote_drives(vec![share_dir.clone()]);
        vm.reset().unwrap();

        // Boot Human68k and launch RINGOTO.X
        vm.run_steps(18_000_000);
        type_text(&mut vm, "C:\r", 400_000);
        vm.run_steps(2_000_000);
        type_text(&mut vm, "RINGOTO\r", 400_000);
        vm.run_steps(35_000_000);

        let rd_u32 = |vm: &mut X68kVm, a: u32| -> u32 {
            let b0 = vm.bus.read_u8(a, true).unwrap_or(0) as u32;
            let b1 = vm.bus.read_u8(a + 1, true).unwrap_or(0) as u32;
            let b2 = vm.bus.read_u8(a + 2, true).unwrap_or(0) as u32;
            let b3 = vm.bus.read_u8(a + 3, true).unwrap_or(0) as u32;
            (b0 << 24) | (b1 << 16) | (b2 << 8) | b3
        };
        // Sample until the 68000 is inside run_slice_fast (a5 == a4 + 1024) and read CTX_CPU_PTR at -44(a4).
        let mut aun_a5 = 0u32;
        let mut cpu_base = 0u32;
        for _ in 0..8000 {
            let pc = vm.cpu_state.pc;
            let a4 = vm.cpu_state.a[4];
            let a5 = vm.cpu_state.a[5];
            if pc < 0x00C0_0000
                && a5 == a4.wrapping_add(1024)
                && (0x0001_0000..0x003F_0000).contains(&a4)
            {
                let cand_a5 = rd_u32(&mut vm, a4.wrapping_sub(64));
                let cand_cpu = rd_u32(&mut vm, a4.wrapping_sub(44));
                if (0x0001_8000..0x003F_0000).contains(&cand_cpu) {
                    let c0 = rd_u32(&mut vm, cand_cpu);
                    vm.run_steps(200_000);
                    let c1 = rd_u32(&mut vm, cand_cpu);
                    if c1 != c0 {
                        aun_a5 = cand_a5;
                        cpu_base = cand_cpu;
                        break;
                    }
                }
            }
            vm.run_steps(2_000);
        }
        assert!(cpu_base != 0, "failed to locate CPU struct via -44(a4)");
        let read_apple_cyc = |vm: &mut X68kVm| -> u32 { rd_u32(vm, cpu_base) };
        let read_apple_pc = |vm: &mut X68kVm| -> u16 {
            let hi = vm.bus.read_u8(cpu_base + 4, true).unwrap_or(0) as u16;
            let lo = vm.bus.read_u8(cpu_base + 5, true).unwrap_or(0) as u16;
            (hi << 8) | lo
        };
        let c0 = read_apple_cyc(&mut vm);
        vm.run_steps(300_000);
        let c1 = read_apple_cyc(&mut vm);
        eprintln!("[bench] a5=${aun_a5:06X} CPU=${cpu_base:06X} PC=${:04X}, sanity total_cycles: {c0} -> {c1} (+{})", read_apple_pc(&mut vm), c1.wrapping_sub(c0));

        // Switch to TURBO via OPT.1 ($72) menu 'T' hotkey so TimeKeeper does not throttle fast builds
        press_scancode(&mut vm, 0x72, 1_500_000);
        vm.run_steps(3_000_000);
        type_text(&mut vm, "t\x1b", 400_000);
        vm.run_steps(3_000_000);

        // Start an infinite Applesoft BASIC loop so CPU never finishes into the $C000 key-wait loop
        type_text(&mut vm, "10 FOR I=1 TO 9999:NEXT:GOTO 10\r", 1_600_000);
        type_text(&mut vm, "RUN\r", 1_600_000);
        vm.run_steps(2_000_000);
        eprintln!("[bench] After RUN (TURBO): PC=${:04X}", read_apple_pc(&mut vm));

        const APPLE_HZ: f64 = 1_020_484.0;
        for (label, mode, host_hz) in [
            ("10MHz (X68000)", CpuSpeedMode::Mhz10, 10_000_000u32),
            ("16MHz (XVI)", CpuSpeedMode::Mhz16, 16_000_000u32),
            ("24MHz (RedZone)", CpuSpeedMode::Mhz24, 24_000_000u32),
        ] {
            vm.set_speed_mode(mode);
            let a_start = read_apple_cyc(&mut vm);
            let m_start = vm.cpu_state.total_cycles;
            // Measure 1.0 second of emulated host time to minimize 4096-cycle slice quantization
            let target_host_cyc = host_hz;
            vm.run_cycles(target_host_cyc);
            let a_end = read_apple_cyc(&mut vm);
            let m_end = vm.cpu_state.total_cycles;
            let a_delta = a_end.wrapping_sub(a_start) as f64;
            let m_delta = (m_end - m_start) as f64;
            let elapsed_sec = m_delta / (host_hz as f64);
            let eff_apple_hz = a_delta / elapsed_sec;
            let pct = (eff_apple_hz / APPLE_HZ) * 100.0;
            let m68k_per_6502_cyc = m_delta / a_delta.max(1.0);
            println!(
                "{label:<16} | Apple II: {eff_apple_hz:>9.0} Hz ({pct:>5.1}% realtime) | {m68k_per_6502_cyc:>6.1} m68k cyc / 6502 cyc (~{:.0} m68k cyc / 6502 insn)",
                m68k_per_6502_cyc * 3.3
            );
        }
        return;
    }

    if args.get(1).map(String::as_str) == Some("--make-bluescsi") {
        let out_hda = PathBuf::from(args.get(2).map(String::as_str).unwrap_or("build/HD5_1024.hda"));
        let human_path = PathBuf::from(args.get(3).map(String::as_str).unwrap_or("disks/HUMAN302.XDF"));
        let human = std::fs::read(&human_path).expect("read HUMAN302.XDF");
        let mut extra = Vec::new();
        let mut schdisk_driver: Option<Vec<u8>> = None;
        let mut i = 4usize;
        while i < args.len() {
            if args[i] == "--schdisk-from" {
                let ref_path = args.get(i + 1).expect("--schdisk-from requires a path");
                let mut f = std::fs::File::open(ref_path)
                    .unwrap_or_else(|e| panic!("open --schdisk-from {ref_path}: {e}"));
                use std::io::{Read, Seek, SeekFrom};
                f.seek(SeekFrom::Start(0x0C00)).expect("seek 0x0C00");
                let mut buf = vec![0u8; 0x3400];
                f.read_exact(&mut buf).expect("read 0x0C00..0x4000");
                assert_eq!(
                    &buf[0x0E..0x16],
                    b"\x01SCHDISK",
                    "{ref_path} does not contain a valid .SCHDISK header at 0x0C00"
                );
                eprintln!("[bluescsi] Loaded .SCHDISK driver from {ref_path}");
                schdisk_driver = Some(buf);
                i += 2;
                continue;
            }
            let p = &args[i];
            let pb = PathBuf::from(p);
            let name = pb.file_name().unwrap().to_string_lossy().into_owned();
            let data = std::fs::read(&pb).unwrap_or_else(|e| panic!("read {p}: {e}"));
            eprintln!("[bluescsi] Adding {name} ({} bytes)", data.len());
            extra.push((name, data));
            i += 1;
        }
        if schdisk_driver.is_none() {
            eprintln!("[bluescsi] Note: no --schdisk-from specified; 0x0C00 .SCHDISK area left empty");
        }
        let img = make_bluescsi_hda(&human, extra, 16, schdisk_driver.as_deref());
        std::fs::write(&out_hda, &img).expect("write BlueSCSI .hda");
        eprintln!(
            "[bluescsi] Wrote {} ({} MB, 1024B/sector, X68SCSI1 + Human68k v3.02)",
            out_hda.display(),
            img.len() / (1024 * 1024)
        );
        return;
    }
    let msx68k_dir = PathBuf::from(args.get(1).map(String::as_str).unwrap_or("."));
    let share_dir = PathBuf::from(args.get(2).map(String::as_str).unwrap_or("build"));
    let out_ppm = PathBuf::from(args.get(3).map(String::as_str).unwrap_or("build/screen.ppm"));
    let tv_ppm = out_ppm.with_file_name("tvram.ppm");

    let ipl = std::fs::read(msx68k_dir.join("roms/IPLROM.DAT")).expect("read IPLROM.DAT");
    let cgrom = std::fs::read(msx68k_dir.join("roms/CGROM.DAT")).expect("read CGROM.DAT");
    let human = std::fs::read(msx68k_dir.join("disks/HUMAN302.XDF")).expect("read HUMAN302.XDF");

    let mut vm = X68kVm::new(
        VmConfig::app_vm()
            .with_speed_mode(CpuSpeedMode::Burst)
            .with_ram_mb(4),
    );
    vm.bus.load_ipl_rom(&ipl);
    vm.bus.load_cgrom(&cgrom);
    assert!(vm.bus.insert_floppy(0, human, false), "insert HUMAN302.XDF");
    vm.bus.install_host_remote_drives(vec![share_dir]);
    vm.reset().expect("reset X68kVm");

    eprintln!("[runner] Booting Human68k v3.02...");
    vm.run_steps(18_000_000);
    eprintln!(
        "[runner] Booted: PC=${:06X}, SR=${:04X}",
        vm.cpu_state.pc, vm.cpu_state.sr
    );

    // Switch to remote drive (C:) and launch RINGOTO.X
    eprintln!("[runner] Typing C: and RINGOTO...");
    type_text(&mut vm, "C:\r", 400_000);
    vm.run_steps(2_000_000);
    type_text(&mut vm, "RINGOTO\r", 400_000);

    // Let RINGOTO.X load APPLE2.ROM, boot Applesoft BASIC, and render to GVRAM Page 2
    eprintln!("[runner] Running RINGOTO.X (Applesoft BASIC boot)...");
    vm.run_steps(40_000_000);
    let px_boot = dump_gvram_page2_ppm(&mut vm, &out_ppm);
    dump_tvram_ppm(&mut vm, &tv_ppm);
    eprintln!(
        "[runner] After boot: PC=${:06X}, SR=${:04X}, VICON_R2=${:04X}, Page2 non-black pixels={px_boot}",
        vm.cpu_state.pc,
        vm.cpu_state.sr,
        vm.bus.read_u16(0x00E8_2600, true).unwrap_or(0)
    );

    // Type PRINT 1+2 and capture again
    eprintln!("[runner] Typing PRINT 1+2...");
    type_text(&mut vm, "PRINT 1+2\r", 800_000);
    vm.run_steps(20_000_000);
    let px_after = dump_gvram_page2_ppm(&mut vm, &out_ppm);
    eprintln!(
        "[runner] After PRINT 1+2: PC=${:06X}, Page2 non-black pixels={px_after}, saved {}",
        vm.cpu_state.pc,
        out_ppm.display()
    );

    // Send ESC to exit cleanly back to Human68k
    type_text(&mut vm, "\x1B", 400_000);
    vm.run_steps(2_000_000);
    eprintln!(
        "[runner] After ESC: PC=${:06X}, SR=${:04X}",
        vm.cpu_state.pc, vm.cpu_state.sr
    );
}
