//! 登録画面から追加した語のファイル。
//!
//! ユーザー辞書ディレクトリに置く Mozc TSV の 1 つで、エンジンからは他の
//! ユーザー辞書と同じように読まれる。画面が書き換えるのはこのファイルだけで、
//! 利用者が自分で置いた辞書は、一覧に出すために読むだけで書き換えない。

use std::collections::HashSet;
use std::fs;
use std::io::{self, BufRead, Read};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use karukan_engine::katakana_to_hiragana;
use serde::{Deserialize, Serialize};

use super::{Settings, replace_file};

/// 辞書はファイル名の順に読まれ、先のものが優先される。登録した語が
/// 取り込んだ辞書より前に出るよう、先頭に並ぶ名前にする。
const FILE_NAME: &str = "00_karukan.txt";

/// 一覧に出す、ほかの辞書の語の上限。数十万語の辞書が置かれていても、一覧を
/// 作る間に入力が止まらないようにする。
const MAX_IMPORTED: usize = 10_000;

const HEADER: &str = "# Karukan の単語登録画面で登録した語\n";

/// 登録した 1 語。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UserWord {
    pub reading: String,
    pub surface: String,
}

impl UserWord {
    /// 画面の入力から登録する語を作る。読みのカタカナはひらがなにする
    /// （変換はひらがなの読みで辞書を引く）。登録できない入力は、画面に
    /// そのまま出せる説明を返す。
    pub fn from_input(reading: &str, surface: &str) -> Result<Self, &'static str> {
        let reading = katakana_to_hiragana(&karukan_engine::kana::half_width_katakana_to_full(
            reading.trim(),
        ));
        let surface = surface.trim().to_string();
        if surface.is_empty() {
            return Err("単語を入力してください。");
        }
        if reading.is_empty() {
            return Err("よみを入力してください。");
        }
        // タブと改行は TSV の区切りなので、書くと別の語になる
        if [&reading, &surface]
            .iter()
            .any(|s| s.contains(char::is_control))
        {
            return Err("タブや改行を含む語は登録できません。");
        }
        // 行頭の # はコメント行として読み飛ばされる
        if reading.starts_with('#') {
            return Err("よみを # で始めることはできません。");
        }
        if reading.contains(is_kanji) {
            return Err("よみに漢字は使えません。ひらがなで入力してください。");
        }
        Ok(Self { reading, surface })
    }

    /// 辞書の 1 行を、エンジンの読み方（`Dictionary::build_from_mozc_tsv`）と
    /// 同じように解釈する。コメントや空行は `None`。
    fn from_line(line: &str) -> Option<Self> {
        let line = line.trim();
        if line.starts_with('#') {
            return None;
        }
        let mut columns = line.split('\t');
        let (reading, surface) = (columns.next()?, columns.next()?);
        if reading.is_empty() || surface.is_empty() {
            return None;
        }
        Some(Self {
            reading: reading.to_string(),
            surface: surface.to_string(),
        })
    }
}

/// 利用者が置いた辞書の 1 語。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportedWord {
    #[serde(flatten)]
    pub word: UserWord,
    /// 語が入っているファイルの名前。
    pub file: String,
}

/// 利用者が置いた辞書の語の一覧。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImportedWords {
    pub words: Vec<ImportedWord>,
    /// 一覧に出していない語があるか（上限を超えた、バイナリ形式の辞書がある）。
    pub omitted: bool,
}

fn is_kanji(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '々' | '〆')
}

/// 登録した語のファイルのパス。
pub fn file() -> Option<PathBuf> {
    Settings::user_dict_dir().map(|dir| dir.join(FILE_NAME))
}

fn read(path: &Path) -> Result<String> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        content => content.with_context(|| format!("failed to read {path:?}")),
    }
}

fn write(path: &Path, content: &str) -> Result<()> {
    replace_file(path, content).with_context(|| format!("failed to write {path:?}"))
}

/// 登録した語を、登録した順に返す。ファイルがなければ空。手で編集されて同じ語が
/// 重なっていても 1 つにする。
pub fn list(path: &Path) -> Result<Vec<UserWord>> {
    let mut seen = HashSet::new();
    Ok(read(path)?
        .lines()
        .filter_map(UserWord::from_line)
        .filter(|word| seen.insert(word.clone()))
        .collect())
}

/// 登録した語のファイル `own` と同じディレクトリにある、ほかの辞書の語を返す。
/// 並びは変換で優先される順（ファイル名の順、ファイルの中では書かれた順）。
pub fn list_imported(own: &Path) -> ImportedWords {
    list_imported_up_to(own, MAX_IMPORTED)
}

fn list_imported_up_to(own: &Path, limit: usize) -> ImportedWords {
    let mut imported = ImportedWords::default();
    let entries = own.parent().and_then(|dir| fs::read_dir(dir).ok());
    let mut paths: Vec<PathBuf> = entries
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path != own && path.is_file())
        .collect();
    paths.sort();

    for path in paths {
        let room = limit - imported.words.len();
        match read_imported(&path, room) {
            Ok((words, omitted)) => {
                imported.words.extend(words);
                imported.omitted |= omitted;
            }
            // エンジンも読み込めないファイル（.DS_Store など）
            Err(e) => tracing::debug!("not a user dictionary: {path:?}: {e}"),
        }
    }
    imported
}

