//! Stdio JSON-RPC server wrapping [`InputMethodEngine`].
//!
//! This is the platform-independent core of `karukan-imserver`, the engine
//! process spawned by the macOS (Swift/InputMethodKit) frontend. See
//! [`protocol`] for the wire format.

pub mod protocol;

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::config::Settings;
use crate::config::user_words::{self, UserWord};
use crate::core::candidate::CandidateList;
use crate::core::engine::{EngineAction, EngineConfig, EngineResult, InputMethodEngine};
use crate::core::keycode::{KeyEvent, Keysym};
use crate::core::state::InputState;

use protocol::{
    Action, CandidateItem, InitResult, KeyResult, LearningResult, PROTOCOL_VERSION, PreeditAttr,
    ProcessKeyParams, RemoveUserWordsParams, Request, Response, RpcError, SelectCandidateParams,
    SetLearningParams, StatusResult, SurroundingTextParams, UserWordsResult,
};

/// JSON-RPC dispatcher owning the engine instance.
///
/// One server serves one frontend over one stdin/stdout pair; engine state
/// (Empty → Composing → Conversion) lives here across requests.
pub struct ImServer {
    engine: InputMethodEngine,
    /// エンジンに適用する設定。入力メニューでの切り替えもここに反映する。
    settings: Settings,
    initialized: bool,
}

impl Default for ImServer {
    fn default() -> Self {
        Self::new()
    }
}

impl ImServer {
    /// Create a server with settings loaded from config.toml (or defaults).
    pub fn new() -> Self {
        let settings = Settings::load_or_default();
        Self::with_settings(settings)
    }

    pub fn with_settings(settings: Settings) -> Self {
        let config = EngineConfig::from_settings(&settings);
        Self {
            engine: InputMethodEngine::with_config(config),
            settings,
            initialized: false,
        }
    }

    /// Save the learning cache (called on EOF/shutdown).
    pub fn save_learning(&mut self) {
        self.engine.save_learning();
    }

    /// Handle one request line. Returns the response line to write, or
    /// `None` for notifications (requests without an id).
    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        let request: Request = match serde_json::from_str(line) {
            Ok(req) => req,
            Err(e) => {
                let resp = Response::failure(
                    Value::Null,
                    RpcError::new(RpcError::PARSE_ERROR, format!("parse error: {e}")),
                );
                return Some(serde_json::to_string(&resp).expect("response serialization"));
            }
        };

        let id = request.id.clone();
        let result = self.dispatch(&request.method, request.params);

        let id = id?; // notification: execute but don't respond
        let resp = match result {
            Ok(value) => Response::success(id, value),
            Err(error) => Response::failure(id, error),
        };
        Some(serde_json::to_string(&resp).expect("response serialization"))
    }

    fn dispatch(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        match method {
            "init" => self.handle_init(),
            "process_key" => {
                let params: ProcessKeyParams = parse_params(params)?;
                let event =
                    KeyEvent::new(Keysym(params.keysym), params.modifiers, !params.is_release);
                let result = self.engine.process_key(&event);
                self.key_result(result)
            }
            "select_candidate" => {
                let params: SelectCandidateParams = parse_params(params)?;
                if params.page_index >= CandidateList::DEFAULT_PAGE_SIZE {
                    return Err(RpcError::new(
                        RpcError::INVALID_PARAMS,
                        format!("page_index out of range: {}", params.page_index),
                    ));
                }
                let result = self.engine.select_candidate_on_page(params.page_index);
                self.key_result(result)
            }
            "commit" => {
                let result = self.engine.commit_result();
                self.key_result(result)
            }
            "reset" => {
                self.engine.reset();
                Ok(json!({}))
            }
            "set_surrounding_text" => {
                let params: SurroundingTextParams = parse_params(params)?;
                self.engine
                    .set_surrounding_text_at(&params.text, params.cursor_pos);
                Ok(json!({}))
            }
            "save_learning" => {
                self.engine.save_learning();
                Ok(json!({}))
            }
            "status" => {
                let state = match self.engine.state() {
                    InputState::Empty => "empty",
                    InputState::Composing { .. } => "composing",
                    InputState::Conversion { .. } => "conversion",
                };
                serde_json::to_value(StatusResult {
                    initialized: self.initialized,
                    model_name: self.engine.model_name(),
                    state,
                })
                .map_err(internal_error)
            }
            "set_learning" => {
                let params: SetLearningParams = parse_params(params)?;
                self.handle_set_learning(params.enabled)
            }
            "list_user_words" => list_user_words(),
            "add_user_word" => self.handle_add_user_word(&parse_params(params)?),
            "remove_user_words" => {
                let params: RemoveUserWordsParams = parse_params(params)?;
                self.edit_user_words(|path| {
                    user_words::remove(path, &params.words)
                        .map_err(|e| file_error("単語を削除できませんでした。", e))
                })
            }
            other => Err(RpcError::new(
                RpcError::METHOD_NOT_FOUND,
                format!("method not found: {other}"),
            )),
        }
    }

    fn handle_init(&mut self) -> Result<Value, RpcError> {
        if !self.initialized {
            self.engine
                .init_from_settings(&self.settings)
                .map_err(|e| RpcError::new(RpcError::INIT_FAILED, format!("{e:#}")))?;
            self.initialized = true;
        }
        serde_json::to_value(InitResult {
            protocol_version: PROTOCOL_VERSION,
            engine_version: karukan_engine::VERSION,
            model_name: self.engine.model_name(),
            learning_enabled: self.settings.learning.enabled,
        })
        .map_err(internal_error)
    }

    /// 学習を切り替え、再起動しても続くよう config.toml に書く。書けなかった
    /// ときは切り替えない（画面の表示と次の起動で状態が食い違うため）。
    fn handle_set_learning(&mut self, enabled: bool) -> Result<Value, RpcError> {
        Settings::save_learning_enabled(enabled)
            .map_err(|e| file_error("設定ファイル（config.toml）を変更できませんでした。", e))?;
        self.settings.learning.enabled = enabled;
        // 初期化前なら、このあとの `init` がこの設定で始める
        if self.initialized {
            self.engine.apply_learning(&self.settings.learning);
        }
        serde_json::to_value(LearningResult {
            learning_enabled: enabled,
        })
        .map_err(internal_error)
    }

    /// 登録した語のファイルを `edit` で書き換え、変換に反映して、変更後の
    /// 一覧を返す。
    fn edit_user_words(
        &mut self,
        edit: impl FnOnce(&Path) -> Result<(), RpcError>,
    ) -> Result<Value, RpcError> {
        edit(&user_words_file()?)?;
        if self.initialized {
            self.engine.reload_user_dictionaries();
        }
        list_user_words()
    }

    fn handle_add_user_word(&mut self, input: &UserWord) -> Result<Value, RpcError> {
        let word = UserWord::from_input(&input.reading, &input.surface)
            .map_err(|message| RpcError::new(RpcError::INVALID_PARAMS, message))?;
        self.edit_user_words(|path| match user_words::add(path, &word) {
            Ok(true) => Ok(()),
            Ok(false) => Err(RpcError::new(
                RpcError::INVALID_PARAMS,
                "この単語は登録済みです。",
            )),
            Err(e) => Err(file_error("単語を保存できませんでした。", e)),
        })
    }

    fn key_result(&self, result: EngineResult) -> Result<Value, RpcError> {
        let actions = result.actions.into_iter().map(to_action).collect();
        serde_json::to_value(KeyResult {
            consumed: result.consumed,
            actions,
            conversion_ms: self.engine.last_conversion_ms(),
            process_key_ms: self.engine.last_process_key_ms(),
        })
        .map_err(internal_error)
    }
}

