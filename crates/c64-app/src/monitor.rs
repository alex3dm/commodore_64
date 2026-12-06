//! Минимальный интерактивный монитор для отладки.

use std::io::{self, BufRead, Write};

use c64_core::system::{BreakReason, CpuRegisters, System};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Continue,
    Quit,
}

pub fn run(mut system: System) -> io::Result<()> {
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let stdout = io::stdout();
    let mut output = stdout.lock();
    let mut line = String::new();

    loop {
        write!(output, "> ")?;
        output.flush()?;
        line.clear();
        if input.read_line(&mut line)? == 0 {
            break;
        }
        if execute(&mut system, line.trim(), &mut output)? == Action::Quit {
            break;
        }
    }
    Ok(())
}

pub fn execute<W: Write>(
    system: &mut System,
    line: &str,
    out: &mut W,
) -> io::Result<Action> {
    let mut parts = line.split_whitespace();
    let Some(command) = parts.next() else {
        return Ok(Action::Continue);
    };

    match command {
        "r" => write_regs(system, out)?,
        "m" => {
            let Some(addr) = parts.next().and_then(parse_hex) else {
                writeln!(out, "неверный адрес")?;
                return Ok(Action::Continue);
            };
            let len = parts
                .next()
                .map_or(Some(64), |value| value.parse::<usize>().ok())
                .unwrap_or(64)
                .min(256);
            write_memory(system, addr, len, out)?;
        }
        "b" => match parts.next() {
            Some("off") => {
                system.set_pc_breakpoint(None);
                writeln!(out, "breakpoint снят")?;
            }
            Some(value) => {
                if let Some(addr) = parse_hex(value) {
                    system.set_pc_breakpoint(Some(addr));
                    writeln!(out, "breakpoint PC={addr:04X}")?;
                } else {
                    writeln!(out, "неверный адрес")?;
                }
            }
            None => match system.pc_breakpoint() {
                Some(addr) => writeln!(out, "breakpoint PC={addr:04X}")?,
                None => writeln!(out, "breakpoint не задан")?,
            },
        },
        "s" => {
            let count = parts
                .next()
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(1)
                .min(1000);
            for _ in 0..count {
                if !system.step_instruction() {
                    writeln!(out, "CPU застрял")?;
                    break;
                }
            }
            write_regs(system, out)?;
        }
        "c" => {
            let limit = parts
                .next()
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(1_000_000);
            match system.run_until_break(limit) {
                BreakReason::Pc(pc) => writeln!(out, "остановка PC={pc:04X}")?,
                BreakReason::Raster(raster) => {
                    writeln!(out, "остановка raster={raster}")?
                }
                BreakReason::CycleLimit => writeln!(out, "лимит циклов")?,
            }
            write_regs(system, out)?;
        }
        "q" => return Ok(Action::Quit),
        _ => writeln!(out, "неизвестная команда: {command}")?,
    }

    Ok(Action::Continue)
}

fn write_regs<W: Write>(system: &System, out: &mut W) -> io::Result<()> {
    let regs: CpuRegisters = system.registers();
    writeln!(
        out,
        "PC={:04X} A={:02X} X={:02X} Y={:02X} SP={:02X} P={:02X} CYCLES={} INSTRUCTIONS={} RASTER={}",
        regs.pc,
        regs.a,
        regs.x,
        regs.y,
        regs.sp,
        regs.p,
        regs.cycles,
        regs.instructions,
        system.vic().raster()
    )
}

fn write_memory<W: Write>(
    system: &System,
    addr: u16,
    len: usize,
    out: &mut W,
) -> io::Result<()> {
    let ram = system.ram();
    for offset in (0..len).step_by(16) {
        let start = addr.wrapping_add(offset as u16);
        write!(out, "{start:04X}:")?;
        for index in 0..(len - offset).min(16) {
            let address = start.wrapping_add(index as u16);
            write!(out, " {:02X}", ram[address as usize])?;
        }
        writeln!(out)?;
    }
    Ok(())
}

fn parse_hex(value: &str) -> Option<u16> {
    let value = value
        .strip_prefix('$')
        .or_else(|| value.strip_prefix("0x"))
        .unwrap_or(value);
    u16::from_str_radix(value, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use c64_core::roms::Roms;
    use c64_core::system::System;

    fn fake_roms() -> Roms {
        let mut kernal = Box::new([0xEA; 8192]);
        kernal[0x1FFC] = 0x00;
        kernal[0x1FFD] = 0xE0;
        Roms {
            kernal,
            basic: Box::new([0u8; 8192]),
            chargen: Box::new([0u8; 4096]),
            dos1541: None,
        }
    }

    #[test]
    fn monitor_prints_registers_memory_and_steps() {
        let mut system = System::new(fake_roms());
        let mut out = Vec::new();
        assert_eq!(
            execute(&mut system, "r", &mut out).unwrap(),
            Action::Continue
        );
        assert!(String::from_utf8_lossy(&out).contains("PC="));

        out.clear();
        execute(&mut system, "m E000 4", &mut out).unwrap();
        assert!(String::from_utf8_lossy(&out).contains("E000"));

        out.clear();
        execute(&mut system, "s 2", &mut out).unwrap();
        assert!(system.registers().instructions >= 2);

        out.clear();
        execute(&mut system, "bogus", &mut out).unwrap();
        assert!(String::from_utf8_lossy(&out).contains("неизвестная команда"));
    }

    #[test]
    fn monitor_memory_honors_exact_length() {
        let mut system = System::new(fake_roms());
        let mut out = Vec::new();
        execute(&mut system, "m E000 4", &mut out).unwrap();
        let text = String::from_utf8_lossy(&out);
        let line = text.lines().next().unwrap();
        assert_eq!(
            line.split_whitespace().count(),
            5,
            "адрес и ровно 4 байта: {line}"
        );
    }

    #[test]
    fn monitor_quit_returns_quit() {
        let mut system = System::new(fake_roms());
        let mut out = Vec::new();
        assert_eq!(execute(&mut system, "q", &mut out).unwrap(), Action::Quit);
    }
}
