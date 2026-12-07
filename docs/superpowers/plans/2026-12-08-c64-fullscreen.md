# Fullscreen Mode Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add borderless fullscreen with Cmd+Enter, Esc-to-windowed, `--fullscreen`, and aspect-preserving nearest-neighbor letterbox scaling.

**Architecture:** Keep the emulator and framebuffer untouched. Add a CLI flag, a pure software scaler that fits `384×272` into any surface with black bars, and a thin winit layer that toggles `Fullscreen::Borderless(None)`. Windowed `--scale` behavior stays unchanged.

**Tech Stack:** Rust, `winit 0.30.13`, `softbuffer 0.4.8`, existing `c64-core::Framebuffer`.

**Spec:** `docs/superpowers/specs/2026-12-08-c64-fullscreen-design.md`

## Global Constraints

- Do not add dependencies; winit and softbuffer already suffice.
- `c64-app` stays `#![forbid(unsafe_code)]`; comments/docs in Russian, identifiers in English.
- Fullscreen is borderless (`Fullscreen::Borderless(None)`), never exclusive.
- Scaling preserves the 384:272 aspect ratio and never distorts or crops.
- Cmd+Enter toggles fullscreen; Esc exits fullscreen before it closes the window.
- `--fullscreen` with `--headless` or `--monitor` is a CLI error, not a silent no-op.
- `cargo test --locked` must pass.

## Review Focus

- A 16:9 or 16:10 display: image is letterboxed/pillarboxed, never stretched or cropped.
- Tiny/zero surfaces (1×1, 0 height, resize races): no panic, no division by zero.
- Exact 1:1 and 2× surfaces: no off-by-one black rows, corners map to the framebuffer corners.
- Fullscreen hotkeys: Cmd+Enter toggles; Esc leaves fullscreen and only a second Esc closes; Enter alone still reaches the C64; no stuck keys.
- `--fullscreen` with `--headless`/`--monitor`: CLI error; startup fullscreen and return to the previous window size work.

---

### Task 1: CLI `--fullscreen`

**Files:**
- Modify: `crates/c64-app/src/cli.rs`
- Modify: `crates/c64-app/src/main.rs:28` (usage string)
- Test: `crates/c64-app/src/cli.rs` (unit tests)

**Interfaces:**
- Produces: `CliConfig.fullscreen: bool`, `CliError::FullscreenNeedsWindow`.
- Consumes: existing `parse_args`.

- [ ] **Step 1: Write failing tests**

In `cli.rs` tests add `assert!(!cfg.fullscreen);` to `defaults_are_window_mode_250_frames_scale_two`, plus:

```rust
#[test]
fn fullscreen_is_parsed() {
    let cfg = parse_args([String::from("--fullscreen")]).unwrap();
    assert!(cfg.fullscreen);
}

#[test]
fn fullscreen_with_headless_is_an_error() {
    let args = ["--fullscreen", "--headless"].map(String::from);
    assert_eq!(
        parse_args(args).unwrap_err(),
        CliError::FullscreenNeedsWindow
    );
}

#[test]
fn fullscreen_with_monitor_is_an_error() {
    let args = ["--fullscreen", "--monitor"].map(String::from);
    assert_eq!(
        parse_args(args).unwrap_err(),
        CliError::FullscreenNeedsWindow
    );
}
```

- [ ] **Step 2: Run tests and verify they fail**

Run: `cargo test -p c64-app cli -- --nocapture`
Expected: compile error (`fullscreen` field / variant missing).

- [ ] **Step 3: Implement**

- Add `pub fullscreen: bool` to `CliConfig`; default `false`.
- Add `CliError::FullscreenNeedsWindow`; display: `"полноэкранный режим недоступен с --headless или --monitor"`.
- Parse arm: `"--fullscreen" => config.fullscreen = true,`.
- After the `monitor && headless` check:

```rust
if config.fullscreen && (config.headless || config.monitor) {
    return Err(CliError::FullscreenNeedsWindow);
}
```

- In `main.rs` usage string add `[--fullscreen]` near `[--scale N]`.

- [ ] **Step 4: Run tests and verify they pass**

Run: `cargo test -p c64-app cli`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/c64-app/src/cli.rs crates/c64-app/src/main.rs
git commit -m "feat(app): add --fullscreen CLI flag"
```

---

### Task 2: Aspect-preserving scaler and presentation

**Files:**
- Modify: `crates/c64-app/src/window.rs`
- Test: `crates/c64-app/src/window.rs` (new `#[cfg(test)] mod tests`)

**Interfaces:**
- Produces: `fn render_scaled(fb: &Framebuffer, width: usize, height: usize) -> Vec<u32>` (private).
- Consumes: `Framebuffer::get`, `present_frame`.

- [ ] **Step 1: Write failing tests**

