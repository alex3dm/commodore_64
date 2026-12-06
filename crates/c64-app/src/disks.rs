//! Набор дисков: рабочие копии, текущий слот и горячая замена.

use std::path::{Path, PathBuf};

use c64_core::d64::D64;
use c64_core::system::System;

use crate::{flush_disk, prepare_blank_disk, prepare_work_disk, same_file};

pub(crate) struct DiskSlot {
    source: Option<PathBuf>,
    work: PathBuf,
    image: D64,
}

impl DiskSlot {
    pub(crate) fn name(&self) -> String {
        self.source
            .as_deref()
            .or(Some(self.work.as_path()))
            .and_then(Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "пустой".into())
    }
}

pub(crate) struct DiskSet {
    slots: Vec<DiskSlot>,
    current: usize,
}

impl DiskSet {
    pub(crate) fn prepare(disks: &[PathBuf], saves: &[PathBuf]) -> Result<Self, String> {
        Self::prepare_in(disks, saves, Path::new("saves"))
    }

    pub(crate) fn prepare_in(
        disks: &[PathBuf],
        saves: &[PathBuf],
        saves_dir: &Path,
    ) -> Result<Self, String> {
        if disks.is_empty() && saves.is_empty() {
            return Ok(Self {
                slots: Vec::new(),
                current: 0,
            });
        }
        std::fs::create_dir_all(saves_dir).map_err(|error| {
            format!("не удалось создать {}: {error}", saves_dir.display())
        })?;

        if disks.is_empty() {
            let mut used: Vec<PathBuf> = Vec::new();
            let mut slots = Vec::new();
            for save in saves {
                ensure_parent(save)?;
                if used.iter().any(|other| same_file(other, save)) {
                    return Err("пути рабочих копий совпадают".into());
                }
                used.push(save.clone());
                let image = prepare_blank_disk(save)?;
                slots.push(DiskSlot {
                    source: None,
                    work: save.clone(),
                    image,
                });
            }
            return Ok(Self { slots, current: 0 });
        }

        if saves.len() > disks.len() {
            return Err("задано больше --save-disk, чем --disk".into());
        }

        let mut explicit: Vec<PathBuf> = Vec::new();
        for save in saves {
            ensure_parent(save)?;
            if disks.iter().any(|source| same_file(source, save)) {
                return Err("рабочая копия совпадает с исходным образом".into());
            }
            if explicit.iter().any(|other| same_file(other, save)) {
                return Err("пути рабочих копий совпадают".into());
            }
            explicit.push(save.clone());
        }

        let mut used: Vec<PathBuf> = disks.to_vec();
        used.extend(explicit);
        let mut slots = Vec::new();
        for (index, source) in disks.iter().enumerate() {
            let work = if let Some(save) = saves.get(index) {
                save.clone()
            } else {
                derived_path(source, saves_dir, &used)
            };
            let (work, image) = prepare_work_disk(source, Some(&work))?;
            used.push(work.clone());
            slots.push(DiskSlot {
                source: Some(source.clone()),
                work,
                image,
            });
        }
        Ok(Self { slots, current: 0 })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub(crate) fn len(&self) -> usize {
        self.slots.len()
    }

    pub(crate) fn current(&self) -> usize {
        self.current
    }

    pub(crate) fn attach(&self, system: &mut System) -> Result<(), String> {
        let Some(slot) = self.slots.first() else {
            return Ok(());
        };
        system.attach_drive(slot.image.clone())
    }

    pub(crate) fn flush_current(&mut self, system: &mut System) -> Result<(), String> {
        let Some(slot) = self.slots.get_mut(self.current) else {
            return Ok(());
        };
        flush_disk(system, &slot.work)?;
        if let Some(image) = system.drive().and_then(|drive| drive.image()) {
            slot.image = image.clone();
        }
        Ok(())
    }

    /// Транзакционная смена: current меняется только после успешной вставки.
    pub(crate) fn swap_next(&mut self, system: &mut System) -> Result<Option<usize>, String> {
        if self.slots.len() < 2 {
            return Ok(None);
        }
        self.flush_current(system)?;
        let next = (self.current + 1) % self.slots.len();
        system.insert_disk(self.slots[next].image.clone())?;
        self.current = next;
        Ok(Some(next))
    }

    pub(crate) fn title(&self) -> String {
        if self.slots.is_empty() {
            return "Commodore 64".into();
        }
        format!(
            "Commodore 64 — диск {}/{}: {}",
            self.current + 1,
            self.slots.len(),
            self.slots[self.current].name()
        )
    }
}

fn ensure_parent(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("не удалось создать {}: {error}", parent.display()))?;
    }
    Ok(())
}

