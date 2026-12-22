//! Engine initialization (model loading, dictionary setup)

use std::sync::{Arc, Mutex, mpsc};

use anyhow::{Context, Result};
use karukan_engine::ModelSource;
use tracing::debug;

use crate::config::settings::{LearningSettings, StrategyMode};

use super::*;

/// Process-global cache of the merged user dictionary.
///
/// The merged dictionary (potentially several large TSVs) takes seconds to
/// load and merge. Karukan creates one engine per input context; without
/// this cache, every new context (window/field switch) re-read and
/// re-merged all dictionaries. Replaced when the dictionaries are reloaded
/// (`reload_user_dictionaries`).
static USER_DICT_CACHE: Mutex<Option<Arc<Dictionary>>> = Mutex::new(None);

/// Load and merge every file in the user dictionary directory. `None` when
/// there is no dictionary to use.
fn load_user_dictionaries() -> Option<Arc<Dictionary>> {
    let Some(dir) = Settings::user_dict_dir() else {
        debug!("Could not determine user dictionary directory");
        return None;
    };

    if !dir.exists() {
        debug!(
            "User dictionary directory {:?} does not exist, skipping",
            dir
        );
        return None;
    }

    let Ok(entries) = std::fs::read_dir(&dir) else {
        debug!("Failed to read user dictionary directory {:?}", dir);
        return None;
    };
    let mut paths: Vec<std::path::PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();

    // Sort for deterministic load order (alphabetical)
    paths.sort();

    let mut dicts = Vec::new();
    for path in &paths {
        match Dictionary::load_auto(path) {
            Ok(dict) => {
                debug!("User dictionary loaded from {:?}", path);
                dicts.push(dict);
            }
            Err(e) => {
                debug!("Failed to load user dictionary from {:?}: {}", path, e);
            }
        }
    }

    match Dictionary::merge(dicts) {
        Ok(merged) => {
            debug!(
                "User dictionaries merged ({} files from {:?})",
                paths.len(),
                dir
            );
            merged.map(Arc::new)
        }
        Err(e) => {
            debug!("Failed to merge user dictionaries: {}", e);
            None
        }
    }
}

/// Converters produced by the background model-loading thread, handed to the
/// engine through the `model_loading` channel.
pub(super) struct LoadedConverters {
    pub kanji: KanaKanjiConverter,
    pub light_kanji: Option<KanaKanjiConverter>,
}

/// A `[models]` key with the source it resolved to; the key is the name
/// the UI shows for the model.
type NamedSource = (String, ModelSource);

/// Load `source` as the converter shown as `name`, optionally setting the
/// thread count.
fn create_converter((name, source): &NamedSource, n_threads: u32) -> Result<KanaKanjiConverter> {
    let mut converter = KanaKanjiConverter::from_source(source, name)
        .with_context(|| format!("failed to load model '{name}'"))?;
    if n_threads > 0 {
        converter.set_n_threads(n_threads);
    }
    Ok(converter)
}

/// Load the conversion models. Runs on the background loading thread — it
/// may block on a model download, which must stay off the key-event thread.
/// A light-model failure is non-fatal (beam search is simply unavailable).
fn load_converters(
    main: NamedSource,
    light: Option<NamedSource>,
    n_threads: u32,
) -> Result<LoadedConverters> {
    let kanji = create_converter(&main, n_threads)?;
    tracing::info!("Main model loaded: {}", kanji.model_display_name());

    let light_kanji = light.and_then(|source| match create_converter(&source, n_threads) {
        Ok(converter) => {
            tracing::info!("Beam model loaded: {}", converter.model_display_name());
            Some(converter)
        }
        Err(e) => {
            tracing::warn!("Failed to initialize beam model: {e:#}");
            None
        }
    });
    Ok(LoadedConverters { kanji, light_kanji })
}