Add at the bottom of `window.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn solid_fb(color: u32) -> Framebuffer {
        let mut fb = Framebuffer::new();
        for y in 0..fb.height() {
            for x in 0..fb.width() {
                fb.set(x, y, color);
            }
        }
        fb
    }

    #[test]
    fn render_scaled_letterboxes_wide_surface() {
        let fb = solid_fb(0x0011_2233);
        let out = render_scaled(&fb, 800, 600);
        assert_eq!(out.len(), 800 * 600);
        assert_eq!(out[16 * 800 + 400], 0, "верхнее поле");
        assert_eq!(out[17 * 800 + 400], 0x0011_2233, "первая строка кадра");
        assert_eq!(out[583 * 800 + 400], 0, "нижнее поле");
    }

    #[test]
    fn render_scaled_exact_double_uses_corners() {
        let mut fb = Framebuffer::new();
        fb.set(0, 0, 0x0001_0203);
        fb.set(fb.width() - 1, 0, 0x0004_0506);
        fb.set(0, fb.height() - 1, 0x0007_0809);
        fb.set(fb.width() - 1, fb.height() - 1, 0x000A_0B0C);
        let out = render_scaled(&fb, 768, 544);
        assert_eq!(out[0], 0x0001_0203);
        assert_eq!(out[1], 0x0001_0203);
        assert_eq!(out[767], 0x0004_0506);
        assert_eq!(out[543 * 768], 0x0007_0809);
        assert_eq!(out[543 * 768 + 767], 0x000A_0B0C);
    }

    #[test]
    fn render_scaled_pillarboxes_wide_surface() {
        let fb = solid_fb(0x00AA_BBCC);
        let out = render_scaled(&fb, 1000, 400);
        assert_eq!(out[200 * 1000 + 217], 0, "левое поле");
        assert_eq!(out[200 * 1000 + 218], 0x00AA_BBCC, "первый столбец кадра");
    }

    #[test]
    fn render_scaled_handles_tiny_surfaces() {
        let fb = solid_fb(0x00FF_FFFF);
        assert!(render_scaled(&fb, 0, 0).is_empty());
        assert_eq!(render_scaled(&fb, 1, 1).len(), 1);
    }
}
```

Expected geometry for the wide case: scale `min(800/384, 600/272)`, destination `800×566`, top/bottom bars `17` physical rows. For the wide-surface case: scale `min(1000/384, 400/272)`, destination `564×400`, left/right bars `218` columns.

- [ ] **Step 2: Run tests and verify they fail**

Run: `cargo test -p c64-app render_scaled`
Expected: compile error (`render_scaled` missing).

- [ ] **Step 3: Implement `render_scaled`**

Add to `window.rs`:

```rust
fn render_scaled(fb: &Framebuffer, width: usize, height: usize) -> Vec<u32> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let scale = (width as f64 / fb.width() as f64)
        .min(height as f64 / fb.height() as f64);
    let dst_w = ((fb.width() as f64 * scale) as usize).clamp(1, width);
    let dst_h = ((fb.height() as f64 * scale) as usize).clamp(1, height);
    let x_off = (width - dst_w) / 2;
    let y_off = (height - dst_h) / 2;
    let mut out = vec![0; width * height];
    for dy in 0..dst_h {
        let sy = dy * fb.height() / dst_h;
        for dx in 0..dst_w {
            let sx = dx * fb.width() / dst_w;
            out[(y_off + dy) * width + x_off + dx] = fb.get(sx, sy);
        }
    }
    out
}
```

- [ ] **Step 4: Use it in `present_frame`, remove `scale_framebuffer`**

Replace the `scale_framebuffer(...)` call with:

```rust
let pixels = render_scaled(
    self.system.framebuffer(),
    size.width as usize,
    size.height as usize,
);
```

Keep the existing `surface.resize(width, height)` and `buffer[..count]` copy. Delete `scale_framebuffer`; `config.scale` remains only in `resumed` for the window size.

- [ ] **Step 5: Run tests and verify they pass**

Run: `cargo test -p c64-app`
Expected: PASS, including all four scaler tests.

- [ ] **Step 6: Commit**

```bash
git add crates/c64-app/src/window.rs
git commit -m "feat(app): letterbox framebuffer into the surface"
```

---

### Task 3: Cmd+Enter toggle, Esc behavior, startup flag

**Files:**
- Modify: `crates/c64-app/src/window.rs`

**Interfaces:**
- Consumes: `CliConfig.fullscreen` from Task 1, `render_scaled` from Task 2.
- Produces: `fn is_fullscreen_toggle(code: KeyCode, command: bool) -> bool`, `App::toggle_fullscreen`, `App::exit_fullscreen`.

- [ ] **Step 1: Write the failing helper test**

Add to the existing `window.rs` tests:

