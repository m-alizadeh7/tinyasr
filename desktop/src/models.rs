use crate::config::{Config, SUPPORTED_LANGS};
use anyhow::{Context, Result, anyhow, bail};
use flate2::read::GzDecoder;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use tinyasr::lid;
use tinyasr::{Models, Transcription};

const ASR_FA: &str = "fa.tzf";
const ASR_AR: &str = "ar.tzf";
const ASR_EN_RU: &str = "en-ru-uk.tzf";
const VAD: &str = "silero_vad.onnx";
const PARA: &str = "tinypar.tpar";
const LID: &str = "tinylid.bin";

/// Which recognizer file holds `lang`. `en-ru-uk.tzf` is the only model with English and Russian; its Ukrainian
/// weights are left unused by this app (the page exposes only fa/ar/ru/en).
pub fn model_file_for(lang: &str) -> &'static str {
    match lang {
        "fa" => ASR_FA,
        "ar" => ASR_AR,
        "en" | "ru" | "uk" => ASR_EN_RU,
        _ => ASR_EN_RU,
    }
}

fn looks_like_models_dir(dir: &Path) -> bool {
    dir.join(ASR_FA).is_file()
        || dir.join(format!("{ASR_FA}.gz")).is_file()
        || dir.join(ASR_AR).is_file()
        || dir.join(format!("{ASR_AR}.gz")).is_file()
}

/// Find the directory with the model files: config override, `TINYASR_MODELS_DIR`, next to the executable, the
/// current directory, or the repository's `models/` during development.
pub fn find_models_dir(explicit: Option<&str>) -> Result<PathBuf> {
    if let Some(p) = explicit {
        let path = PathBuf::from(p);
        if looks_like_models_dir(&path) {
            return Ok(path);
        }
        bail!("models_dir {:?} does not contain the expected model files (e.g. fa.tzf.gz)", path);
    }
    if let Some(p) = std::env::var_os("TINYASR_MODELS_DIR") {
        let path = PathBuf::from(p);
        if looks_like_models_dir(&path) {
            return Ok(path);
        }
        bail!("TINYASR_MODELS_DIR={:?} does not contain the expected model files", path);
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("models"));
            if let Some(parent) = dir.parent() {
                candidates.push(parent.join("models"));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("models"));
        if let Some(parent) = cwd.parent() {
            candidates.push(parent.join("models"));
        }
    }
    // Running `cargo run` from desktop/ in a checkout: repository root is the parent of this crate.
    let manifest_parent = Path::new(env!("CARGO_MANIFEST_DIR")).parent().map(|p| p.join("models"));
    if let Some(p) = manifest_parent {
        candidates.push(p);
    }

    for dir in &candidates {
        if looks_like_models_dir(dir) {
            return Ok(dir.clone());
        }
    }
    let tried = candidates
        .iter()
        .map(|p| format!("  {}", p.display()))
        .collect::<Vec<_>>()
        .join("\n");
    bail!(
        "no models directory found. Put the kept model files in one of these, or set models_dir in config.toml:\n{tried}"
    );
}

fn resolve_cache_dir(cfg: &Config) -> Result<PathBuf> {
    if let Some(p) = &cfg.cache_dir {
        return Ok(PathBuf::from(p));
    }
    let base = dirs::cache_dir().context("cannot find the user cache directory")?;
    Ok(base.join("tinyasr-dictate").join("models"))
}

/// Return an uncompressed path for `name` (e.g. `fa.tzf`): the plain file if present in `models_dir`, otherwise
/// `models_dir/name.gz` unpacked into `cache_dir/name` (re-unpacked when the `.gz` is newer).
fn ensure_file(models_dir: &Path, cache_dir: &Path, name: &str) -> Result<PathBuf> {
    let plain = models_dir.join(name);
    if plain.is_file() {
        return Ok(plain);
    }
    let gz = models_dir.join(format!("{name}.gz"));
    if !gz.is_file() {
        bail!("missing model file {} (or {}.gz)", plain.display(), plain.display());
    }
    fs::create_dir_all(cache_dir)
        .with_context(|| format!("cannot create cache dir {}", cache_dir.display()))?;
    let dest = cache_dir.join(name);
    let fresh = match (dest.metadata(), gz.metadata()) {
        (Ok(dm), Ok(gm)) => {
            let dest_ok = dm.len() > 0
                && match (dm.modified().ok(), gm.modified().ok()) {
                    (Some(d), Some(g)) => d >= g,
                    _ => false,
                };
            dest_ok
        }
        _ => false,
    };
    if !fresh {
        let tmp = cache_dir.join(format!("{name}.tmp"));
        let mut src = GzDecoder::new(
            File::open(&gz).with_context(|| format!("cannot open {}", gz.display()))?,
        );
        let mut out = File::create(&tmp)
            .with_context(|| format!("cannot create {}", tmp.display()))?;
        let _ = io::copy(&mut src, &mut out)
            .with_context(|| format!("cannot unpack {}", gz.display()))?;
        drop(out);
        if dest.exists() {
            let _ = fs::remove_file(&dest);
        }
        fs::rename(&tmp, &dest)
            .with_context(|| format!("cannot move {} to {}", tmp.display(), dest.display()))?;
    }
    Ok(dest)
}

fn ensure_optional_file(models_dir: &Path, cache_dir: &Path, name: &str) -> Result<Option<PathBuf>> {
    if !models_dir.join(name).is_file() && !models_dir.join(format!("{name}.gz")).is_file() {
        return Ok(None);
    }
    ensure_file(models_dir, cache_dir, name).map(Some)
}

