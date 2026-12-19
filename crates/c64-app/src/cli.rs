//! Разбор аргументов командной строки.

use std::path::PathBuf;

use c64_core::sid::SidModel;

/// Настройки запуска приложения.
#[derive(Debug, PartialEq, Eq)]
pub struct CliConfig {
    pub headless: bool,
    pub frames: u32,
    pub screenshot: Option<PathBuf>,
    pub scale: u32,
    pub roms: PathBuf,
    pub demo_tune: bool,
    pub sid_model: SidModel,
    pub wav: Option<PathBuf>,
    pub cart: Option<PathBuf>,
    pub demo_cart: bool,
    pub dump_dir: Option<PathBuf>,
    pub trace: Option<usize>,
    pub monitor: bool,
    pub fullscreen: bool,
    pub no_warp: bool,
    pub disks: Vec<PathBuf>,
    pub save_disks: Vec<PathBuf>,
    pub tape: Option<PathBuf>,
}

/// Ошибка разбора аргументов.
#[derive(Debug, PartialEq, Eq)]
pub enum CliError {
    UnknownArgument(String),
    MissingValue(String),
    InvalidNumber { arg: String, value: String },
    InvalidScale(u32),
    InvalidSidModel(String),
    ConflictingProgram,
    TraceNeedsDump,
    ConflictingMode,
    FullscreenNeedsWindow,
    TooManySaveDisks,
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CliError::UnknownArgument(arg) => write!(f, "неизвестный аргумент: {arg}"),
            CliError::MissingValue(arg) => write!(f, "для {arg} нужно значение"),
            CliError::InvalidNumber { arg, value } => {
                write!(f, "{arg}: ожидалось число, получено «{value}»")
            }
            CliError::InvalidScale(value) => {
                write!(f, "масштаб должен быть от 1 до 8, получено {value}")
            }
            CliError::InvalidSidModel(value) => {
                write!(f, "модель SID должна быть 6581 или 8580, получено «{value}»")
            }
            CliError::ConflictingProgram => write!(
                f,
                "выберите что-то одно: --cart, --demo-cart или --demo-tune"
            ),
            CliError::TraceNeedsDump => {
                write!(f, "--trace требует --dump-dir")
            }
            CliError::ConflictingMode => {
                write!(f, "нельзя одновременно --headless и --monitor")
            }
            CliError::FullscreenNeedsWindow => {
                write!(f, "полноэкранный режим недоступен с --headless или --monitor")
            }
            CliError::TooManySaveDisks => {
                write!(f, "задано больше --save-disk, чем --disk")
            }
        }
    }
}

impl std::error::Error for CliError {}

/// Разбирает аргументы без имени программы.
pub fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<CliConfig, CliError> {
    let mut config = CliConfig {
        headless: false,
        frames: 250,
        screenshot: None,
        scale: 2,
        roms: PathBuf::from("roms"),
        demo_tune: false,
        sid_model: SidModel::Mos6581,
        wav: None,
        cart: None,
        demo_cart: false,
        dump_dir: None,
        trace: None,
        monitor: false,
        fullscreen: false,
        no_warp: false,
        disks: Vec::new(),
        save_disks: Vec::new(),
        tape: None,
    };

    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--headless" => config.headless = true,
            "--demo-tune" => config.demo_tune = true,
            "--demo-cart" => config.demo_cart = true,
            "--monitor" => config.monitor = true,
            "--fullscreen" => config.fullscreen = true,
            "--no-warp" => config.no_warp = true,
            "--disk" => {
                let value = args
                    .next()
                    .ok_or_else(|| CliError::MissingValue("--disk".into()))?;
                config.disks.push(PathBuf::from(value));
            }
            "--save-disk" => {
                let value = args
                    .next()
                    .ok_or_else(|| CliError::MissingValue("--save-disk".into()))?;
                config.save_disks.push(PathBuf::from(value));
            }
            "--tape" => {
                let value = args
                    .next()
                    .ok_or_else(|| CliError::MissingValue("--tape".into()))?;
                config.tape = Some(PathBuf::from(value));
            }
            "--cart" => {
                let value = args
                    .next()
                    .ok_or_else(|| CliError::MissingValue("--cart".into()))?;
                config.cart = Some(PathBuf::from(value));
            }
            "--dump-dir" => {
                let value = args
                    .next()
                    .ok_or_else(|| CliError::MissingValue("--dump-dir".into()))?;
                config.dump_dir = Some(PathBuf::from(value));
            }
            "--trace" => {
                let value = args
                    .next()
                    .ok_or_else(|| CliError::MissingValue("--trace".into()))?;
                config.trace = Some(parse_number("--trace", &value)? as usize);
            }
            "--sid-model" => {
                let value = args
                    .next()
                    .ok_or_else(|| CliError::MissingValue("--sid-model".into()))?;
                config.sid_model = match value.as_str() {
                    "6581" => SidModel::Mos6581,
                    "8580" => SidModel::Mos8580,
                    _ => return Err(CliError::InvalidSidModel(value)),
                };
            }
            "--frames" => {
                let value = args
                    .next()
                    .ok_or_else(|| CliError::MissingValue("--frames".into()))?;
                config.frames = parse_number("--frames", &value)?;
            }
            "--screenshot" => {
                let value = args
                    .next()
                    .ok_or_else(|| CliError::MissingValue("--screenshot".into()))?;
                config.screenshot = Some(PathBuf::from(value));
            }
            "--wav" => {
                let value = args
                    .next()
                    .ok_or_else(|| CliError::MissingValue("--wav".into()))?;
                config.wav = Some(PathBuf::from(value));
            }
            "--roms" => {
                let value = args
                    .next()
                    .ok_or_else(|| CliError::MissingValue("--roms".into()))?;
                config.roms = PathBuf::from(value);
            }
            "--scale" => {
                let value = args
                    .next()
                    .ok_or_else(|| CliError::MissingValue("--scale".into()))?;
                let scale = parse_number("--scale", &value)?;
                if !(1..=8).contains(&scale) {
                    return Err(CliError::InvalidScale(scale));
                }
                config.scale = scale;
            }
            other => return Err(CliError::UnknownArgument(other.into())),
        }
    }

    let programs = [
        config.cart.is_some(),
        config.demo_cart,
        config.demo_tune,
    ];
    if programs.iter().filter(|&&enabled| enabled).count() > 1 {
        return Err(CliError::ConflictingProgram);
    }
    if config.trace.is_some() && config.dump_dir.is_none() {
        return Err(CliError::TraceNeedsDump);
    }
    if config.monitor && config.headless {
        return Err(CliError::ConflictingMode);
    }
    if config.fullscreen && (config.headless || config.monitor) {
        return Err(CliError::FullscreenNeedsWindow);
    }
    if !config.disks.is_empty() && config.save_disks.len() > config.disks.len() {
        return Err(CliError::TooManySaveDisks);
    }

    Ok(config)
}

