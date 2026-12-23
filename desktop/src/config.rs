use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Languages this slim build ships models for (English and Russian share `en-ru-uk.tzf`).
pub const SUPPORTED_LANGS: &[&str] = &["fa", "ar", "ru", "en"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// "auto" (tinylid detects one of fa/ar/ru/en) or a fixed language code.
    pub language: String,
    /// Global shortcut that toggles recording, e.g. "Ctrl+Alt+Space".
    pub hotkey: String,
    /// "paste" = clipboard + Ctrl+V (recommended for Persian / Arabic), "type" = simulated key presses.
    pub output: String,
    /// Directory containing the `.tzf.gz` / `.onnx.gz` / `.tpar.gz` / `.bin.gz` files (repo's `models/`).
    pub models_dir: Option<String>,
    /// Where `.gz` models are unpacked and cached (default: OS cache dir).
    pub cache_dir: Option<String>,
    /// Load all kept recognizers at startup so the first dictation has no loading delay (uses ~100 MB RAM).
    pub preload: bool,
    /// Beam width of the full-context pass (tinyasr default: 4).
    pub beam: usize,
    /// Number of worker threads for tinyasr (0 or default: up to 4).
    pub threads: usize,
    /// Put the previous clipboard text back after pasting (when output = "paste").
    pub restore_clipboard: bool,
    /// Optional hotword phrases passed to tinyasr context biasing.
    pub hotwords: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: "auto".into(),
            hotkey: "Ctrl+Alt+Space".into(),
            output: "paste".into(),
            models_dir: None,
            cache_dir: None,
            preload: true,
            beam: tinyasr::DEFAULT_BEAM,
            threads: 4,
            restore_clipboard: true,
            hotwords: Vec::new(),
        }
    }
}

pub fn default_config_path() -> Result<PathBuf> {
    let dir = dirs::config_dir().context("cannot find the user config directory")?;
    Ok(dir.join("tinyasr-dictate").join("config.toml"))
}

impl Config {
    /// Load the TOML config, creating a default one on first run. Returns the config and the path used.
    pub fn load(explicit: Option<&Path>) -> Result<(Self, PathBuf)> {
        let path = match explicit {
            Some(p) => p.to_path_buf(),
            None => default_config_path()?,
        };
        let mut cfg = if path.exists() {
            let text = fs::read_to_string(&path)
                .with_context(|| format!("cannot read config {}", path.display()))?;
            toml::from_str::<Config>(&text)
                .with_context(|| format!("invalid config {}", path.display()))?
        } else {
            let cfg = Config::default();
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("cannot create {}", parent.display()))?;
            }
            let header = "\
# tinyasr-dictate configuration
# language: auto | fa | ar | ru | en
# hotkey:   global shortcut that starts/stops recording (e.g. Ctrl+Alt+Space or F9)
# output:   paste (clipboard + Ctrl+V, best for Persian/Arabic) | type
";
            let text = format!("{header}{}", toml::to_string_pretty(&cfg)?);
            fs::write(&path, text)
                .with_context(|| format!("cannot write {}", path.display()))?;
            eprintln!("Created default config at {}", path.display());
            cfg
        };
        cfg.normalize()?;
        Ok((cfg, path))
    }

    pub fn normalize(&mut self) -> Result<()> {
        self.language = match self.language.trim().to_ascii_lowercase().as_str() {
            "" | "auto" | "detect" => "auto".into(),
            "fa" | "persian" | "farsi" => "fa".into(),
            "ar" | "arabic" => "ar".into(),
            "ru" | "russian" => "ru".into(),
            "en" | "english" => "en".into(),
            other => bail!("unsupported language {other:?}; use auto, fa, ar, ru or en"),
        };
        self.hotkey = self.hotkey.trim().to_string();
        if self.hotkey.is_empty() {
            bail!("hotkey must not be empty");
        }
        self.output = self.output.trim().to_ascii_lowercase();
        if self.output != "paste" && self.output != "type" {
            bail!("output must be \"paste\" or \"type\" (got {:?})", self.output);
        }
        if self.beam == 0 {
            self.beam = tinyasr::DEFAULT_BEAM;
        }
        if self.threads == 0 {
            self.threads = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
                .min(4);
        }
        self.threads = self.threads.min(16);
        Ok(())
    }
}