pub struct ModelStore {
    language: String,
    beam: usize,
    threads: usize,
    hotwords: Vec<String>,
    models_dir: PathBuf,
    cache_dir: PathBuf,
    vad_path: PathBuf,
    para_path: Option<PathBuf>,
    lid: Option<lid::Model>,
    asr: HashMap<String, Models>, // keyed by model file name
}

impl ModelStore {
    pub fn new(cfg: &Config) -> Result<Self> {
        let models_dir = find_models_dir(cfg.models_dir.as_deref())?;
        let cache_dir = resolve_cache_dir(cfg)?;
        fs::create_dir_all(&cache_dir)
            .with_context(|| format!("cannot create cache dir {}", cache_dir.display()))?;

        let vad_path = ensure_file(&models_dir, &cache_dir, VAD)?;
        let para_path = ensure_optional_file(&models_dir, &cache_dir, PARA)?;

        let mut lid = None;
        if cfg.language == "auto" {
            let lid_path = ensure_file(&models_dir, &cache_dir, LID)?;
            let mut model = lid::Model::from_file(&lid_path)
                .map_err(|e| anyhow!("cannot load {}: {e}", lid_path.display()))?;
            let vad_bytes = fs::read(&vad_path)
                .with_context(|| format!("cannot read {}", vad_path.display()))?;
            model
                .set_vad(&vad_bytes)
                .map_err(|e| anyhow!("cannot initialise Silero VAD for tinylid: {e}"))?;
            model.set_threads(cfg.threads);
            lid = Some(model);
        }

        let mut store = Self {
            language: cfg.language.clone(),
            beam: cfg.beam,
            threads: cfg.threads,
            hotwords: cfg.hotwords.clone(),
            models_dir,
            cache_dir,
            vad_path,
            para_path,
            lid,
            asr: HashMap::new(),
        };
        if store.language != "auto" {
            // Fail early (and keep the first utterance instant) for a fixed language.
            let lang = store.language.clone();
            store.load_model(&lang)?;
        }
        Ok(store)
    }

    fn load_model(&mut self, lang: &str) -> Result<()> {
        let file = model_file_for(lang);
        if self.asr.contains_key(file) {
            return Ok(());
        }
        let path = ensure_file(&self.models_dir, &self.cache_dir, file)?;
        log::info!("loading {} ...", path.display());
        let started = SystemTime::now();
        let mut models = Models::load_file(&path, &self.vad_path)
            .map_err(|e| anyhow!("cannot load {}: {e}", path.display()))?;
        if let Some(para) = &self.para_path {
            if let Err(e) = models.set_para_file(Some(para)) {
                log::warn!("tinypar formatting disabled: {e}");
            }
        }
        models.set_threads(self.threads);
        if let Ok(elapsed) = started.elapsed() {
            log::info!(
                "loaded {file} in {:.2}s, languages: {:?}",
                elapsed.as_secs_f32(),
                models.langs()
            );
        }
        self.asr.insert(file.to_string(), models);
        Ok(())
    }

    pub fn models_dir(&self) -> &Path {
        &self.models_dir
    }

    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    /// Make sure every kept recognizer file can be loaded (used by `--check`).
    pub fn preload_all(&mut self) -> Result<()> {
        for lang in SUPPORTED_LANGS {
            self.load_model(lang)?;
        }
        Ok(())
    }

    pub fn describe(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("models dir: {}\n", self.models_dir.display()));
        out.push_str(&format!("cache dir:  {}\n", self.cache_dir.display()));
        out.push_str(&format!(
            "language:   {}\n",
            if self.language == "auto" { "auto (fa/ar/ru/en via tinylid)" } else { &self.language }
        ));
        out.push_str(&format!(
            "loaded ASR models: {:?}\n",
            self.asr.keys().collect::<Vec<_>>()
        ));
        out
    }

    /// Detect the language (when configured as auto) and transcribe 16 kHz mono f32 audio.
    /// Returns `(language_code, text)`, or `None` when there was no speech / no words.
    pub fn transcribe(&mut self, pcm: &[f32]) -> Result<Option<(String, String)>> {
        if pcm.len() < (tinyasr::SAMPLE_RATE as usize) / 4 {
            log::info!("audio too short ({:.2}s), ignored", pcm.len() as f32 / tinyasr::SAMPLE_RATE as f32);
            return Ok(None);
        }
        let lang = if self.language == "auto" {
            let lid = self.lid.as_ref().context("tinylid is not loaded")?;
            match lid.detect(pcm, SUPPORTED_LANGS) {
                Some((lang, p)) => {
                    log::info!("tinylid: {lang} (p = {p:.2})");
                    lang
                }
                None => {
                    log::info!("no speech detected");
                    return Ok(None);
                }
            }
        } else {
            self.language.clone()
        };
        self.load_model(&lang)?;
        let file = model_file_for(&lang);
        let models = self
            .asr
            .get_mut(file)
            .ok_or_else(|| anyhow!("model {file} was not loaded"))?;
        let mut t = Transcription::new(models, &lang, self.beam).map_err(|e| anyhow!(e))?;
        if !self.hotwords.is_empty() {
            let refs: Vec<&str> = self.hotwords.iter().map(String::as_str).collect();
            t.set_context_phrases(&refs, 0.0);
        }
        t.push(pcm);
        t.finish();
        let mut out = String::new();
        let mut first = true;
        for chunk in &mut t {
            for w in chunk {
                if w.text == "\n" || w.text == "\n\n" {
                    out.push_str(&w.text);
                    first = true;
                    continue;
                }
                if !first && !w.join && !out.ends_with('\n') {
                    out.push(' ');
                }
                out.push_str(&w.text);
                first = false;
            }
        }
        let out = out.trim().to_string();
        if out.is_empty() {
            Ok(None)
        } else {
            Ok(Some((lang, out)))
        }
    }
}
