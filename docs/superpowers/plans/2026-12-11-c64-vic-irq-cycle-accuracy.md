# Cycle-Accurate CIA/VIC IRQ Timing Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make CIA timer and VIC raster IRQs visible to the CPU on the correct phi2 cycle so IK+ and similar raster-effect games keep their split handlers.

**Architecture:** Start with interrupt sampling order, not a full VIC rewrite: tick CIA timers before the CPU samples IRQ, and split VIC tick into a pre-CPU IRQ phase and a post-CPU render phase. If IK+ still tears after this, follow up with per-cycle VIC register latching for visible 8-pixel chunks. The existing line renderer stays in place for the first phase.

**Tech Stack:** Rust 2021, existing `c64-core` CPU/CIA/VIC, `cargo test --locked`, `c64-app` Cmd+D dumps.

**Spec:** `docs/superpowers/specs/2026-12-05-c64-emulator-design.md`; acceptance matrix `docs/superpowers/specs/2026-12-07-c64-m8-acceptance.md`; artifact frames in `/tmp/c64-debug-*`.

## Global Constraints

- PAL timing: 63 cycles per line, 312 lines per frame, 985248 Hz.
- `cargo test --locked` must pass; no new dependencies; `#![forbid(unsafe_code)]`.
- Normal gameplay timing must not depend on debug environment variables.
- Cmd+D dumps must stay available for verification.

## Review Focus

- CIA1 Timer A at latch 239 (~4.2 kHz) colliding with the line-65 raster IRQ.
- VIC raster IRQ flag visibility on the compare cycle.
- D011/D018 writes at cycles 53–60 taking effect on the next line.
- Sprite pointer/Y multiplexing across lines (not covered by phase 1).
- Border opening and mid-line register changes (known VIC limitation; phase 2).

---

### Task 1: Commit the debug instrumentation and record the baseline

**Files:**
- Modify: `README.md`, `crates/c64-app/src/window.rs`, `crates/c64-core/src/cia.rs`, `crates/c64-core/src/system.rs`, `crates/c64-core/src/vic/mod.rs`
- Test: existing `cargo test --locked`

**Interfaces:**
- Consumes: `Cmd+D` dump from `window.rs`; `System::irq_log()`, `Vic::write_log()`, `Vic::frame_count()`.
- Produces: a clean baseline commit for the timing work.

- [ ] **Step 1: Run the full suite**

```bash
cargo test --locked
```

Expected: all tests pass.

- [ ] **Step 2: Commit the debug tooling**

```bash
git add README.md crates/c64-app/src/window.rs crates/c64-core/src/cia.rs crates/c64-core/src/system.rs crates/c64-core/src/vic/mod.rs
git commit -m "feat(debug): add GUI frame dumps and CIA/VIC IRQ trace"
```

- [ ] **Step 3: Capture the IK+ artifact baseline**

Run the app, reproduce the artifact, press Cmd+D, and save the newest `/tmp/c64-debug-*` path in the task notes. Do not delete it; it is the before/after reference.

---

### Task 2: Verify the artifact in VICE before changing timing

**Files:** none (manual reference check).

**Interfaces:**
- Consumes: `games/IKPLUS.D64`.
- Produces: a go/no-go decision; if VICE shows the same artifacts, stop this plan and record that the crack/game itself produces them.

- [ ] **Step 1: Run VICE with the same image**

```bash
x64sc -sounddev dummy games/IKPLUS.D64
```

Load with `LOAD"*",8,1`, `RUN`, start a fight, and watch the play area during scrolling/round transitions.

- [ ] **Step 2: Record the result**

Create `docs/superpowers/plans/2026-12-11-ikplus-vice-reference.md` with either “VICE clean” or “VICE shows the same artifacts”, plus the VICE version and the scene/time.

- [ ] **Step 3: Stop or continue**

If VICE shows the same artifacts, stop and report: this is the game/crack, not the emulator. If VICE is clean, continue to Task 3.

---

### Task 3: Make CIA timer IRQs visible on the underflow cycle

**Files:**
- Modify: `crates/c64-core/src/system.rs`, `crates/c64-core/src/cpu.rs`
- Test: `crates/c64-core/tests/system.rs`

**Interfaces:**
- Consumes: `Cia::write`, `Cia::irq`, `System::tick`.
- Produces: `Cpu::irq_line() -> bool` and `System::cpu_irq_line() -> bool` for tests.

- [ ] **Step 1: Write the failing test**

Add to `crates/c64-core/tests/system.rs`:

```rust
#[test]
fn cia_timer_irq_is_visible_on_underflow_cycle() {
    let mut system = System::new(fake_roms());
    system.cia1_mut().write(0x04, 1); // Timer A low
    system.cia1_mut().write(0x05, 0); // Timer A high
    system.cia1_mut().write(0x0E, 0x11); // start + force load
    system.cia1_mut().write(0x0D, 0x81); // enable Timer A IRQ

    system.tick();

    assert!(system.cia1().irq(), "timer A flag must be set");
    assert!(system.cpu_irq_line(), "CPU must see the IRQ on the same tick");
}
```

- [ ] **Step 2: Run the test and watch it fail**

```bash
cargo test --locked -p c64-core --test system cia_timer_irq_is_visible_on_underflow_cycle -- --nocapture
```

Expected: FAIL because `Cia::tick` currently runs after `cpu.set_irq`.