impl InputMethodEngine {
    /// Full engine initialization from user settings: system dictionary,
    /// user dictionaries, learning cache, and conversion models according
    /// to the configured strategy.
    ///
    /// Shared by the fcitx5 FFI (`karukan_engine_init`) and the stdio
    /// JSON-RPC server (`init` method). Dictionaries and the learning cache
    /// load synchronously (local files, fast); the models load on a
    /// background thread because resolving them can touch the network.
    /// Until they arrive (or if loading fails) the engine runs with what it
    /// has: romaji conversion, dictionaries, learning cache, rewriters.
    pub fn init_from_settings(&mut self, settings: &Settings) -> Result<()> {
        tracing::info!(
            "Karukan {} init: model={:?}, light_model={:?}, strategy={:?}",
            karukan_engine::VERSION,
            settings.conversion.model,
            settings.conversion.light_model,
            settings.conversion.strategy,
        );

        self.init_system_dictionary(settings.conversion.dict_path.as_deref());
        self.init_user_dictionaries();
        self.apply_learning(&settings.learning);

        self.spawn_model_loading(settings);
        Ok(())
    }

    /// Load the conversion models on a background thread; never blocks.
    ///
    /// The result arrives through the `model_loading` channel and is
    /// installed by `poll_loaded_models` on the next key event. A failure is
    /// logged on the loader thread and surfaces here only as a disconnected
    /// channel: the engine keeps running without a model.
    fn spawn_model_loading(&mut self, settings: &Settings) {
        if self.converters.kanji.is_some() || self.model_loading.is_some() {
            return;
        }

        let conv = &settings.conversion;
        // Light runs the light model alone in the main slot; only Adaptive
        // keeps a separate light model for beam search.
        let (main_key, light_key) = match conv.strategy {
            StrategyMode::Light => (&conv.light_model, None),
            StrategyMode::Main => (&conv.model, None),
            StrategyMode::Adaptive => (&conv.model, Some(&conv.light_model)),
        };
        let named = |key: &String| settings.model_source(key).map(|s| (key.clone(), s));
        let main = match named(main_key) {
            Ok(source) => source,
            Err(e) => {
                tracing::error!("invalid model settings, continuing without model: {e:#}");
                return;
            }
        };
        let light = light_key.and_then(|key| {
            named(key)
                .inspect_err(|e| {
                    tracing::warn!("invalid light_model settings, beam search unavailable: {e:#}")
                })
                .ok()
        });
        let n_threads = conv.n_threads;

        let (tx, rx) = mpsc::channel();
        self.model_loading = Some(rx);
        let spawned = std::thread::Builder::new()
            .name("karukan-model-load".to_string())
            .spawn(move || {
                match load_converters(main, light, n_threads) {
                    // A dead receiver just means the engine was dropped.
                    Ok(loaded) => drop(tx.send(loaded)),
                    Err(e) => {
                        tracing::error!("model loading failed, continuing without model: {e:#}");
                    }
                }
            });
        if let Err(e) = spawned {
            tracing::error!("failed to spawn model loading thread: {e}");
            self.model_loading = None;
        }
    }

    /// Install converters the background loader has finished. Non-blocking;
    /// called at the top of `process_key`. A disconnected channel means the
    /// loader failed (already logged) — clear it so `model_name` stops
    /// reporting "loading".
    pub(super) fn poll_loaded_models(&mut self) {
        let Some(rx) = &self.model_loading else {
            return;
        };
        match rx.try_recv() {
            Ok(loaded) => {
                self.converters.kanji = Some(loaded.kanji);
                self.converters.light_kanji = loaded.light_kanji;
                self.model_loading = None;
                tracing::info!("Karukan init complete: {}", self.model_name());
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.model_loading = None;
            }
        }
    }

    /// Initialize the system dictionary for candidate lookup
    ///
    /// Uses `dict_path` from settings if specified, otherwise defaults to `data_dir/dict.bin`.
    /// If the file doesn't exist, the engine continues without a dictionary.
    pub fn init_system_dictionary(&mut self, dict_path: Option<&str>) {
        if self.dicts.system.is_some() {
            return;
        }

        let path = if let Some(p) = dict_path {
            std::path::PathBuf::from(p)
        } else if let Some(data_dir) = Settings::data_dir() {
            data_dir.join("dict.bin")
        } else {
            debug!("Could not determine data directory for system dictionary");
            return;
        };

        if !path.exists() {
            debug!("System dictionary not found at {:?}, skipping", path);
            return;
        }

        match Dictionary::load(&path) {
            Ok(dict) => {
                debug!("System dictionary loaded from {:?}", path);
                self.dicts.system = Some(Arc::new(dict));
            }
            Err(e) => {
                debug!("Failed to load system dictionary from {:?}: {}", path, e);
            }
        }
    }

