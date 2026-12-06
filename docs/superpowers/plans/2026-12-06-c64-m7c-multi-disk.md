# M7c: multi-disk и hot-swap — план реализации

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Научить эмулятор держать несколько D64-образов, переключать их по F11 с сохранением рабочей копии и состояния 1541, не изменяя исходники.

**Architecture:** `c64-app` получает `DiskSet` — слоты «источник + рабочая копия + D64». `--disk`/`--save-disk` можно повторять; пути валидируются, производные имена разводятся. F11 вызывает транзакционный `swap_next`: flush текущей копии, замена носителя в существующем `Drive` через `System::insert_disk`. `Drive::insert` сохраняет головку/фазу/мотор, поэтому DOS не теряет текущую дорожку.

**Tech Stack:** Rust, workspace `c64-core` + `c64-app`, winit/softbuffer, существующие `D64`, `Drive`, `System`, `prepare_work_disk`, `flush_disk`.

**Spec:** `docs/superpowers/specs/2026-12-06-c64-m7c-multi-disk-design.md`

## Global Constraints

- `c64-core` без внешних зависимостей, `#![forbid(unsafe_code)]`.
- Комментарии и документация по-русски, идентификаторы по-английски.
- Один дисковод device 8; второй дисковод — не-цель.
- Исходные D64 только для чтения; запись — в рабочие копии; атомарная запись M7b.
- `--save-disk` без `--disk` создаёт/переиспользует пустой диск.
- F11 — hot-swap; F9/F10/F12 не переиспользовать.
- `cargo test --locked` должен оставаться зелёным; `disk_load`/`disk_write` не ломать.
- Работа идёт в отдельном worktree; merge — после финального ревью.

## Review Focus

1. **Путь рабочей копии совпадает с источником или другим слотом.** Ожидание: ошибка до создания файлов; исходник и чужая копия не перезаписываются. Тест — Task 2.
2. **Ошибка flush/insert во время F11.** Ожидание: текущий диск и заголовок не меняются, окно продолжает работать. Тест — Task 2/3.
3. **Смена диска сбрасывает головку/фазу/DOS.** Ожидание: после вставки другого образа головка и фаза те же. Тест — Task 1/2.
4. **Одинаковые stem у двух источников.** Ожидание: `saves/a.d64` и `saves/a-2.d64`, а не один общий файл. Тест — Task 2.
5. **F11 во время записи сектора / перехват F11 macOS.** Ожидание: незавершённая запись сбрасывается, игра меняет диск между операциями; в README — предупреждение. Тест на сброс write-состояния — Task 1; перехват — ручная проверка.

---

### Task 1: Ядро — замена носителя без сброса дисковода

**Files:**
- Modify: `crates/c64-core/src/drive.rs`
- Modify: `crates/c64-core/src/system.rs`
- Create: `crates/c64-core/tests/disk_swap.rs`

**Interfaces:**
- Consumes: `D64::blank`, `Drive::insert`, `Drive::write`, `Drive::tick`, `Drive::head_track`, `Drive::image`, `System::attach_drive`.
- Produces: `Drive::insert(disk: D64)` сохраняет `half_track`, `phase`, `motor`; `System::insert_disk(disk: D64) -> Result<(), String>`.

- [ ] **Step 1: Написать падающий unit-тест на сохранение головки**

В `crates/c64-core/src/drive.rs`, в `mod tests`:

```rust
#[test]
fn insert_preserves_head_position() {
    let mut drive = drive_with_disk();
    drive.write(0x1C02, 0x03); // PB0/PB1 — выходы
    drive.write(0x1C00, 0x03); // фаза 3
    drive.tick();
    assert_eq!(drive.head_track(), 19);

    drive.insert(D64::from_bytes(&vec![0u8; 174_848]).unwrap());
    assert_eq!(drive.head_track(), 19, "смена диска не двигает головку");
}
```

- [ ] **Step 2: Запустить и убедиться, что падает**

Run: `cargo test -p c64-core --lib drive::tests::insert_preserves_head_position`
Expected: FAIL — `insert` сбрасывает `half_track` на 36 (дорожка 18).

- [ ] **Step 3: Исправить `Drive::insert`**

В `insert` убрать `self.half_track = 36;`. Оставить сброс состояния носителя/записи (`dirty`, `write_latch`, `write_byte`, `write_bits`, `write_active`, `bit_position`, `bit_accumulator`, `sync`, `so_pending`). Добавить комментарий: головка/фаза/мотор принадлежат дисководу, а не носителю.

- [ ] **Step 4: Добавить тест на сброс незавершённой записи**