- [ ] **Step 3: Add the getters and move CIA ticks**

In `crates/c64-core/src/cpu.rs`, add:

```rust
pub fn irq_line(&self) -> bool {
    self.irq_line
}
```

In `crates/c64-core/src/system.rs`, add:

```rust
pub fn cpu_irq_line(&self) -> bool {
    self.cpu.irq_line()
}
```

In `System::tick`, move `self.cia1.tick(); self.cia2.tick();` to the top, before computing `irq` / `cpu.set_irq`, and remove the later calls. Keep `self.sid.tick()` where it is.

- [ ] **Step 4: Run the test to verify it passes**

```bash
cargo test --locked -p c64-core --test system cia_timer_irq_is_visible_on_underflow_cycle -- --nocapture
```

Expected: PASS.

- [ ] **Step 5: Run the full suite**

```bash
cargo test --locked
```

Expected: all tests pass. If any disk/IRQ test changes, update only the expected cycle numbers, not the assertions.

- [ ] **Step 6: Commit**

```bash
git add crates/c64-core/src/cpu.rs crates/c64-core/src/system.rs crates/c64-core/tests/system.rs
git commit -m "fix(core): sample CIA IRQ on the underflow cycle"
```

---

### Task 4: Make the VIC raster IRQ visible on the compare cycle

**Files:**
- Modify: `crates/c64-core/src/vic/mod.rs`, `crates/c64-core/src/system.rs`
- Test: `crates/c64-core/tests/vic_timing.rs`

**Interfaces:**
- Consumes: `Vic::tick`, `Vic::irq`, `Cpu::irq_line`.
- Produces: `Vic::begin_cycle(&mut self)` which sets the raster IRQ flag before the CPU samples the line; `Vic::tick` keeps rendering/badline/timers.

- [ ] **Step 1: Write the failing test**

Add to `crates/c64-core/tests/vic_timing.rs`:

```rust
#[test]
fn raster_irq_is_visible_on_compare_cycle() {
    let mut system = System::new(fake_roms());
    system.vic_mut().write_register(0xD012, 10);
    system.vic_mut().write_register(0xD01A, 0x01);

    // 63 cycles per line: line 10 begins at tick 631.
    for _ in 0..631 {
        system.tick();
    }

    assert!(system.vic().irq(), "raster flag must be set on line 10");
    assert!(system.cpu_irq_line(), "CPU must see the raster IRQ same tick");
}
```

- [ ] **Step 2: Run the test and watch it fail**

```bash
cargo test --locked -p c64-core --test vic_timing raster_irq_is_visible_on_compare_cycle -- --nocapture
```

Expected: FAIL because `System::tick` samples `vic.irq()` before `vic.tick()`.

- [ ] **Step 3: Split the VIC cycle**

In `crates/c64-core/src/vic/mod.rs`, add:

```rust
pub fn begin_cycle(&mut self) {
    if self.cycle == 0 {
        let compare = ((self.raster_compare_high as u16) << 8) | self.regs[0x12] as u16;
        if self.raster == compare {
            self.regs[0x19] |= 0x01;
        }
    }
}
```

Remove the raster-compare flag block from `Vic::tick` (keep `fill_matrix` and `render_line` there).

In `System::tick`, call `self.vic.begin_cycle();` after the CIA ticks and before computing `irq` / `cpu.set_irq`.

- [ ] **Step 4: Run the test to verify it passes**

```bash
cargo test --locked -p c64-core --test vic_timing raster_irq_is_visible_on_compare_cycle -- --nocapture
```

Expected: PASS.

- [ ] **Step 5: Run the full suite and IK+**

```bash
cargo test --locked
```

Then run IK+, reproduce the fight, and press Cmd+D. If the text-garbage artifact is gone, commit and continue to Task 5. If not, stop and write a separate follow-up plan for per-cycle VIC register latching — do not expand this plan.

- [ ] **Step 6: Commit**

```bash
git add crates/c64-core/src/vic/mod.rs crates/c64-core/src/system.rs crates/c64-core/tests/vic_timing.rs
git commit -m "fix(vic): expose raster IRQ on the compare cycle"
```

---

### Task 5: IK+ acceptance and regression capture

**Files:** none (manual verification).

- [ ] **Step 1: Run the game**

```bash
cargo run --release -p c64-app -- --roms roms --disk games/IKPLUS.D64
```

- [ ] **Step 2: Verify**

Play several rounds and transitions; press Cmd+D during any suspect frame. Check that the play area never stays in text mode (no `D011=1B`/`D018=BA` for the whole bitmap area) and that the water/bottom area does not remain noisy for multiple frames.

- [ ] **Step 3: Record the result**

Append the Cmd+D paths and observations to the plan; if artifacts remain, open a follow-up plan for sprite DMA/border timing instead of expanding this plan.

## Result (2026-12-12)

- Phase 1 IRQ timing landed: CIA timer and VIC raster flags are now visible on the correct tick; full suite green (330 passed, 1 ignored).
- IK+ still shows the text-mode play-area artifact in fights; VICE 3.10 is clean on the same `IKPLUS.D64`.
- Latest artifact dump: `/tmp/c64-debug-1797018533771` (D012=$D0, D011=$1B, no line-65 split writes, only line-208/229 IRQ edges).
- Per this plan, do not expand phase 1. Next action: write a follow-up plan for cycle-level VIC register latching, badline/c-access timing, and sprite DMA.
