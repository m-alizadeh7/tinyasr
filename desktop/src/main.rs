mod audio;
mod config;
mod logging;
mod models;
mod output;
mod wav;

use anyhow::{Context, Result, bail};
use config::Config;
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use models::ModelStore;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

const USAGE: &str = "\
tinyasr-dictate — always-running desktop dictation (Persian, Arabic, Russian, English)

USAGE:
    tinyasr-dictate [OPTIONS]                 run in the background; press the hotkey to start/stop dictation
    tinyasr-dictate --check [OPTIONS]         verify config, models, hotkey and microphone
    tinyasr-dictate --list-devices            list microphone input devices
    tinyasr-dictate --transcribe FILE.wav     recognize a WAV file and print the text (for testing)

OPTIONS:
    --config PATH        config file (default: <user config dir>/tinyasr-dictate/config.toml)
    --models-dir DIR     directory with fa.tzf.gz, ar.tzf.gz, en-ru-uk.tzf.gz, ...
    --language LANG      auto | fa | ar | ru | en   (overrides config.toml)
    --hotkey COMBO       global shortcut, e.g. Ctrl+Alt+Space or F9 (overrides config.toml)
    --output MODE        paste | type (overrides config.toml)
    --init-config        create the default config file if missing, print its path, and exit
    -h, --help           show this help

While running, press the hotkey to start recording and press it again to stop. The transcription is then
pasted (or typed) into the window that has keyboard focus. Logs: config directory / dictate.log.
";

enum Action {
    Run,
    Check,
    ListDevices,
    Transcribe(PathBuf),
    InitConfig,
    Help,
}

#[derive(Default)]
struct Cli {
    config: Option<PathBuf>,
    models_dir: Option<String>,
    language: Option<String>,
    hotkey: Option<String>,
    output: Option<String>,
    action: Option<Action>,
}