```rust
#[test]
fn insert_discards_in_flight_write() {
    let mut drive = drive_with_disk();
    drive.via2.write(0x0C, 0xC0);
    drive.via2.write(0x03, 0xFF);
    drive.via2.write(0x02, 0x04);
    drive.via2.write(0x00, 0x04);
    drive.tick();
    drive.write(0x1C01, 0xAA);
    assert!(drive.write_latch.is_some());

    drive.insert(D64::from_bytes(&vec![0u8; 174_848]).unwrap());
    assert!(drive.write_latch.is_none());
    assert!(!drive.write_active);
    assert!(drive.dirty.iter().all(|dirty| !dirty));
}
```

Run: `cargo test -p c64-core --lib drive::tests::insert_preserves_head_position drive::tests::insert_discards_in_flight_write` (или по одному).
Expected: PASS после Step 3.

- [ ] **Step 5: Добавить `System::insert_disk`**

В `crates/c64-core/src/system.rs`:

```rust
/// Заменяет носитель в подключённом дисководе, не сбрасывая его CPU/RAM/головку.
pub fn insert_disk(&mut self, disk: D64) -> Result<(), String> {
    let Some(drive) = self.drive.as_mut() else {
        return Err("дисковод не подключён".into());
    };
    drive.insert(disk);
    Ok(())
}
```

- [ ] **Step 6: Написать интеграционный тест смены диска**

Создать `crates/c64-core/tests/disk_swap.rs`:

```rust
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
```

- [ ] **Step 7: Запустить тесты**

Run: `cargo test -p c64-core --lib drive::tests`
Run: `cargo test -p c64-core --test disk_swap`
Expected: PASS.

- [ ] **Step 8: Коммит**

```bash
git add crates/c64-core/src/drive.rs crates/c64-core/src/system.rs crates/c64-core/tests/disk_swap.rs
git commit -m "feat(1541): swap disk without resetting drive"
```

---

### Task 2: `DiskSet` — слоты, рабочие копии, транзакционный swap

**Files:**
- Create: `crates/c64-app/src/disks.rs`
- Modify: `crates/c64-app/src/main.rs` (`mod disks;`, `same_file` → `pub(crate)`)
- Test: `crates/c64-app/src/disks.rs` (`#[cfg(test)]`)

**Interfaces:**
- Consumes: `prepare_work_disk`, `prepare_blank_disk`, `flush_disk`, `same_file`, `D64`, `System::attach_drive`, `System::insert_disk`.
- Produces:
  - `DiskSet::prepare(disks: &[PathBuf], saves: &[PathBuf]) -> Result<Self, String>`
  - `DiskSet::prepare_in(disks, saves, saves_dir: &Path) -> Result<Self, String>` (тестовый шов; `prepare` делегирует с `Path::new("saves")`)
  - `DiskSet::is_empty`, `len`, `current`
  - `DiskSet::attach(&self, system: &mut System) -> Result<(), String>`
  - `DiskSet::flush_current(&mut self, system: &mut System) -> Result<(), String>`
  - `DiskSet::swap_next(&mut self, system: &mut System) -> Result<Option<usize>, String>`
  - `DiskSet::title(&self) -> String`
  - `DiskSlot::name(&self) -> String`

- [ ] **Step 1: Написать падающие тесты `DiskSet`**

В `disks.rs` тесты:
- `explicit_saves_are_paired`: два источника во временном каталоге, два явных save-пути; `prepare_in`; `len==2`, `slot.work` совпадают.
- `explicit_save_aliasing_any_source_is_rejected`: источники a/b, save = b → `Err`.
- `duplicate_explicit_saves_are_rejected`: save = [w, w] → `Err`.
- `derived_names_are_unique`: источники `dir_a/a.d64`, `dir_b/a.d64`, saves пуст; `prepare_in` с temp `saves_dir`; работы `saves_dir/a.d64`, `saves_dir/a-2.d64`.
- `blank_disk_without_sources`: `prepare_in(&[], &[blank], &temp)`; один слот, каталог пуст, `name()` — имя файла.
- `title_uses_file_name`: два источника `a.d64`, `b.d64`; `title()` содержит `1/2: a.d64`; после успешного `swap_next` — `2/2: b.d64`.
- `swap_insert_failure_keeps_current`: `System` с dummy `Roms` без дисковода; два слота; `swap_next` → `Err`, `current == 0`.
- `swap_success_cycles_and_flushes`: `System` с dummy `Roms` + `dos1541: Some(Box::new([0; 16384]))`; `DiskSet::attach`; `swap_next` → Ok(Some(1)), имя диска B; `swap_next` → Ok(Some(0)), имя A; рабочие файлы существуют.

