//! Окно приложения: winit + softbuffer, живой экран C64.

use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use c64_core::framebuffer::{FB_HEIGHT, FB_WIDTH, Framebuffer};
use c64_core::joystick::JoystickPort;
use c64_core::system::System;
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, OwnedDisplayHandle};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

use crate::audio::AudioOutput;
use crate::cli::CliConfig;
use crate::disks::DiskSet;
use crate::input::KeyTracker;

/// ~50.125 Гц — кадр PAL C64.
const FRAME_INTERVAL: Duration = Duration::from_micros(19_950);
/// Сколько эмулированных кадров прогонять за тик, пока работает 1541.
const WARP_FRAMES: usize = 20;
/// Ниже этого запаса звука эмуляция догоняет на один кадр.
const AUDIO_LOW_FRAMES: usize = 48_000 * 30 / 1000;
/// Выше этого запаса кадр пропускается, чтобы не переполнять буфер.
const AUDIO_HIGH_FRAMES: usize = 48_000 * 150 / 1000;

pub fn run_window(config: CliConfig, system: System, disks: DiskSet) -> Result<(), Box<dyn Error>> {
    let event_loop = EventLoop::new()?;
    let context = Context::new(event_loop.owned_display_handle())?;
    let audio = match AudioOutput::start() {
        Ok(audio) => Some(audio),
        Err(error) => {
            eprintln!("звук отключён: {error}");
            None
        }
    };
    let mut app = App {
        config,
        system,
        disks,
        context,
        window: None,
        surface: None,
        next_frame: Instant::now(),
        error: None,
        shift: false,
        command: false,
        tracker: KeyTracker::new(),
        joystick_mode: false,
        audio,
        audio_samples: Vec::new(),
    };

    event_loop.run_app(&mut app)?;

    if let Some(error) = app.error {
        return Err(std::io::Error::other(error).into());
    }
    Ok(())
}

struct App {
    config: CliConfig,
    system: System,
    disks: DiskSet,
    context: Context<OwnedDisplayHandle>,
    window: Option<Rc<Window>>,
    surface: Option<Surface<OwnedDisplayHandle, Rc<Window>>>,
    next_frame: Instant,
    error: Option<String>,
    shift: bool,
    command: bool,
    tracker: KeyTracker,
    joystick_mode: bool,
    audio: Option<AudioOutput>,
    audio_samples: Vec<i16>,
}

impl App {
    fn fail(&mut self, event_loop: &ActiveEventLoop, message: impl Into<String>) {
        self.error = Some(message.into());
        event_loop.exit();
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        if let Err(error) = self.present_frame() {
            self.fail(event_loop, error);
        }
    }

    fn finish(&mut self, event_loop: &ActiveEventLoop) {
        if let Err(error) = self.disks.flush_current(&mut self.system) {
            self.fail(event_loop, error);
            return;
        }
        event_loop.exit();
    }

    fn run_frame(&mut self, queue_audio: bool) {
        self.system.run_frame();
        // Звук забираем всегда: иначе внутренняя очередь SID растёт.
        self.system.drain_audio(&mut self.audio_samples);
        if queue_audio {
            if let Some(audio) = &self.audio {
                audio.queue().push_mono(&self.audio_samples);
            }
        }
        self.audio_samples.clear();
    }

    fn toggle_fullscreen(&self) {
        let Some(window) = &self.window else {
            return;
        };
        let fullscreen = if window.fullscreen().is_some() {
            None
        } else {
            Some(Fullscreen::Borderless(None))
        };
        window.set_fullscreen(fullscreen);
    }

    fn update_title(&self) {
        let Some(window) = &self.window else {
            return;
        };
        window.set_title(&window_title(&self.disks.title(), self.joystick_mode));
    }

    fn in_fullscreen(&self) -> bool {
        self.window
            .as_ref()
            .is_some_and(|window| window.fullscreen().is_some())
    }

    fn exit_fullscreen(&self) -> bool {
        let Some(window) = &self.window else {
            return false;
        };
        if window.fullscreen().is_some() {
            window.set_fullscreen(None);
            true
        } else {
            false
        }
    }