fn parse_args(args: &[String]) -> Result<Cli> {
    let mut cli = Cli::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let mut take_value = |name: &str| -> Result<String> {
            i += 1;
            args.get(i)
                .cloned()
                .with_context(|| format!("{name} needs a value"))
        };
        match arg {
            "-h" | "--help" => cli.action = Some(Action::Help),
            "--check" => cli.action = Some(Action::Check),
            "--list-devices" => cli.action = Some(Action::ListDevices),
            "--init-config" => cli.action = Some(Action::InitConfig),
            "--transcribe" => {
                let path = take_value("--transcribe")?;
                cli.action = Some(Action::Transcribe(PathBuf::from(path)));
            }
            "--config" => cli.config = Some(PathBuf::from(take_value("--config")?)),
            "--models-dir" => cli.models_dir = Some(take_value("--models-dir")?),
            "--language" => cli.language = Some(take_value("--language")?),
            "--hotkey" => cli.hotkey = Some(take_value("--hotkey")?),
            "--output" => cli.output = Some(take_value("--output")?),
            other => bail!("unknown argument {other:?} (try --help)"),
        }
        i += 1;
    }
    Ok(cli)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(err) = run(&args) {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

fn run(args: &[String]) -> Result<()> {
    let cli = parse_args(args)?;
    let action = cli.action.unwrap_or(Action::Run);
    if matches!(action, Action::Help) {
        print!("{USAGE}");
        return Ok(());
    }
    if matches!(action, Action::ListDevices) {
        return audio::list_devices();
    }

    let (mut cfg, cfg_path) = Config::load(cli.config.as_deref())?;
    if let Some(v) = cli.models_dir {
        cfg.models_dir = Some(v);
    }
    if let Some(v) = cli.language {
        cfg.language = v;
    }
    if let Some(v) = cli.hotkey {
        cfg.hotkey = v;
    }
    if let Some(v) = cli.output {
        cfg.output = v;
    }
    cfg.normalize()?;

    let log_path = cfg_path
        .parent()
        .map(|p| p.join("dictate.log"))
        .unwrap_or_else(|| PathBuf::from("dictate.log"));
    logging::init(Some(&log_path));
    log::info!("tinyasr-dictate starting (config: {})", cfg_path.display());

    if matches!(action, Action::InitConfig) {
        println!("{}", cfg_path.display());
        return Ok(());
    }

    // Validate the hotkey before spending time loading models.
    let hotkey: HotKey = cfg
        .hotkey
        .parse()
        .with_context(|| format!("invalid hotkey {:?}", cfg.hotkey))?;

    let mut store = ModelStore::new(&cfg)?;
    log::info!("language: {}", cfg.language);
    log::info!("models directory: {}", store.models_dir().display());
    log::info!("cache directory: {}", store.cache_dir().display());

    match action {
        Action::Check => {
            store.preload_all()?;
            println!("{}", store.describe());
            println!("config:     {}", cfg_path.display());
            println!("hotkey:     {} (parsed ok)", hotkey);
            println!("output:     {}", cfg.output);
            match audio::Recorder::start() {
                Ok(rec) => {
                    let (_, rate, name) = rec.stop();
                    println!("microphone: {name} ({rate} Hz) — recording works");
                }
                Err(err) => println!("microphone: WARNING: {err:#}"),
            }
            println!("models, config and hotkey checks passed");
            Ok(())
        }
        Action::Transcribe(path) => {
            let pcm = wav::read_wav_16k(&path)?;
            let secs = pcm.len() as f32 / tinyasr::SAMPLE_RATE as f32;
            log::info!("transcribing {} ({secs:.1}s)", path.display());
            match store.transcribe(&pcm)? {
                Some((lang, text)) => {
                    println!("[{lang}] {text}");
                    Ok(())
                }
                None => {
                    println!("(no speech recognized)");
                    Ok(())
                }
            }
        }
        Action::Run => run_daemon(cfg, store, hotkey),
        Action::Help | Action::ListDevices | Action::InitConfig => unreachable!(),
    }
}

fn run_daemon(cfg: Config, mut store: ModelStore, hotkey: HotKey) -> Result<()> {
    if cfg.preload {
        log::info!("loading recognition models...");
        store.preload_all()?;
    }

    let manager = GlobalHotKeyManager::new()
        .context("cannot initialise global hotkeys (on Linux this needs an X11 session)")?;
    manager
        .register(hotkey)
        .with_context(|| format!("cannot register global hotkey {:?} (it may be taken by another app)", cfg.hotkey))?;

    let (job_tx, job_rx) = mpsc::channel::<Vec<f32>>();
    let (res_tx, res_rx) = mpsc::channel::<Result<Option<(String, String)>>>();
    let _worker = std::thread::Builder::new()
        .name("tinyasr-worker".into())
        .spawn(move || {
            for pcm in job_rx {
                let result = store.transcribe(&pcm);
                if res_tx.send(result).is_err() {
                    break;
                }
            }
        })
        .context("cannot spawn recognition thread")?;

    log::info!(
        "ready — press {} to start recording, press it again to stop (output: {})",
        cfg.hotkey,
        cfg.output
    );

    let mut recording: Option<audio::Recorder> = None;
    loop {
        // Wait up to 50 ms for the hotkey, then deliver any finished transcription.
        if let Ok(event) = GlobalHotKeyEvent::receiver().recv_timeout(Duration::from_millis(50)) {
            if event.id() == hotkey.id() && event.state() == HotKeyState::Pressed {
                if let Some(rec) = recording.take() {
                    let (pcm, rate, name) = rec.stop();
                    let secs = pcm.len() as f32 / tinyasr::SAMPLE_RATE as f32;
                    if pcm.is_empty() {
                        log::warn!("no audio captured from {name}");
                    } else {
                        log::info!("recorded {secs:.1}s from {name} ({rate} Hz), recognizing...");
                        if job_tx.send(pcm).is_err() {
                            bail!("recognition thread stopped unexpectedly");
                        }
                    }
                } else {
                    match audio::Recorder::start() {
                        Ok(rec) => {
                            recording = Some(rec);
                            log::info!("recording... press {} again to stop", cfg.hotkey);
                        }
                        Err(err) => log::error!("cannot start recording: {err:#}"),
                    }
                }
            }
        }

        while let Ok(result) = res_rx.try_recv() {
            match result {
                Ok(Some((lang, text))) => {
                    log::info!("[{lang}] {text}");
                    if let Err(err) = output::insert_text(&text, &cfg.output, cfg.restore_clipboard) {
                        log::error!("cannot insert text: {err:#}");
                    }
                }
                Ok(None) => log::info!("no speech recognized"),
                Err(err) => log::error!("recognition failed: {err:#}"),
            }
        }
    }
}