```rust
#[test]
fn fullscreen_toggle_is_command_enter_only() {
    assert!(is_fullscreen_toggle(KeyCode::Enter, true));
    assert!(is_fullscreen_toggle(KeyCode::NumpadEnter, true));
    assert!(!is_fullscreen_toggle(KeyCode::Enter, false));
    assert!(!is_fullscreen_toggle(KeyCode::KeyA, true));
}
```

- [ ] **Step 2: Run it and verify it fails**

Run: `cargo test -p c64-app fullscreen_toggle`
Expected: compile error (`is_fullscreen_toggle` missing).

- [ ] **Step 3: Implement hotkeys and state**

- Import `winit::window::Fullscreen`.
- Add `command: bool` to `App`; initialize `false` in `run_window`.
- In `ModifiersChanged`: `self.command = modifiers.state().contains(ModifiersState::SUPER);`.
- Add helper:

```rust
fn is_fullscreen_toggle(code: KeyCode, command: bool) -> bool {
    command && matches!(code, KeyCode::Enter | KeyCode::NumpadEnter)
}
```

- Add methods:

```rust
fn toggle_fullscreen(&self) {
    let Some(window) = &self.window else { return; };
    let fullscreen = if window.fullscreen().is_some() {
        None
    } else {
        Some(Fullscreen::Borderless(None))
    };
    window.set_fullscreen(fullscreen);
}

fn exit_fullscreen(&self) -> bool {
    let Some(window) = &self.window else { return false; };
    if window.fullscreen().is_some() {
        window.set_fullscreen(None);
        true
    } else {
        false
    }
}
```

- In `window_event`, after the Esc block and before F11:
  - Replace Esc handling with:

```rust
if event.logical_key == Key::Named(NamedKey::Escape) {
    if event.state == ElementState::Pressed && !self.exit_fullscreen() {
        self.finish(event_loop);
    }
    return;
}
```

  - Add:

```rust
if is_fullscreen_toggle(code, self.command) {
    if event.state == ElementState::Pressed && !event.repeat {
        self.toggle_fullscreen();
    }
    return;
}
```

- In `resumed`, after window creation:

```rust
if self.config.fullscreen {
    window.set_fullscreen(Some(Fullscreen::Borderless(None)));
}
```

- Add `WindowEvent::Resized(_) => { if let Some(window) = &self.window { window.request_redraw(); } }` to redraw immediately after a mode change.

- [ ] **Step 4: Run the helper test and full app test**

Run: `cargo test -p c64-app`
Expected: PASS.

- [ ] **Step 5: Manual verification**

Run:

```bash
cargo run --release -p c64-app -- --roms roms --disk games/ELITE-D.D64
```

Check:
- Cmd+Enter enters fullscreen; image centered with black bars, not stretched.
- Esc returns to the previous window size; a second Esc closes.
- Plain Enter still reaches BASIC/game (it is not swallowed).
- F11 still swaps disks in fullscreen.

Then:

```bash
cargo run --release -p c64-app -- --roms roms --fullscreen
```

Check it starts fullscreen and Esc returns to a window.

- [ ] **Step 6: Commit**

```bash
git add crates/c64-app/src/window.rs
git commit -m "feat(app): toggle borderless fullscreen"
```

---

### Task 4: Documentation and acceptance

**Files:**
- Modify: `README.md`

**Interfaces:**
- Documents the behavior from Tasks 1–3; no code interface.

- [ ] **Step 1: Update README**

- Keyboard section: add `Cmd+Enter — fullscreen`, `Esc — выйти из fullscreen, второе нажатие закрывает окно`.
- Build/run: add `cargo run --release -p c64-app -- --roms roms --fullscreen`.
- Note: image scale preserves 384:272 with black bars; `--scale` is window size only.
- Usage line: mention `--fullscreen`.

- [ ] **Step 2: Verify docs and final suite**

Run: `cargo test --locked`
Expected: all tracked tests pass.

- [ ] **Step 3: Commit**

```bash
git add README.md
git commit -m "docs: document fullscreen mode"
```

---

## Self-Review

- Spec coverage: CLI, toggle/Esc, borderless, scaler, startup flag, conflict, README —
  all mapped to Tasks 1–4.
- Step scan: every test has exact assertions; implementation steps give signatures and
  pinned values; no TBDs.
- Type consistency: `render_scaled(&Framebuffer, usize, usize) -> Vec<u32>`,
  `is_fullscreen_toggle(KeyCode, bool) -> bool`, `CliConfig.fullscreen`, and
  `CliError::FullscreenNeedsWindow` are used consistently across tasks.
- Review focus: letterbox/pillarbox and tiny surfaces covered by Task 2 tests;
  exact 2× covered by Task 2; hotkeys by Task 3 helper plus manual checks; CLI
  conflict by Task 1; startup/restore by Task 3 manual checks.
- Proportion: four small tasks; no code dump beyond the scaler and the hotkey helper.