fn derived_path(source: &Path, saves_dir: &Path, used: &[PathBuf]) -> PathBuf {
    let stem = source
        .file_stem()
        .map_or_else(|| "disk".into(), |stem| stem.to_string_lossy());
    let mut suffix = 1;
    loop {
        let name = if suffix == 1 {
            format!("{stem}.d64")
        } else {
            format!("{stem}-{suffix}.d64")
        };
        let candidate = saves_dir.join(name);
        if !used.iter().any(|other| same_file(other, &candidate))
            && !same_file(source, &candidate)
        {
            return candidate;
        }
        suffix += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use c64_core::d64::D64;
    use c64_core::roms::Roms;
    use c64_core::system::System;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "c64_disks_{name}_{}_{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn disk(path: &Path, label: &[u8; 16], id1: u8, id2: u8) {
        D64::blank(label, id1, id2).write_file(path).unwrap();
    }

    fn two_disks(dir: &Path) -> (PathBuf, PathBuf) {
        let a = dir.join("a.d64");
        let b = dir.join("b.d64");
        disk(&a, b"A               ", b'A', b'B');
        disk(&b, b"B               ", b'C', b'D');
        (a, b)
    }

    fn system(dos: bool) -> System {
        let roms = Roms {
            kernal: Box::new([0; 8192]),
            basic: Box::new([0; 8192]),
            chargen: Box::new([0; 4096]),
            dos1541: dos.then(|| Box::new([0; 16384])),
        };
        System::new(roms)
    }

    fn image_name(system: &System) -> String {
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
    fn explicit_saves_are_paired() {
        let dir = temp_dir("paired");
        let (a, b) = two_disks(&dir);
        let wa = dir.join("wa.d64");
        let wb = dir.join("wb.d64");

        let set = DiskSet::prepare_in(&[a, b], &[wa.clone(), wb.clone()], &dir.join("saves"))
            .unwrap();
        assert_eq!(set.len(), 2);
        assert_eq!(set.current, 0);
        assert_eq!(set.slots[0].work, wa);
        assert_eq!(set.slots[1].work, wb);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn explicit_save_aliasing_any_source_is_rejected() {
        let dir = temp_dir("alias_source");
        let (a, b) = two_disks(&dir);

        let result = DiskSet::prepare_in(&[a, b.clone()], &[b], &dir.join("saves"));
        assert!(result.is_err(), "save, совпадающий с чужим источником, запрещён");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn duplicate_explicit_saves_are_rejected() {
        let dir = temp_dir("alias_save");
        let (a, b) = two_disks(&dir);
        let work = dir.join("work.d64");

        let result =
            DiskSet::prepare_in(&[a, b], &[work.clone(), work], &dir.join("saves"));
        assert!(result.is_err(), "два слота не могут писать в один файл");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn derived_names_are_unique() {
        let dir = temp_dir("derived");
        let dir_a = dir.join("dir_a");
        let dir_b = dir.join("dir_b");
        std::fs::create_dir_all(&dir_a).unwrap();
        std::fs::create_dir_all(&dir_b).unwrap();
        let a = dir_a.join("a.d64");
        let b = dir_b.join("a.d64");
        disk(&a, b"A               ", b'A', b'B');
        disk(&b, b"B               ", b'C', b'D');
        let saves = dir.join("saves");

        let set = DiskSet::prepare_in(&[a, b], &[], &saves).unwrap();
        assert_eq!(set.slots[0].work, saves.join("a.d64"));
        assert_eq!(set.slots[1].work, saves.join("a-2.d64"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn blank_disk_without_sources() {
        let dir = temp_dir("blank");
        let blank = dir.join("blank.d64");

        let set = DiskSet::prepare_in(&[], &[blank.clone()], &dir.join("saves")).unwrap();
        assert_eq!(set.len(), 1);
        assert!(set.slots[0].image.directory().is_empty());
        assert_eq!(set.slots[0].name(), "blank.d64");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn title_uses_file_name() {
        let dir = temp_dir("title");
        let (a, b) = two_disks(&dir);
        let wa = dir.join("wa.d64");
        let wb = dir.join("wb.d64");
        let mut set =
            DiskSet::prepare_in(&[a, b], &[wa, wb], &dir.join("saves")).unwrap();
        assert!(set.title().contains("1/2: a.d64"));

        let mut system = system(true);
        set.attach(&mut system).unwrap();
        assert_eq!(set.swap_next(&mut system).unwrap(), Some(1));
        assert!(set.title().contains("2/2: b.d64"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn swap_insert_failure_keeps_current() {
        let dir = temp_dir("swap_fail");
        let (a, b) = two_disks(&dir);
        let wa = dir.join("wa.d64");
        let wb = dir.join("wb.d64");
        let mut set =
            DiskSet::prepare_in(&[a, b], &[wa, wb], &dir.join("saves")).unwrap();
        let mut system = system(false);

        assert!(set.swap_next(&mut system).is_err());
        assert_eq!(set.current, 0, "неудачный swap не двигает текущий слот");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn swap_success_cycles_and_flushes() {
        let dir = temp_dir("swap_ok");
        let (a, b) = two_disks(&dir);
        let wa = dir.join("wa.d64");
        let wb = dir.join("wb.d64");
        let mut set =
            DiskSet::prepare_in(&[a, b], &[wa.clone(), wb.clone()], &dir.join("saves"))
                .unwrap();
        let mut system = system(true);
        set.attach(&mut system).unwrap();

        assert_eq!(set.swap_next(&mut system).unwrap(), Some(1));
        assert_eq!(image_name(&system), "B");
        assert!(wa.exists(), "покинутый диск должен быть сохранён");

        assert_eq!(set.swap_next(&mut system).unwrap(), Some(0));
        assert_eq!(image_name(&system), "A");
        assert!(wb.exists(), "покинутый диск должен быть сохранён");
        std::fs::remove_dir_all(&dir).ok();
    }
}
