//! Окно приложения: winit + softbuffer, живой экран C64.

use std::error::Error;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};

use c64_core::framebuffer::{FB_HEIGHT, FB_WIDTH, Framebuffer};
use c64_core::system::System;
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, OwnedDisplayHandle};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{Window, WindowId};

use crate::audio::AudioOutput;
use crate::cli::CliConfig;
use crate::disks::DiskSet;
use crate::input::KeyTracker;

/// ~50.125 Гц — кадр PAL C64.
const FRAME_INTERVAL: Duration = Duration::from_micros(19_950);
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

    fn run_frame(&mut self) {
        self.system.run_frame();
        // Звук забираем всегда: иначе внутренняя очередь SID растёт.
        self.system.drain_audio(&mut self.audio_samples);
        if let Some(audio) = &self.audio {
            audio.queue().push_mono(&self.audio_samples);
        }
        self.audio_samples.clear();
    }

    fn present_frame(&mut self) -> Result<(), String> {
        let window = self.window.as_ref().ok_or("окно ещё не создано")?;
        let size = window.inner_size();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return Ok(());
        };

        let pixels = scale_framebuffer(self.system.framebuffer(), self.config.scale);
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
            .with_title(self.disks.title())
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
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.logical_key == Key::Named(NamedKey::Escape) {
                    if event.state == ElementState::Pressed {
                        self.finish(event_loop);
                    }
                    return;
                }
                if let PhysicalKey::Code(code) = event.physical_key {
                    if code == KeyCode::F11 {
                        if event.state == ElementState::Pressed && !event.repeat {
                            match self.disks.swap_next(&mut self.system) {
                                Ok(Some(_)) => {
                                    let title = self.disks.title();
                                    if let Some(window) = &self.window {
                                        window.set_title(&title);
                                    }
                                    println!("{title}");
                                }
                                Ok(None) => println!("подключён один диск"),
                                Err(error) => eprintln!("диск: {error}"),
                            }
                        }
                        return;
                    }
                    if code == KeyCode::F12 {
                        if event.state == ElementState::Pressed && !event.repeat {
                            self.joystick_mode = !self.joystick_mode;
                            self.tracker.release_all(self.system.keyboard_mut());
                            self.system.joystick_mut().reset();
                        }
                        return;
                    }

                    let pressed = event.state == ElementState::Pressed;
                    if self.joystick_mode {
                        if let Some((port, button)) = crate::input::joystick_button(code) {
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
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            return;
        }

        let now = Instant::now();
        if now >= self.next_frame {
            let too_full = self
                .audio
                .as_ref()
                .map(|audio| audio.queue().queued_frames() > AUDIO_HIGH_FRAMES)
                .unwrap_or(false);

            if !too_full {
                self.run_frame();
                let too_low = self
                    .audio
                    .as_ref()
                    .map(|audio| audio.queue().queued_frames() < AUDIO_LOW_FRAMES)
                    .unwrap_or(false);
                if too_low {
                    self.run_frame();
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            self.next_frame = now + FRAME_INTERVAL;
        }

        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
    }
}

fn scale_framebuffer(fb: &Framebuffer, scale: u32) -> Vec<u32> {
    let scale = scale as usize;
    let width = fb.width() * scale;
    let mut out = vec![0; width * fb.height() * scale];
    for y in 0..fb.height() {
        for x in 0..fb.width() {
            let rgb = fb.get(x, y);
            for dy in 0..scale {
                for dx in 0..scale {
                    out[(y * scale + dy) * width + x * scale + dx] = rgb;
                }
            }
        }
    }
    out
}