Dummy `System` поднимается так (поля `Roms` публичные):

```rust
fn system(dos: bool) -> System {
    let roms = Roms {
        kernal: Box::new([0; 8192]),
        basic: Box::new([0; 8192]),
        chargen: Box::new([0; 4096]),
        dos1541: dos.then(|| Box::new([0; 16384])),
    };
    System::new(roms)
}
```

Run: `cargo test -p c64-app disks::tests`
Expected: FAIL (типов/методов нет).

- [ ] **Step 2: Реализовать `DiskSlot`/`DiskSet::prepare`**

```rust
pub struct DiskSlot {
    source: Option<PathBuf>,
    work: PathBuf,
    image: D64,
}

pub struct DiskSet {
    slots: Vec<DiskSlot>,
    current: usize,
}
```

`prepare_in`:
0. Создать `saves_dir` (`create_dir_all`), чтобы `same_file` мог канонизировать несуществующие производные пути.
1. Если `disks.is_empty()`: создать родителей `saves`, проверить дубликаты (`same_file`); для каждого `prepare_blank_disk`; слоты `source=None`.
2. Если `saves.len() > disks.len()` — ошибка.
3. Для всех явных save-путей: создать родителя, проверить `same_file` с каждым источником и с предыдущими явными путями; ошибка.
4. Для каждого диска:
   - явный save, иначе производный `saves_dir/<stem>.d64`;
   - производный путь, совпавший с источником/явным/уже выбранным, получает `-2`, `-3`, ...;
   - `prepare_work_disk(source, Some(&work))`.
5. `slots`/`current=0`.

`DiskSlot::name`: `source.file_name()` или `work.file_name()` или `"пустой"`.
`title`: пусто → `"Commodore 64"`; иначе `format!("Commodore 64 — диск {}/{}: {}", current+1, len, name)`.

- [ ] **Step 3: Реализовать `attach`, `flush_current`, `swap_next`**

```rust
pub fn attach(&self, system: &mut System) -> Result<(), String> {
    let Some(slot) = self.slots.first() else { return Ok(()); };
    system.attach_drive(slot.image.clone())
}

pub fn flush_current(&mut self, system: &mut System) -> Result<(), String> {
    let Some(slot) = self.slots.get_mut(self.current) else { return Ok(()); };
    crate::flush_disk(system, &slot.work)?;
    if let Some(image) = system.drive().and_then(|drive| drive.image()) {
        slot.image = image.clone();
    }
    Ok(())
}

pub fn swap_next(&mut self, system: &mut System) -> Result<Option<usize>, String> {
    if self.slots.len() < 2 { return Ok(None); }
    self.flush_current(system)?;
    let next = (self.current + 1) % self.slots.len();
    system.insert_disk(self.slots[next].image.clone())?;
    self.current = next;
    Ok(Some(next))
}
```

- [ ] **Step 4: Сделать `same_file` доступным**

В `main.rs`: `fn same_file` → `pub(crate) fn same_file`.
Добавить `mod disks;`.

- [ ] **Step 5: Запустить тесты**

Run: `cargo test -p c64-app disks::tests`
Expected: PASS.

- [ ] **Step 6: Коммит**

```bash
git add crates/c64-app/src/disks.rs crates/c64-app/src/main.rs
git commit -m "feat(app): add multi-disk DiskSet"
```

---

### Task 3: CLI, main, окно, headless и README

**Files:**
- Modify: `crates/c64-app/src/cli.rs`
- Modify: `crates/c64-app/src/main.rs`
- Modify: `crates/c64-app/src/window.rs`
- Modify: `crates/c64-app/src/headless.rs` (+ тесты)
- Modify: `README.md`

**Interfaces:**
- Consumes: `DiskSet`.
- Produces: `CliConfig { disks: Vec<PathBuf>, save_disks: Vec<PathBuf>, ... }`; `run_window(config, system, disks)`; `run_headless(config, system, disks)`; F11.

- [ ] **Step 1: Обновить CLI и тесты**

`CliConfig`: `disks: Vec<PathBuf>`, `save_disks: Vec<PathBuf>`.
`parse_args`: `--disk`/`--save-disk` push; `CliError::TooManySaveDisks`, Display `"задано больше --save-disk, чем --disk"`; после разбора:
```rust
if !config.disks.is_empty() && config.save_disks.len() > config.disks.len() {
    return Err(CliError::TooManySaveDisks);
}
```
Тесты: defaults пустые; один/два диска; один/два save; `too_many_save_disks_is_an_error`; старые тесты обновлены на Vec.
Usage в main: `[--disk FILE]... [--save-disk FILE]...`.