fn parse_params<T: serde::de::DeserializeOwned>(params: Value) -> Result<T, RpcError> {
    serde_json::from_value(params)
        .map_err(|e| RpcError::new(RpcError::INVALID_PARAMS, format!("invalid params: {e}")))
}

fn user_words_file() -> Result<PathBuf, RpcError> {
    user_words::file().ok_or_else(|| {
        RpcError::new(
            RpcError::INTERNAL_ERROR,
            "ユーザー辞書の保存先が見つかりません。",
        )
    })
}

fn list_user_words() -> Result<Value, RpcError> {
    let path = user_words_file()?;
    let words = user_words::list(&path)
        .map_err(|e| file_error("登録した単語を読み込めませんでした。", e))?;
    let imported = user_words::list_imported(&path);
    serde_json::to_value(UserWordsResult {
        words,
        imported: imported.words,
        imported_omitted: imported.omitted,
    })
    .map_err(internal_error)
}

/// ファイル操作の失敗。画面には `message` を出し、原因はログに残す。
fn file_error(message: &str, cause: anyhow::Error) -> RpcError {
    tracing::error!("{message} {cause:#}");
    RpcError::new(RpcError::INTERNAL_ERROR, message)
}

fn internal_error(e: serde_json::Error) -> RpcError {
    RpcError::new(RpcError::INTERNAL_ERROR, format!("internal error: {e}"))
}

fn to_action(action: EngineAction) -> Action {
    use crate::core::preedit::AttributeType;

    match action {
        EngineAction::UpdatePreedit(preedit) => Action::UpdatePreedit {
            caret: preedit.caret(),
            attributes: preedit
                .attributes()
                .iter()
                .map(|a| PreeditAttr {
                    start: a.start,
                    end: a.end,
                    style: match a.attr_type {
                        AttributeType::Underline => "underline",
                        AttributeType::UnderlineDouble => "underline_double",
                        AttributeType::Highlight => "highlight",
                        AttributeType::Reverse => "reverse",
                    },
                })
                .collect(),
            text: preedit.text().to_string(),
        },
        EngineAction::ShowCandidates(list) => Action::ShowCandidates {
            candidates: list
                .page_candidates()
                .iter()
                .map(|c| CandidateItem {
                    text: c.text.clone(),
                    description: c.description.clone().filter(|s| !s.is_empty()),
                })
                .collect(),
            cursor: list.page_cursor(),
            page: list.current_page(),
            total_pages: list.total_pages(),
        },
        EngineAction::HideCandidates => Action::HideCandidates,
        EngineAction::Commit(text) => Action::Commit { text },
        EngineAction::UpdateAuxText(text) => Action::UpdateAux { text },
        EngineAction::HideAuxText => Action::HideAux,
    }
}

#[cfg(test)]
mod tests;