/// 辞書 1 つの語を `room` 語まで読む。2 つ目は、読まずに残した語があるか。
fn read_imported(path: &Path, room: usize) -> io::Result<(Vec<ImportedWord>, bool)> {
    let mut reader = io::BufReader::new(fs::File::open(path)?);
    // バイナリ形式は巨大な辞書のためのもので、読むと入力を待たせる
    if reader.fill_buf()?.starts_with(b"KRKN") {
        return Ok((Vec::new(), true));
    }
    let file = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut seen = HashSet::new();
    let mut words = Vec::new();
    for line in reader.by_ref().lines() {
        let Some(word) = UserWord::from_line(&line?) else {
            continue;
        };
        if seen.contains(&word) {
            continue;
        }
        if words.len() == room {
            return Ok((words, true));
        }
        seen.insert(word.clone());
        words.push(ImportedWord {
            word,
            file: file.clone(),
        });
    }
    Ok((words, false))
}

/// `word` を末尾に足す。既に登録されていれば何もせず `false` を返す。
pub fn add(path: &Path, word: &UserWord) -> Result<bool> {
    let mut content = read(path)?;
    if content
        .lines()
        .any(|line| UserWord::from_line(line).as_ref() == Some(word))
    {
        return Ok(false);
    }
    if content.is_empty() {
        content.push_str(HEADER);
    } else if !content.ends_with('\n') {
        content.push('\n');
    }
    content.push_str(&format!("{}\t{}\t名詞\t\n", word.reading, word.surface));
    write(path, &content)?;
    Ok(true)
}

/// `words` を取り除く。コメントなど、語でない行は残す。
pub fn remove(path: &Path, words: &[UserWord]) -> Result<()> {
    let kept: String = read(path)?
        .lines()
        .filter(|line| UserWord::from_line(line).is_none_or(|word| !words.contains(&word)))
        .map(|line| format!("{line}\n"))
        .collect();
    write(path, &kept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use karukan_engine::Dictionary;

    fn word(reading: &str, surface: &str) -> UserWord {
        UserWord::from_input(reading, surface).unwrap()
    }

    #[test]
    fn test_input_is_normalized() {
        let expected = UserWord {
            reading: "かるかんー".to_string(),
            surface: "karukan IME".to_string(),
        };
        assert_eq!(word(" カルカンー ", " karukan IME "), expected);
        assert_eq!(word("ｶﾙｶﾝｰ", "karukan IME"), expected);
    }

    #[test]
    fn test_unusable_input_is_rejected() {
        for (reading, surface) in [
            ("", "語"),
            ("ご", "  "),
            ("ご\tご", "語"),
            ("ご", "語\n語"),
            ("#ご", "語"),
            ("語", "ご"),
        ] {
            assert!(
                UserWord::from_input(reading, surface).is_err(),
                "{reading:?} {surface:?}"
            );
        }
    }

    #[test]
    fn test_added_words_are_listed_and_read_by_the_engine() {
        let dir = tempfile::tempdir().unwrap();
        // ディレクトリは最初の登録で作られる
        let path = dir.path().join("user_dicts").join(FILE_NAME);
        assert!(list(&path).unwrap().is_empty());

        let words = [word("らすと", "Rust"), word("らすと", "RUST")];
        for word in &words {
            assert!(add(&path, word).unwrap());
        }
        assert!(!add(&path, &words[0]).unwrap(), "同じ語は二重に登録しない");
        assert_eq!(list(&path).unwrap(), words);

        let dict = Dictionary::load_auto(&path).unwrap();
        let hit = dict.exact_match_search("らすと").unwrap();
        let surfaces: Vec<_> = hit.candidates.iter().map(|c| c.surface.as_str()).collect();
        assert_eq!(surfaces, ["Rust", "RUST"]);
    }

    #[test]
    fn test_imported_words_are_listed_with_their_file() {
        let dir = tempfile::tempdir().unwrap();
        let own = dir.path().join(FILE_NAME);
        // 辞書ディレクトリがまだない
        let missing = dir.path().join("missing").join(FILE_NAME);
        assert_eq!(list_imported(&missing), ImportedWords::default());

        add(&own, &word("ごー", "Go")).unwrap();
        fs::write(
            dir.path().join("b.txt"),
            "# メモ\nはあと\t♥\nはあと\t♥\nらすと\tRust\n",
        )
        .unwrap();
        fs::write(dir.path().join("a.txt"), "らすと\tRust\t名詞\t\n").unwrap();
        fs::write(dir.path().join(".DS_Store"), [0, 0xff, 0xfe, b'\n']).unwrap();

        let expected: Vec<_> = [
            ("らすと", "Rust", "a.txt"),
            ("はあと", "♥", "b.txt"),
            ("らすと", "Rust", "b.txt"),
        ]
        .map(|(reading, surface, file)| ImportedWord {
            word: word(reading, surface),
            file: file.to_string(),
        })
        .into();
        let all = list_imported(&own);
        assert_eq!(all.words, expected);
        assert!(!all.omitted);

        // ちょうど収まるときは省略なし、超えたら省略あり
        assert!(!list_imported_up_to(&own, 3).omitted);
        let capped = list_imported_up_to(&own, 2);
        assert_eq!(capped.words, expected[..2]);
        assert!(capped.omitted);

        fs::write(dir.path().join("c.bin"), b"KRKN....").unwrap();
        let with_binary = list_imported(&own);
        assert_eq!(with_binary.words, expected);
        assert!(with_binary.omitted);
    }

    #[test]
    fn test_remove_keeps_the_other_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        // 手で編集された、末尾に改行のないファイル
        fs::write(&path, "# メモ\nらすと\tRust\t名詞\tコメント\nごー\tGo").unwrap();
        add(&path, &word("はあと", "♥")).unwrap();
        remove(&path, &[word("らすと", "Rust")]).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "# メモ\nごー\tGo\nはあと\t♥\t名詞\t\n"
        );
    }
}
