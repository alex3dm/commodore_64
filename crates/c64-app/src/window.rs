//! Окно приложения: winit + softbuffer, целочисленный масштаб.

use std::num::NonZeroU32;
use std::rc::Rc;

use c64_core::framebuffer::{FB_HEIGHT, FB_WIDTH};
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, OwnedDisplayHandle};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use crate::cli::CliConfig;
use crate::pattern::{render_test_pattern, scale_framebuffer};

/// Открывает окно и показывает тестовый паттерн.
pub fn run_window(config: CliConfig) -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::new()?;
    let context = Context::new(event_loop.owned_display_handle())?;
    let mut app = App {
        config,
        context,
        window: None,
        surface: None,
        pixels: Vec::new(),
    };
    event_loop.run_app(&mut app)?;
    Ok(())
}

struct App {
    config: CliConfig,
    context: Context<OwnedDisplayHandle>,
    window: Option<Rc<Window>>,
    surface: Option<Surface<OwnedDisplayHandle, Rc<Window>>>,
    pixels: Vec<u32>,
}

impl App {
    fn redraw(&mut self) {
        let Some(window) = &self.window else {
            return;
        };
        let Some(surface) = &mut self.surface else {
            return;
        };

        let size = window.inner_size();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return;
        };

        surface.resize(width, height).expect("не удалось изменить размер surface");
        let mut buffer = surface.buffer_mut().expect("не удалось получить буфер surface");
        for (dst, &src) in buffer.iter_mut().zip(self.pixels.iter()) {
            *dst = src;
        }
        buffer.present().expect("не удалось показать кадр");
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let scale = self.config.scale;
        let attributes = Window::default_attributes()
            .with_title("Commodore 64")
            .with_resizable(false)
            .with_inner_size(PhysicalSize::new(
                FB_WIDTH as u32 * scale,
                FB_HEIGHT as u32 * scale,
            ));

        let window = Rc::new(
            event_loop
                .create_window(attributes)
                .expect("не удалось создать окно"),
        );
        let surface =
            Surface::new(&self.context, window.clone()).expect("не удалось создать surface");

        self.pixels = scale_framebuffer(&render_test_pattern(), scale);
        self.window = Some(window);
        self.surface = Some(surface);
        self.window.as_ref().unwrap().request_redraw();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        state: ElementState::Pressed,
                        logical_key: Key::Named(NamedKey::Escape),
                        ..
                    },
                ..
            } => event_loop.exit(),
            WindowEvent::RedrawRequested => self.redraw(),
            _ => {}
        }
    }
}