fn parse_number(arg: &str, value: &str) -> Result<u32, CliError> {
    value.parse::<u32>().map_err(|_| CliError::InvalidNumber {
        arg: arg.into(),
        value: value.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_window_mode_250_frames_scale_two() {
        let cfg = parse_args(std::iter::empty::<String>()).unwrap();
        assert!(!cfg.headless);
        assert_eq!(cfg.frames, 250);
        assert_eq!(cfg.screenshot, None);
        assert_eq!(cfg.scale, 2);
        assert_eq!(cfg.roms, std::path::PathBuf::from("roms"));
        assert!(!cfg.demo_tune);
        assert_eq!(cfg.sid_model, SidModel::Mos6581);
        assert_eq!(cfg.wav, None);
        assert_eq!(cfg.cart, None);
        assert!(!cfg.demo_cart);
        assert_eq!(cfg.dump_dir, None);
        assert_eq!(cfg.trace, None);
        assert!(!cfg.monitor);
        assert!(!cfg.fullscreen);
        assert!(!cfg.no_warp);
        assert!(cfg.disks.is_empty());
        assert!(cfg.save_disks.is_empty());
        assert_eq!(cfg.tape, None);
    }

    #[test]
    fn tape_path_is_parsed() {
        let cfg = parse_args([String::from("--tape"), String::from("game.tap")]).unwrap();
        assert_eq!(cfg.tape, Some(PathBuf::from("game.tap")));
    }

    #[test]
    fn missing_value_for_tape_is_an_error() {
        let err = parse_args([String::from("--tape")]).unwrap_err();
        assert_eq!(err, CliError::MissingValue("--tape".into()));
    }

    #[test]
    fn save_disk_path_is_parsed() {
        let cfg = parse_args([String::from("--save-disk"), String::from("work.d64")]).unwrap();
        assert_eq!(cfg.save_disks, vec![PathBuf::from("work.d64")]);
    }

    #[test]
    fn disk_path_is_parsed() {
        let cfg = parse_args([String::from("--disk"), String::from("game.d64")]).unwrap();
        assert_eq!(cfg.disks, vec![PathBuf::from("game.d64")]);
    }

    #[test]
    fn multiple_disks_are_parsed() {
        let args = ["--disk", "a.d64", "--disk", "b.d64"].map(String::from);
        let cfg = parse_args(args).unwrap();
        assert_eq!(cfg.disks, vec![PathBuf::from("a.d64"), PathBuf::from("b.d64")]);
    }

    #[test]
    fn multiple_save_disks_are_parsed() {
        let args = ["--save-disk", "a.d64", "--save-disk", "b.d64"].map(String::from);
        let cfg = parse_args(args).unwrap();
        assert_eq!(
            cfg.save_disks,
            vec![PathBuf::from("a.d64"), PathBuf::from("b.d64")]
        );
    }

    #[test]
    fn too_many_save_disks_is_an_error() {
        let args = [
            "--disk",
            "a.d64",
            "--save-disk",
            "wa.d64",
            "--save-disk",
            "wb.d64",
        ]
        .map(String::from);
        assert_eq!(parse_args(args).unwrap_err(), CliError::TooManySaveDisks);
    }

    #[test]
    fn monitor_is_parsed() {
        assert!(parse_args([String::from("--monitor")]).unwrap().monitor);
    }

    #[test]
    fn no_warp_is_parsed() {
        let cfg = parse_args([String::from("--no-warp")]).unwrap();
        assert!(cfg.no_warp);
    }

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

    #[test]
    fn monitor_and_headless_conflict() {
        let args = ["--monitor", "--headless"].map(String::from);
        assert_eq!(
            parse_args(args).unwrap_err(),
            CliError::ConflictingMode
        );
    }

    #[test]
    fn dump_dir_and_trace_are_parsed() {
        let args = ["--dump-dir", "out", "--trace", "128"].map(String::from);
        let cfg = parse_args(args).unwrap();
        assert_eq!(cfg.dump_dir, Some(PathBuf::from("out")));
        assert_eq!(cfg.trace, Some(128));
    }

    #[test]
    fn trace_without_dump_dir_is_an_error() {
        assert_eq!(
            parse_args([String::from("--trace"), String::from("10")]).unwrap_err(),
            CliError::TraceNeedsDump
        );
    }

    #[test]
    fn cart_path_is_parsed() {
        let cfg = parse_args([String::from("--cart"), String::from("game.crt")]).unwrap();
        assert_eq!(cfg.cart, Some(std::path::PathBuf::from("game.crt")));
    }

    #[test]
    fn demo_cart_is_parsed() {
        let cfg = parse_args([String::from("--demo-cart")]).unwrap();
        assert!(cfg.demo_cart);
    }

    #[test]
    fn cart_and_demo_cart_conflict() {
        let args = ["--cart", "game.crt", "--demo-cart"].map(String::from);
        assert_eq!(parse_args(args).unwrap_err(), CliError::ConflictingProgram);
    }

    #[test]
    fn cart_and_demo_tune_conflict() {
        let args = ["--cart", "game.crt", "--demo-tune"].map(String::from);
        assert_eq!(parse_args(args).unwrap_err(), CliError::ConflictingProgram);
    }

    #[test]
    fn wav_path_is_parsed() {
        let cfg =
            parse_args([String::from("--wav"), String::from("out.wav")]).unwrap();
        assert_eq!(cfg.wav, Some(std::path::PathBuf::from("out.wav")));
    }

    #[test]
    fn demo_tune_and_sid_model_are_parsed() {
        let args = ["--demo-tune", "--sid-model", "8580"].map(String::from);
        let cfg = parse_args(args).unwrap();
        assert!(cfg.demo_tune);
        assert_eq!(cfg.sid_model, SidModel::Mos8580);
    }

    #[test]
    fn invalid_sid_model_is_an_error() {
        let err =
            parse_args([String::from("--sid-model"), String::from("6582")]).unwrap_err();
        assert_eq!(err, CliError::InvalidSidModel("6582".into()));
    }

    #[test]
    fn roms_directory_is_parsed() {
        let cfg = parse_args([String::from("--roms"), String::from("myroms")]).unwrap();
        assert_eq!(cfg.roms, std::path::PathBuf::from("myroms"));
    }

    #[test]
    fn headless_arguments_are_parsed() {
        let args = [
            "--headless",
            "--frames",
            "10",
            "--screenshot",
            "out.ppm",
            "--scale",
            "3",
        ]
        .map(String::from);
        let cfg = parse_args(args).unwrap();
        assert!(cfg.headless);
        assert_eq!(cfg.frames, 10);
        assert_eq!(cfg.screenshot, Some(std::path::PathBuf::from("out.ppm")));
        assert_eq!(cfg.scale, 3);
    }

    #[test]
    fn unknown_argument_is_an_error() {
        let err = parse_args([String::from("--bogus")]).unwrap_err();
        assert_eq!(err, CliError::UnknownArgument("--bogus".into()));
    }

    #[test]
    fn missing_value_for_frames_is_an_error() {
        let err = parse_args([String::from("--frames")]).unwrap_err();
        assert_eq!(err, CliError::MissingValue("--frames".into()));
    }

    #[test]
    fn invalid_number_for_frames_is_an_error() {
        let err = parse_args([String::from("--frames"), String::from("x")]).unwrap_err();
        assert_eq!(
            err,
            CliError::InvalidNumber {
                arg: "--frames".into(),
                value: "x".into()
            }
        );
    }

    #[test]
    fn zero_scale_is_an_error() {
        let err = parse_args([String::from("--scale"), String::from("0")]).unwrap_err();
        assert_eq!(err, CliError::InvalidScale(0));
    }

    #[test]
    fn missing_value_for_screenshot_is_an_error() {
        let err = parse_args([String::from("--screenshot")]).unwrap_err();
        assert_eq!(err, CliError::MissingValue("--screenshot".into()));
    }
}