Run (после Steps 2–4, когда binary снова компилируется): `cargo test -p c64-app cli::tests`
Expected: PASS. До завершения Steps 2–4 main/window могут не компилироваться — это одна интеграционная задача, финальная проверка в Step 6.

- [ ] **Step 2: main — подготовить и вставить `DiskSet`**

```rust
let mut disks = match disks::DiskSet::prepare(&config.disks, &config.save_disks) {
    Ok(disks) => disks,
    Err(error) => { eprintln!("диск: {error}"); return ExitCode::from(2); }
};
if !disks.is_empty() {
    if let Err(error) = disks.attach(&mut system) {
        eprintln!("диск: {error}");
        return ExitCode::from(2);
    }
}
```
Удалить старый блок `config.disk`/`prepare_work_disk` и `config.save_disk = Some(work_path)`.
Monitor: после `monitor::run`, если `result.is_ok()`, `disks.flush_current(&mut system)`.
Headless/window: передать `disks`.

- [ ] **Step 3: window — F11, заголовок, finish**

`run_window(config, system, disks)`; `App { disks, ... }`.
F11 до F12:
```rust
if code == KeyCode::F11 {
    if event.state == ElementState::Pressed && !event.repeat {
        match self.disks.swap_next(&mut self.system) {
            Ok(Some(_)) => {
                let title = self.disks.title();
                if let Some(window) = &self.window { window.set_title(&title); }
                println!("{title}");
            }
            Ok(None) => println!("подключён один диск"),
            Err(error) => eprintln!("диск: {error}"),
        }
    }
    return;
}
```
`resumed`: `with_title(self.disks.title())`.
`finish`: `self.disks.flush_current(&mut self.system)`; ошибка → `fail`.

- [ ] **Step 4: headless — signature и flush**

`run_headless(config, mut system, mut disks)`; в конце:
```rust
disks.flush_current(&mut system).map_err(io::Error::other)?;
```
Удалить `config.save_disk`. Тесты headless: передать `DiskSet::prepare(&[], &[]).unwrap()`; в `CliConfig` тестовых конфигурациях `disks: vec![]`, `save_disks: vec![]`.

- [ ] **Step 5: README**

Добавить: повторяемые `--disk`/`--save-disk`, F11, пары по индексу, производные `saves/<stem>.d64` с `-2`/`-3`, явные конфликты — ошибка, `--save-disk` без `--disk` — пустой диск, не менять во время `SAVING`, F11 может перехватываться macOS.
Пример:
```bash
cargo run -p c64-app -- --roms roms \
  --disk maniac1.d64 --disk maniac2.d64 \
  --save-disk saves/maniac1.d64 --save-disk saves/maniac2.d64
```

- [ ] **Step 6: Запустить app-тесты и полный suite**

Run: `cargo test -p c64-app`
Run: `cargo test --locked`
Expected: PASS (включая `disk_load`, `disk_write`, `disk_swap`).

- [ ] **Step 7: Коммит**

```bash
git add crates/c64-app/src/cli.rs crates/c64-app/src/main.rs crates/c64-app/src/window.rs crates/c64-app/src/headless.rs README.md
git commit -m "feat(app): wire multi-disk and document hot-swap"
```

---

### Task 4: Приёмка, ручная проверка и финальное ревью

**Files:**
- Modify: `.superpowers/sdd/2026-12-06-c64-m7c-multi-disk/progress.md` (ledger)
- Modify: `docs/superpowers/specs/2026-12-06-c64-m7c-multi-disk-design.md` (если появятся уточнения)

- [ ] **Step 1: Полный suite**

Run: `cargo test --locked`
Expected: PASS; `disk_load`, `disk_write`, `disk_swap` зелёные.

- [ ] **Step 2: Ручная проверка двух дисков**

Создать два пустых диска, запустить окно с двумя `--disk`, нажать F11:
- заголовок/терминал показывают `диск 2/2`;
- повторный F11 возвращает 1/2;
- исходники не изменились (`shasum` до/после);
- рабочая копия, покинутая через F11, содержит изменения.

- [ ] **Step 3: Финальное независимое ревью**

Dispatch a fresh reviewer with the branch range and the design/plan. Fix Critical/Important; rerun `cargo test --locked`; commit.

- [ ] **Step 4: Merge в main и удаление worktree**

```bash
git -C "/Users/alexeymatveev/commodore 64" merge --ff-only <head>
git -C "/Users/alexeymatveev/commodore 64" worktree remove <worktree>
```

- [ ] **Step 5: Ledger**

Записать в `.superpowers/sdd/2026-12-06-c64-m7c-multi-disk/progress.md`: задачи, коммиты, результаты тестов, решения ревью.
