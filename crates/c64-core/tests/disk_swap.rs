use c64_core::d64::D64;
use c64_core::roms::Roms;
use c64_core::system::System;

fn load_roms() -> Roms {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../roms");
    Roms::load_from_dir(&dir).expect("disk_swap требует ROM в roms/")
}

fn name(system: &System) -> String {
    let bam = system
        .drive()
        .unwrap()
        .image()
        .unwrap()
        .sector(18, 0)
        .unwrap();
    let bytes = &bam[0x90..0xA0];
    let end = bytes
        .iter()
        .rposition(|&b| b != 0xA0 && b != b' ')
        .map_or(0, |i| i + 1);
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

#[test]
fn swap_changes_image_and_keeps_head() {
    let mut system = System::new(load_roms());
    system
        .attach_drive(D64::blank(b"DISK A          ", b'A', b'B'))
        .unwrap();
    {
        let drive = system.drive_mut().unwrap();
        drive.write(0x1C02, 0x03);
        drive.write(0x1C00, 0x03);
        drive.tick();
        assert_eq!(drive.head_track(), 19);
    }

    system
        .insert_disk(D64::blank(b"DISK B          ", b'C', b'D'))
        .unwrap();
    assert_eq!(system.drive().unwrap().head_track(), 19);
    assert_eq!(name(&system), "DISK B");

    system
        .insert_disk(D64::blank(b"DISK A          ", b'A', b'B'))
        .unwrap();
    assert_eq!(name(&system), "DISK A");
    assert_eq!(system.drive().unwrap().head_track(), 19);
}

#[test]
fn insert_without_drive_errors() {
    let mut system = System::new(load_roms());
    assert!(system
        .insert_disk(D64::blank(b"NO DRIVE        ", b'A', b'B'))
        .is_err());
}
