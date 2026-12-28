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
        b'0' => Some((0x0B, false)),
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

    let (rw, rh) = vm.bus.crtc.active_resolution();
    let w = (rw as usize).clamp(256, 512);
    let h = (rh as usize).clamp(192, 512);
    let mut non_black = 0usize;
    let mut rgb = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            // Page 2 = $00D00000, stride 512 words = 1024 bytes/line
            let addr = 0x00D0_0000u32 + ((y as u32) << 10) + ((x as u32) << 1);
            let px = (vm.bus.read_u16(addr, true).unwrap_or(0) & 0x0F) as usize;
            if px != 0 {
                non_black += 1;
            }
            let (r, g, b) = pal[px];
            rgb.push(r);
            rgb.push(g);
            rgb.push(b);
        }
    }
    eprintln!("[runner] Active CRTC resolution: {rw}x{rh} (dumped {w}x{h})");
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

/// Convert a 1024B-record msx68k SCSI image into a 512B/sector BlueSCSI-compatible
/// X68000 bootable image (`HD0_512.hda` / `HD1_512.hda`).
fn make_bluescsi_hda(
    human_xdf: &[u8],
    extra_files: Vec<(String, Vec<u8>)>,
    size_mb: usize,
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
    let total_512_sectors = (img.len() / 512) as u32;
    let last_512_sector = total_512_sectors.saturating_sub(1);

    // 1. Update X68SCSI1 header (LBA 0) for 512B physical sectors
    img[0x08..0x0A].copy_from_slice(&0x0200u16.to_be_bytes()); // 512 bytes/sector
    img[0x0A..0x0E].copy_from_slice(&last_512_sector.to_be_bytes());

    // 2. Patch SCSI IPL (offset 0x400 = LBA 2) to read partition boot sector with D5=1 (512B/sector)
    let part_start_rec = u32::from_be_bytes(img[0x818..0x81C].try_into().unwrap());
    let part_start_lba512 = part_start_rec * 2;
    let mut ipl = [0u8; 1024];
    ipl[0x00..0x02].copy_from_slice(&[0x60, 0x06]); // bra.s +6
    ipl[0x02..0x08].copy_from_slice(b"X68IPL");
    let mut c1 = Vec::new();
    c1.extend_from_slice(&[0x70, 0xF5]); // moveq #-11, %d0 (IOCS _SCSIDRV)
    c1.extend_from_slice(&[0x72, 0x21]); // moveq #0x21, %d1 (_S_READ)
    c1.extend_from_slice(&[0x24, 0x3C]); // move.l #part_start_lba512, %d2
    c1.extend_from_slice(&part_start_lba512.to_be_bytes());
    c1.extend_from_slice(&[0x76, 0x02]); // moveq #2, %d3 (2 x 512B = 1024B)
    c1.extend_from_slice(&[0x7A, 0x01]); // moveq #1, %d5 (512 bytes/sector)
    c1.extend_from_slice(&[0x22, 0x7C, 0x00, 0x00, 0x30, 0x00]); // movea.l #$3000, %a1
    c1.extend_from_slice(&[0x4E, 0x4F]); // trap #15
    c1.extend_from_slice(&[0x4E, 0xF9, 0x00, 0x00, 0x30, 0x00]); // jmp $3000
    ipl[0x08..0x08 + c1.len()].copy_from_slice(&c1);
    img[0x400..0x800].copy_from_slice(&ipl);

    // 3. Patch Partition Boot Sector (offset part_start_rec * 1024) to load HUMAN.SYS with D5=1
    let pboot_off = (part_start_rec as usize) * 1024;
    let fat_recs = img[pboot_off + 0x1D] as u32;
    let root_entries = u16::from_be_bytes(img[pboot_off + 0x18..pboot_off + 0x1A].try_into().unwrap()) as u32;
    let root_dir_recs = (root_entries * 32) / 1024;
    let human_start_lba512 = (part_start_rec + 1 + 2 * fat_recs + root_dir_recs) * 2;
    let mut c2 = Vec::new();
    c2.extend_from_slice(&[0x70, 0xF5]); // moveq #-11, %d0
    c2.extend_from_slice(&[0x72, 0x21]); // moveq #0x21, %d1 (_S_READ)
    c2.extend_from_slice(&[0x24, 0x3C]); // move.l #human_start_lba512, %d2
    c2.extend_from_slice(&human_start_lba512.to_be_bytes());
    c2.extend_from_slice(&[0x26, 0x3C, 0x00, 0x00, 0x00, 0x80]); // move.l #128, %d3 (128 x 512B = 64KB)
    c2.extend_from_slice(&[0x7A, 0x01]); // moveq #1, %d5 (512 bytes/sector)
    c2.extend_from_slice(&[0x22, 0x7C, 0x00, 0x00, 0x67, 0xC0]); // movea.l #$67C0, %a1
    c2.extend_from_slice(&[0x4E, 0x4F]); // trap #15
    c2.extend_from_slice(&[0x4E, 0xF9, 0x00, 0x00, 0x68, 0x00]); // jmp $6800
    img[pboot_off + 0x26..pboot_off + 0x26 + c2.len()].copy_from_slice(&c2);

    img
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--make-bluescsi") {
        let out_hda = PathBuf::from(args.get(2).map(String::as_str).unwrap_or("build/HD0_512.hda"));
        let human_path = PathBuf::from(args.get(3).map(String::as_str).unwrap_or("disks/HUMAN302.XDF"));
        let human = std::fs::read(&human_path).expect("read HUMAN302.XDF");
        let mut extra = Vec::new();
        for p in args.iter().skip(4) {
            let pb = PathBuf::from(p);
            let name = pb.file_name().unwrap().to_string_lossy().into_owned();
            let data = std::fs::read(&pb).unwrap_or_else(|e| panic!("read {p}: {e}"));
            eprintln!("[bluescsi] Adding {name} ({} bytes)", data.len());
            extra.push((name, data));
        }
        let img = make_bluescsi_hda(&human, extra, 16);
        std::fs::write(&out_hda, &img).expect("write BlueSCSI .hda");
        eprintln!(
            "[bluescsi] Wrote {} ({} MB, 512B/sector, X68SCSI1 + Human68k v3.02)",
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
