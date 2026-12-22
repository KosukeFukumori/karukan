//! The user dictionary's words in the model's answers
//! (`[conversion] user_word_min_chars`): live conversion, the candidate
//! list, and what is left alone.

use super::*;

/// Engine with live conversion on, no model (the conversion cache stands
/// in for it), and registered words put into answers from `min_chars`
/// reading chars up. The user dictionary registers Rust, ♥, Wi-Fi and ※;
/// the system dictionary has the words the answers are lined up by.
fn engine_with_user_words(min_chars: usize) -> InputMethodEngine {
    let mut engine = InputMethodEngine::with_config(EngineConfig {
        user_word_min_chars: min_chars,
        ..EngineConfig::default()
    });
    engine.converters.kanji = None;
    engine.live.enabled = true;
    engine.dicts.user = Some(std::sync::Arc::new(dict_from_json(
        r#"[
        {"reading":"らすと","candidates":[{"surface":"Rust","score":1.0}]},
        {"reading":"はあと","candidates":[{"surface":"♥","score":1.0}]},
        {"reading":"わいふぁい","candidates":[{"surface":"Wi-Fi","score":1.0}]},
        {"reading":"こめ","candidates":[{"surface":"※","score":1.0}]}
    ]"#,
    )));
    engine.dicts.system = Some(std::sync::Arc::new(dict_from_json(
        r#"[
        {"reading":"らすと","candidates":[{"surface":"ラスト","score":1.0}]},
        {"reading":"まなぶ","candidates":[{"surface":"学ぶ","score":1.0}]},
        {"reading":"いらすと","candidates":[{"surface":"イラスト","score":1.0}]},
        {"reading":"かく","candidates":[{"surface":"書く","score":1.0}]},
        {"reading":"こめ","candidates":[{"surface":"米","score":1.0}]},
        {"reading":"たべる","candidates":[{"surface":"食べる","score":1.0}]},
        {"reading":"つかう","candidates":[{"surface":"使う","score":1.0}]}
    ]"#,
    )));
    engine
}

fn preedit_text(engine: &InputMethodEngine) -> String {
    engine.preedit().unwrap().text().to_string()
}

/// The text a key committed, if it committed any.
fn committed(result: &EngineResult) -> Option<String> {
    result.actions.iter().find_map(|a| match a {
        EngineAction::Commit(text) => Some(text.clone()),
        _ => None,
    })
}

/// The texts of the candidate list on screen.
fn candidate_texts(engine: &InputMethodEngine) -> Vec<String> {
    engine
        .candidates()
        .unwrap()
        .candidates()
        .iter()
        .map(|c| c.text.clone())
        .collect()
}

#[test]
fn live_conversion_shows_a_registered_word_inside_a_sentence() {
    let mut engine = engine_with_user_words(3);
    seed_model_cache(&mut engine, "ラストヲマナブ", "", &["ラストを学ぶ"]);
    type_keys(&mut engine, "rasutowomanabu");
    assert_eq!(preedit_text(&engine), "Rustを学ぶ");

    // Enter commits what is shown.
    let result = engine.process_key(&press_key(Keysym::RETURN));
    assert_eq!(committed(&result).as_deref(), Some("Rustを学ぶ"));
}

#[test]
fn live_conversion_shows_a_registered_word_typed_alone() {
    let mut engine = engine_with_user_words(3);
    seed_model_cache(&mut engine, "ラスト", "", &["ラスト"]);
    type_keys(&mut engine, "rasuto");
    assert_eq!(preedit_text(&engine), "Rust");
}

#[test]
fn live_conversion_shows_a_registered_word_where_the_model_left_the_kana() {
    // The model's answer is the reading itself, which alone is no
    // suggestion; with a registered word in it, it is one.
    let mut engine = engine_with_user_words(3);
    seed_model_cache(&mut engine, "ハアト", "", &["はあと"]);
    type_keys(&mut engine, "haato");
    assert_eq!(preedit_text(&engine), "♥");

    let mut engine = engine_with_user_words(3);
    seed_model_cache(&mut engine, "アリガトウハアト", "", &["ありがとうはあと"]);
    type_keys(&mut engine, "arigatouhaato");
    assert_eq!(preedit_text(&engine), "ありがとう♥");
    // Space opens on what was shown.
    engine.process_key(&press_key(Keysym::SPACE));
    assert_eq!(preedit_text(&engine), "ありがとう♥");

    // Without the setting the kana stays as typed.
    let mut engine = engine_with_user_words(0);
    seed_model_cache(&mut engine, "アリガトウハアト", "", &["ありがとうはあと"]);
    type_keys(&mut engine, "arigatouhaato");
    assert_eq!(preedit_text(&engine), "ありがとうはあと");
}