    /// 学習のオン/オフを設定に合わせる。オフにすると、それまでの学習を保存して
    /// から手放すので、履歴は候補に出ず、記録もされない。オンに戻すと保存した
    /// 履歴を読み込む。
    pub fn apply_learning(&mut self, settings: &LearningSettings) {
        if settings.enabled {
            self.init_learning_cache(true, settings.limits());
        } else {
            self.save_learning();
            self.learning = None;
        }
    }

    /// Initialize the learning cache from disk.
    ///
    /// Loads `~/.local/share/karukan-im/learning.tsv` if it exists.
    /// If the file doesn't exist, creates an empty in-memory cache.
    /// `config.max_surface_chars` caps the surface length `record` accepts;
    /// entries already on disk are loaded regardless (they can be removed
    /// with Ctrl+Delete or by eviction).
    pub fn init_learning_cache(&mut self, enabled: bool, config: LearningConfig) {
        if !enabled || self.learning.is_some() {
            return;
        }

        let cache = match Settings::learning_file() {
            Some(path) if path.exists() => match LearningCache::load(&path, config) {
                Ok(cache) => {
                    debug!(
                        "Learning cache loaded from {:?} ({} entries)",
                        path,
                        cache.entry_count()
                    );
                    cache
                }
                Err(e) => {
                    debug!("Failed to load learning cache from {:?}: {}", path, e);
                    LearningCache::new(config)
                }
            },
            Some(path) => {
                debug!("Learning cache not found at {:?}, starting empty", path);
                LearningCache::new(config)
            }
            None => {
                debug!("Could not determine learning cache path");
                LearningCache::new(config)
            }
        };
        self.learning = Some(cache);
    }

    /// Initialize user dictionaries by scanning the user dictionary directory.
    ///
    /// All files in the directory are loaded with `Dictionary::load_auto()`
    /// (auto-detects KRKN binary or Mozc TSV). Files are loaded in sorted
    /// order; earlier files have higher priority after merging.
    ///
    /// Default directory: `~/.local/share/karukan-im/user_dicts/`
    pub fn init_user_dictionaries(&mut self) {
        if self.dicts.user.is_some() {
            return;
        }

        let mut cache = USER_DICT_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if cache.is_some() {
            debug!("User dictionaries resolved from process-level cache (no reload)");
        } else {
            *cache = load_user_dictionaries();
        }
        self.dicts.user = cache.clone();
    }

    /// 辞書ファイルが書き換えられたあとに、ユーザー辞書を読み直す。
    ///
    /// 大きな辞書があると統合に数秒かかるので、モデルと同じく別スレッドで
    /// 読み、`poll_reloaded_user_dictionaries` が次のキー入力で差し替える。
    /// それまでは今の辞書のまま変換する。読み直しの途中でもう一度呼ばれた
    /// ときは、後から始めたほうの結果だけを使う。
    pub fn reload_user_dictionaries(&mut self) {
        let (tx, rx) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("karukan-user-dict-load".to_string())
            // 受け手がいないのは、エンジンが破棄されたか、次の読み直しが始まったとき
            .spawn(move || drop(tx.send(load_user_dictionaries())));
        match spawned {
            Ok(_) => self.user_dict_loading = Some(rx),
            Err(e) => tracing::error!("failed to spawn user dictionary loading thread: {e}"),
        }
    }

    /// 読み直しが終わったユーザー辞書に差し替える。待たない。
    pub(super) fn poll_reloaded_user_dictionaries(&mut self) {
        let Some(rx) = &self.user_dict_loading else {
            return;
        };
        match rx.try_recv() {
            Ok(dict) => {
                *USER_DICT_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = dict.clone();
                self.dicts.user = dict;
                self.user_dict_loading = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.user_dict_loading = None,
        }
    }
}