    /// Сохраняет снимок текущего кадра и состояния машины для разбора
    /// визуальных артефактов. Путь: /tmp/c64-debug-<время>.
    fn dump_debug(&self) -> Result<(), String> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis())
            .unwrap_or(0);
        let dir = std::path::PathBuf::from("/tmp").join(format!("c64-debug-{stamp}"));
        let dir = dir.as_path();
        fs::create_dir_all(dir).map_err(|error| format!("создать {}: {error}", dir.display()))?;

        let fb = self.system.framebuffer();
        let mut ppm = Vec::with_capacity(fb.width() * fb.height() * 3 + 32);
        ppm.extend_from_slice(format!("P6\n{} {}\n255\n", fb.width(), fb.height()).as_bytes());
        for &pixel in fb.as_slice() {
            ppm.push((pixel >> 16) as u8);
            ppm.push((pixel >> 8) as u8);
            ppm.push(pixel as u8);
        }
        fs::write(dir.join("framebuffer.ppm"), ppm)
            .map_err(|error| format!("framebuffer.ppm: {error}"))?;
        fs::write(dir.join("ram.bin"), self.system.ram())
            .map_err(|error| format!("ram.bin: {error}"))?;
        fs::write(dir.join("color-ram.bin"), self.system.color_ram())
            .map_err(|error| format!("color-ram.bin: {error}"))?;

        let mut text = String::new();
        let regs = self.system.registers();
        writeln!(
            text,
            "cpu: pc={:04X} a={:02X} x={:02X} y={:02X} sp={:02X} p={:02X} cycles={} instructions={}",
            regs.pc, regs.a, regs.x, regs.y, regs.sp, regs.p, regs.cycles, regs.instructions
        )
        .unwrap();
        let vic = self.system.vic();
        writeln!(
            text,
            "vic: raster={} cycle={} badline={} ba={} rdy={}",
            vic.raster(),
            vic.cycle_in_line(),
            vic.badline(),
            vic.ba(),
            vic.rdy()
        )
        .unwrap();
        let bank = ((!self.system.cia2().port_a() & 0x03) as u16) << 14;
        writeln!(text, "vic_bank={bank:04X}").unwrap();
        for (index, value) in vic.debug_regs().iter().enumerate() {
            write!(text, "D{index:03X}={value:02X}").unwrap();
            if index % 8 == 7 {
                text.push('\n');
            } else {
                text.push(' ');
            }
        }
        writeln!(text, "video_matrix: {:02X?}", vic.video_matrix()).unwrap();
        writeln!(text, "color_matrix: {:02X?}", vic.color_matrix()).unwrap();
        writeln!(text, "vic writes ({}):", vic.write_log().len()).unwrap();
        for write in vic.write_log() {
            writeln!(
                text,
                "  raster={} cycle={} D{:03X}={:02X}",
                write.raster, write.cycle, write.reg, write.value
            )
            .unwrap();
        }
        writeln!(text, "bank changes ({}):", self.system.bank_log().len()).unwrap();
        for change in self.system.bank_log() {
            writeln!(
                text,
                "  raster={} cycle={} bank={} -> {:04X}",
                change.raster,
                change.cycle,
                change.bank,
                (change.bank as u16) << 14
            )
            .unwrap();
        }
        writeln!(text, "pc hits ({}):", self.system.pc_hits().len()).unwrap();
        for hit in self.system.pc_hits() {
            writeln!(
                text,
                "  raster={} cycle={} pc={:04X}",
                hit.raster, hit.cycle, hit.pc
            )
            .unwrap();
        }
        writeln!(text, "irq edges ({}):", self.system.irq_log().len()).unwrap();
        for edge in self.system.irq_log() {
            writeln!(
                text,
                "  raster={} cycle={} level={} vic={} cia1={} pc={:04X}",
                edge.raster, edge.cycle, edge.level, edge.vic, edge.cia1, edge.pc
            )
            .unwrap();
        }
        writeln!(text, "cia1: {:?}", self.system.cia1().debug_state()).unwrap();
        writeln!(text, "cia2: {:?}", self.system.cia2().debug_state()).unwrap();
        writeln!(
            text,
            "joystick1={:02X} joystick2={:02X}",
            self.system.joystick().state(JoystickPort::One),
            self.system.joystick().state(JoystickPort::Two)
        )
        .unwrap();
        if let Some(drive) = self.system.drive() {
            writeln!(
                text,
                "drive: pc={:04X} motor={} track={} writing={}",
                drive.pc(),
                drive.motor(),
                drive.head_track(),
                drive.is_writing()
            )
            .unwrap();
        }
        fs::write(dir.join("state.txt"), text).map_err(|error| format!("state.txt: {error}"))?;
        println!("отладка: {}", dir.display());
        Ok(())
    }

    fn present_frame(&mut self) -> Result<(), String> {
        let window = self.window.as_ref().ok_or("окно ещё не создано")?;
        let size = window.inner_size();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return Ok(());
        };

        let pixels = render_scaled(
            self.system.framebuffer(),
            size.width as usize,
            size.height as usize,
        );
        let surface = self.surface.as_mut().ok_or("surface ещё не создан")?;
        surface
            .resize(width, height)
            .map_err(|error| format!("resize surface: {error}"))?;
        let mut buffer = surface
            .buffer_mut()
            .map_err(|error| format!("буфер surface: {error}"))?;
        let count = buffer.len().min(pixels.len());
        buffer[..count].copy_from_slice(&pixels[..count]);
        buffer.present().map_err(|error| format!("present: {error}"))
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let scale = self.config.scale;
        let attributes = Window::default_attributes()
            .with_title(window_title(&self.disks.title(), self.joystick_mode))
            .with_resizable(false)
            .with_inner_size(PhysicalSize::new(
                FB_WIDTH as u32 * scale,
                FB_HEIGHT as u32 * scale,
            ));

        let window = match event_loop.create_window(attributes) {
            Ok(window) => Rc::new(window),
            Err(error) => {
                self.fail(event_loop, format!("создание окна: {error}"));
                return;
            }
        };
        if self.config.fullscreen {
            window.set_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        let surface = match Surface::new(&self.context, window.clone()) {
            Ok(surface) => surface,
            Err(error) => {
                self.fail(event_loop, format!("создание surface: {error}"));
                return;
            }
        };

        self.window = Some(window);
        self.surface = Some(surface);
        self.next_frame = Instant::now();
        self.window.as_ref().unwrap().request_redraw();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => self.finish(event_loop),
            WindowEvent::ModifiersChanged(modifiers) => {
                self.shift = modifiers.state().contains(ModifiersState::SHIFT);
                self.command = modifiers.state().contains(ModifiersState::SUPER);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.logical_key == Key::Named(NamedKey::Escape) {
                    match esc_action(
                        event.state == ElementState::Pressed,
                        event.repeat,
                        self.in_fullscreen(),
                    ) {
                        EscAction::ExitFullscreen => {
                            self.exit_fullscreen();
                        }
                        EscAction::Close => self.finish(event_loop),
                        EscAction::Ignore => {}
                    }
                    return;
                }
                if let PhysicalKey::Code(code) = event.physical_key {
                    if is_debug_dump(code, self.command, self.shift) {
                        if event.state == ElementState::Pressed && !event.repeat {
                            if let Err(error) = self.dump_debug() {
                                eprintln!("отладка: {error}");
                            }
                        }
                        return;
                    }
                    if is_fullscreen_toggle(code, self.command) {
                        match enter_action(
                            self.command,
                            event.state == ElementState::Pressed,
                            event.repeat,
                        ) {
                            EnterAction::Toggle => {
                                self.toggle_fullscreen();
                                return;
                            }
                            EnterAction::Ignore => return,
                            EnterAction::Pass => {}
                        }
                    }
                    if is_disk_swap(code, self.command, self.shift) {
                        if event.state == ElementState::Pressed && !event.repeat {
                            match self.disks.swap_next(&mut self.system) {
                                Ok(Some(_)) => {
                                    self.update_title();
                                    println!("{}", self.disks.title());
                                }
                                Ok(None) => println!("подключён один диск"),
                                Err(error) => eprintln!("диск: {error}"),
                            }
                        }
                        return;
                    }
                    if is_joystick_toggle(code, self.command) {
                        if event.state == ElementState::Pressed && !event.repeat {
                            self.joystick_mode = !self.joystick_mode;
                            self.tracker.release_all(self.system.keyboard_mut());
                            self.system.joystick_mut().reset();
                            self.update_title();
                            println!(
                                "режим джойстика: {}",
                                if self.joystick_mode {
                                    "порт 2 — стрелки + Space; порт 1 — WASD + Tab"
                                } else {
                                    "клавиатура"
                                }
                            );
                        }
                        return;
                    }

                    let pressed = event.state == ElementState::Pressed;
                    if self.joystick_mode {
                        if let Some((port, button)) = crate::input::joystick_button(code) {
                            if pressed && std::env::var_os("C64_DEBUG_INPUT").is_some() {
                                println!("джойстик {port:?}: {button:?}");
                            }
                            self.system.joystick_mut().set(port, button, pressed);
                            return;
                        }
                    }

                    match event.state {
                        ElementState::Pressed => {
                            self.tracker
                                .press(code, self.shift, self.system.keyboard_mut());
                        }
                        ElementState::Released => {
                            self.tracker.release(code, self.system.keyboard_mut());
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => self.redraw(event_loop),
            WindowEvent::Resized(_) => {
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            return;
        }

        let now = Instant::now();
        if now >= self.next_frame {
            let motor = any_motor_active(
                self.system.drive().is_some_and(|drive| drive.motor()),
                self.system.tape_motor_on(),
            );
            let frames = frames_per_tick(motor, !self.config.no_warp);

            if frames > 1 {
                for _ in 0..frames {
                    self.run_frame(false);
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            } else {
                let too_full = self
                    .audio
                    .as_ref()
                    .map(|audio| audio.queue().queued_frames() > AUDIO_HIGH_FRAMES)
                    .unwrap_or(false);

                if !too_full {
                    self.run_frame(true);
                    let too_low = self
                        .audio
                        .as_ref()
                        .map(|audio| audio.queue().queued_frames() < AUDIO_LOW_FRAMES)
                        .unwrap_or(false);
                    if too_low {
                        self.run_frame(true);
                    }
                    if let Some(window) = &self.window {
                        window.request_redraw();
                    }
                }
            }
            self.next_frame = now + FRAME_INTERVAL;
        }

        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
    }
}

fn frames_per_tick(motor: bool, warp_enabled: bool) -> usize {
    if motor && warp_enabled {
        WARP_FRAMES
    } else {
        1
    }
}

fn any_motor_active(drive_motor: bool, tape_motor: bool) -> bool {
    drive_motor || tape_motor
}

fn is_fullscreen_toggle(code: KeyCode, command: bool) -> bool {
    command && matches!(code, KeyCode::Enter | KeyCode::NumpadEnter)
}

fn is_joystick_toggle(code: KeyCode, command: bool) -> bool {
    code == KeyCode::F12 || (command && code == KeyCode::KeyJ)
}

fn is_disk_swap(code: KeyCode, command: bool, shift: bool) -> bool {
    code == KeyCode::F11 || (command && shift && code == KeyCode::KeyD)
}

fn is_debug_dump(code: KeyCode, command: bool, shift: bool) -> bool {
    command && !shift && code == KeyCode::KeyD
}

fn window_title(disk_title: &str, joystick_mode: bool) -> String {
    if joystick_mode {
        format!("{disk_title} — джойстик: порт 2")
    } else {
        disk_title.to_string()
    }
}

#[derive(Debug, PartialEq, Eq)]
enum EnterAction {
    Toggle,
    Ignore,
    Pass,
}

fn enter_action(command: bool, pressed: bool, repeat: bool) -> EnterAction {
    if command && pressed {
        if repeat {
            EnterAction::Ignore
        } else {
            EnterAction::Toggle
        }
    } else {
        EnterAction::Pass
    }
}

#[derive(Debug, PartialEq, Eq)]
enum EscAction {
    ExitFullscreen,
    Close,
    Ignore,
}

fn esc_action(pressed: bool, repeat: bool, fullscreen: bool) -> EscAction {
    if !pressed || repeat {
        EscAction::Ignore
    } else if fullscreen {
        EscAction::ExitFullscreen
    } else {
        EscAction::Close
    }
}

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
        let tiny = render_scaled(&fb, 1, 1);
        assert_eq!(tiny.len(), 1);
        assert_eq!(tiny[0], 0x00FF_FFFF);
    }

    #[test]
    fn render_scaled_one_to_one_preserves_pattern() {
        let mut fb = Framebuffer::new();
        for y in 0..fb.height() {
            for x in 0..fb.width() {
                fb.set(x, y, ((x as u32) << 8) | y as u32);
            }
        }
        let out = render_scaled(&fb, 384, 272);
        assert_eq!(out.len(), 384 * 272);
        assert_eq!(out[0], fb.get(0, 0));
        assert_eq!(out[383], fb.get(383, 0));
        assert_eq!(out[271 * 384], fb.get(0, 271));
        assert_eq!(out[271 * 384 + 383], fb.get(383, 271));
        assert_eq!(out[100 * 384 + 200], fb.get(200, 100));
    }

    #[test]
    fn render_scaled_16_9_has_198_pixel_side_bars() {
        let fb = solid_fb(0x0012_3456);
        let out = render_scaled(&fb, 1920, 1080);
        assert_eq!(out[197], 0, "левое поле");
        assert_eq!(out[198], 0x0012_3456, "первый столбец кадра");
        assert_eq!(out[1721], 0x0012_3456, "последний столбец кадра");
        assert_eq!(out[1722], 0, "правое поле");
    }

    #[test]
    fn fullscreen_toggle_is_command_enter_only() {
        assert!(is_fullscreen_toggle(KeyCode::Enter, true));
        assert!(is_fullscreen_toggle(KeyCode::NumpadEnter, true));
        assert!(!is_fullscreen_toggle(KeyCode::Enter, false));
        assert!(!is_fullscreen_toggle(KeyCode::KeyA, true));
    }

    #[test]
    fn joystick_toggle_is_f12_or_command_j() {
        assert!(is_joystick_toggle(KeyCode::F12, false));
        assert!(is_joystick_toggle(KeyCode::KeyJ, true));
        assert!(!is_joystick_toggle(KeyCode::KeyJ, false));
        assert!(!is_joystick_toggle(KeyCode::KeyA, true));
    }

    #[test]
    fn debug_dump_is_command_d() {
        assert!(is_debug_dump(KeyCode::KeyD, true, false));
        assert!(!is_debug_dump(KeyCode::KeyD, false, false));
        assert!(!is_debug_dump(KeyCode::KeyD, true, true));
        assert!(!is_debug_dump(KeyCode::KeyA, true, false));
    }

    #[test]
    fn disk_swap_is_f11_or_command_shift_d() {
        assert!(is_disk_swap(KeyCode::F11, false, false));
        assert!(is_disk_swap(KeyCode::KeyD, true, true));
        assert!(!is_disk_swap(KeyCode::KeyD, true, false));
        assert!(!is_disk_swap(KeyCode::KeyD, false, true));
        assert!(!is_disk_swap(KeyCode::KeyA, true, true));
    }

    #[test]
    fn window_title_marks_active_joystick_mode() {
        assert_eq!(window_title("PIRATES!.D64", false), "PIRATES!.D64");
        assert_eq!(
            window_title("PIRATES!.D64", true),
            "PIRATES!.D64 — джойстик: порт 2"
        );
    }

    #[test]
    fn enter_action_swallows_only_the_command_press() {
        assert_eq!(enter_action(true, true, false), EnterAction::Toggle);
        assert_eq!(enter_action(true, true, true), EnterAction::Ignore);
        assert_eq!(enter_action(true, false, false), EnterAction::Pass);
        assert_eq!(enter_action(false, true, false), EnterAction::Pass);
        assert_eq!(enter_action(false, false, false), EnterAction::Pass);
    }

    #[test]
    fn frames_per_tick_warp_only_with_motor_and_enabled() {
        assert_eq!(frames_per_tick(true, true), WARP_FRAMES);
        assert_eq!(frames_per_tick(false, true), 1);
        assert_eq!(frames_per_tick(true, false), 1);
        assert_eq!(frames_per_tick(false, false), 1);
    }

    #[test]
    fn any_motor_active_includes_tape() {
        assert!(any_motor_active(true, false));
        assert!(any_motor_active(false, true));
        assert!(any_motor_active(true, true));
        assert!(!any_motor_active(false, false));
    }

    #[test]
    fn esc_action_requires_a_fresh_press() {
        assert_eq!(esc_action(true, false, true), EscAction::ExitFullscreen);
        assert_eq!(esc_action(true, false, false), EscAction::Close);
        assert_eq!(esc_action(true, true, true), EscAction::Ignore);
        assert_eq!(esc_action(true, true, false), EscAction::Ignore);
        assert_eq!(esc_action(false, false, true), EscAction::Ignore);
        assert_eq!(esc_action(false, false, false), EscAction::Ignore);
    }
}