#[test]
fn registered_words_stay_out_of_answers_by_default() {
    let mut engine = engine_with_user_words(0);
    seed_model_cache(&mut engine, "ラストヲマナブ", "", &["ラストを学ぶ"]);
    type_keys(&mut engine, "rasutowomanabu");
    assert_eq!(preedit_text(&engine), "ラストを学ぶ");
    // The shipped config leaves it off too.
    let shipped = EngineConfig::from_settings(&crate::config::Settings::default());
    assert_eq!(shipped.user_word_min_chars, 0);
}

#[test]
fn a_word_of_the_answer_is_not_cut_by_a_registered_one() {
    // らすと is in いらすと, and イラスト is a word.
    let mut engine = engine_with_user_words(3);
    seed_model_cache(&mut engine, "イラストヲカク", "", &["イラストを書く"]);
    type_keys(&mut engine, "irasutowokaku");
    assert_eq!(preedit_text(&engine), "イラストを書く");
}

#[test]
fn a_registered_word_with_a_short_reading_is_left_to_the_candidate_list() {
    // こめ is two chars: under the minimum of three.
    let mut engine = engine_with_user_words(3);
    seed_model_cache(&mut engine, "コメヲタベル", "", &["米を食べる"]);
    type_keys(&mut engine, "komewotaberu");
    assert_eq!(preedit_text(&engine), "米を食べる");
}

#[test]
fn the_models_own_answer_follows_the_one_with_the_registered_word() {
    // Live conversion on: Space opens on what was shown, and the model's
    // own answer is the next model row — what the registered word
    // replaced may have been what was meant.
    let mut engine = engine_with_user_words(3);
    seed_model_cache(&mut engine, "ラストヲマナブ", "", &["ラストを学ぶ"]);
    type_keys(&mut engine, "rasutowomanabu");
    engine.process_key(&press_key(Keysym::SPACE));
    assert_eq!(preedit_text(&engine), "Rustを学ぶ");
    let texts = candidate_texts(&engine);
    assert_eq!(texts[0], "Rustを学ぶ");
    assert_eq!(
        texts.iter().filter(|t| *t == "Rustを学ぶ").count(),
        1,
        "texts were: {texts:?}"
    );
    assert!(
        texts.contains(&"ラストを学ぶ".to_string()),
        "texts were: {texts:?}"
    );

    // Live conversion off: nothing was shown before Space, and the list
    // is the same.
    let mut engine = engine_with_user_words(3);
    engine.live.enabled = false;
    seed_model_cache(&mut engine, "ラストヲマナブ", "", &["ラストを学ぶ"]);
    type_keys(&mut engine, "rasutowomanabu");
    engine.process_key(&press_key(Keysym::SPACE));
    let texts = candidate_texts(&engine);
    let with_word = texts.iter().position(|t| t == "Rustを学ぶ");
    let own = texts.iter().position(|t| t == "ラストを学ぶ");
    assert!(
        with_word.is_some() && with_word < own,
        "texts were: {texts:?}"
    );
}

#[test]
fn a_registered_word_keeps_its_spelling_under_the_width_setting() {
    // ASCII symbols come out full-width in kana input, so the model's own
    // Wi-Fi is shown as Wi－Fi.
    let mut engine = engine_with_user_words(0);
    seed_model_cache(&mut engine, "ワイファイヲツカウ", "", &["Wi-Fiを使う"]);
    type_keys(&mut engine, "waifaiwotukau");
    assert_eq!(preedit_text(&engine), "Wi－Fiを使う");

    // A registered word is spelled the way it is registered.
    let mut engine = engine_with_user_words(3);
    seed_model_cache(&mut engine, "ワイファイヲツカウ", "", &["Wi-Fiを使う"]);
    type_keys(&mut engine, "waifaiwotukau");
    assert_eq!(preedit_text(&engine), "Wi-Fiを使う");
    // And still is when Space takes it into the candidate list.
    engine.process_key(&press_key(Keysym::SPACE));
    assert_eq!(preedit_text(&engine), "Wi-Fiを使う");
}

#[test]
fn a_conversion_with_a_registered_word_splits_into_segments() {
    let mut engine = engine_with_user_words(3);
    seed_model_cache(&mut engine, "ラストヲマナブ", "", &["ラストを学ぶ"]);
    type_keys(&mut engine, "rasutowomanabu");
    engine.process_key(&press_key(Keysym::SPACE));
    engine.process_key(&press_ctrl(Keysym::KEY_S));
    assert!(engine.state().is_segmented());
    // The text is what it was; the first segment is the registered word
    // with its particle.
    assert_eq!(preedit_text(&engine), "Rustを学ぶ");
    assert_eq!(engine.candidates().unwrap().selected_text(), Some("Rustを"));
}
