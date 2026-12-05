//! Бордерный блок VIC-II (в M3 расширяется до открытия бордюра).

use super::{Vic, PALETTE};
use crate::framebuffer::{FB_HEIGHT, FB_WIDTH};

pub(super) struct Window {
    pub(super) top: u16,
    pub(super) left: u16,
    pub(super) width: u16,
    pub(super) rows: u16,
    pub(super) cols: u16,
    pub(super) yscroll: u16,
    pub(super) xscroll: u16,
}

/// Заливает строку цветом бордюра.
pub(super) fn paint(vic: &mut Vic, y: u16) {
    if y >= FB_HEIGHT as u16 {
        return;
    }
    let border = (vic.regs[0x20] & 0x0F) as usize;
    for x in 0..FB_WIDTH {
        vic.framebuffer.set(x, y as usize, PALETTE[border]);
    }
}

/// Геометрия окна отображения для текущей строки.
pub(super) fn window(vic: &Vic) -> Option<Window> {
    let rsel = vic.regs[0x11] & 0x08 != 0;
    let csel = vic.regs[0x16] & 0x08 != 0;
    let top = if rsel { 35 } else { 39 };
    let height = if rsel { 200 } else { 192 };
    let left = if csel { 32 } else { 40 };
    let width = if csel { 320 } else { 304 };
    let rows = if rsel { 25 } else { 24 };
    let cols = if csel { 40 } else { 38 };
    let y = vic.raster;

    if y >= FB_HEIGHT as u16 || y < top || y >= top + height {
        return None;
    }

    Some(Window {
        top,
        left,
        width,
        rows,
        cols,
        yscroll: (vic.regs[0x11] & 0x07) as u16,
        xscroll: (vic.regs[0x16] & 0x07) as u16,
    })
}
