//! 入力メニューと単語登録画面が使うメソッドを、実際の karukan-imserver で
//! 確かめる。ファイルの置き場所は HOME から決まるので、一時ディレクトリを
//! HOME にして、利用者の設定・辞書・学習履歴には触れない。

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const RETURN: u32 = 0xff0d;
const ESCAPE: u32 = 0xff1b;
const SPACE: u32 = 0x20;

/// モデルは存在しないパスにして、ダウンロードも推論もさせない。
const CONFIG: &str = r#"# 個人用の設定
[conversion]
model = "none"
light_model = "none"
live_conversion = false

[models]
none = "/nonexistent/model.gguf"
"#;

struct Server {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
}

impl Server {
    /// 起動して `init` まで済ませる。戻り値の 2 つ目は `init` の結果。
    fn start(home: &Path) -> (Self, Value) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_karukan-imserver"))
            .env("HOME", home)
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_DATA_HOME")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut server = Self {
            stdin: child.stdin.take(),
            stdout: BufReader::new(child.stdout.take().unwrap()),
            child,
        };
        let init = server.call("init", json!({}));
        (server, init)
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let request = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        writeln!(self.stdin.as_mut().unwrap(), "{request}").unwrap();
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        let response = self.request(method, params);
        assert!(response["error"].is_null(), "{method}: {response}");
        response["result"].clone()
    }

    fn press(&mut self, keysym: u32) -> Value {
        self.call("process_key", json!({"keysym": keysym}))
    }

    fn type_keys(&mut self, keys: &str) {
        for key in keys.chars() {
            self.press(key as u32);
        }
    }

    /// `keys` を打って Space で変換したときの候補（1 ページ目）。入力は取り消す。
    fn candidates(&mut self, keys: &str) -> Vec<String> {
        self.type_keys(keys);
        let result = self.press(SPACE);
        self.press(ESCAPE);
        self.press(ESCAPE);
        let actions = result["actions"].as_array().unwrap();
        let shown = actions
            .iter()
            .rfind(|a| a["type"] == "show_candidates")
            .unwrap();
        shown["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["text"].as_str().unwrap().to_string())
            .collect()
    }

    /// 候補に `text` が出る（出なくなる）まで待つ。辞書の読み直しは別スレッドで進む。
    fn wait_for_candidate(&mut self, keys: &str, text: &str, present: bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.candidates(keys).iter().any(|c| c == text) != present {
            assert!(Instant::now() < deadline, "{text} present={present}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// 標準入力を閉じて、学習を保存して終わるのを待つ。
    fn stop(mut self) {
        drop(self.stdin.take());
        assert!(self.child.wait().unwrap().success());
    }
}

/// テストが途中で失敗しても、サーバーを残さない。
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// 設定を置いた HOME と、その設定・データのディレクトリ。
fn home() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let home = tempfile::tempdir().unwrap();
    let (config, data) = if cfg!(target_os = "macos") {
        let dir = home
            .path()
            .join("Library/Application Support/com.karukan.karukan-im");
        (dir.clone(), dir)
    } else {
        (
            home.path().join(".config/karukan-im"),
            home.path().join(".local/share/karukan-im"),
        )
    };
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(&data).unwrap();
    fs::write(config.join("config.toml"), CONFIG).unwrap();
    (home, config, data)
}

#[test]
fn registered_word_is_converted_without_a_restart() {
    let (home, _, data) = home();
    // 利用者が自分で置いた辞書。登録しても消しても変わらない
    let imported = data.join("user_dicts/imported.txt");
    fs::create_dir_all(imported.parent().unwrap()).unwrap();
    fs::write(&imported, "らすと\tLast\t名詞\t\n").unwrap();

    let (mut server, _) = Server::start(home.path());
    assert_eq!(server.candidates("rasuto")[0], "Last");
    assert_eq!(
        server.call("list_user_words", json!({}))["words"],
        json!([])
    );

    let word = json!({"reading": "らすと", "surface": "Rust"});
    let imported_words = json!([{"reading": "らすと", "surface": "Last", "file": "imported.txt"}]);
    let added = server.call(
        "add_user_word",
        json!({"reading": "ラスト", "surface": "Rust"}),
    );
    assert_eq!(added["words"], json!([word]));
    assert_eq!(added["imported"], imported_words);
    assert_eq!(added["imported_omitted"], false);
    server.wait_for_candidate("rasuto", "Rust", true);
    // 登録した語は、取り込んだ辞書の語より前に出る
    assert_eq!(server.candidates("rasuto")[..2], ["Rust", "Last"]);

    let duplicate = server.request("add_user_word", word.clone());
    assert_eq!(duplicate["error"]["message"], "この単語は登録済みです。");

    let removed = server.call("remove_user_words", json!({"words": [word]}));
    assert_eq!(removed["words"], json!([]));
    assert_eq!(removed["imported"], imported_words);
    server.wait_for_candidate("rasuto", "Rust", false);
    assert_eq!(server.candidates("rasuto")[0], "Last");
    assert_eq!(
        fs::read_to_string(&imported).unwrap(),
        "らすと\tLast\t名詞\t\n"
    );
}

#[test]
fn removing_the_only_word_empties_the_dictionary() {
    let (home, _, _) = home();
    let (mut server, _) = Server::start(home.path());
    let word = json!({"reading": "らすと", "surface": "Rust"});
    server.call("add_user_word", word.clone());
    server.wait_for_candidate("rasuto", "Rust", true);
    server.call("remove_user_words", json!({"words": [word]}));
    server.wait_for_candidate("rasuto", "Rust", false);
}

#[test]
fn learning_switch_stops_and_resumes_the_history() {
    let (home, config, data) = home();
    let learned =
        |home_data: &Path| fs::read_to_string(home_data.join("learning.tsv")).unwrap_or_default();
    let (mut server, init) = Server::start(home.path());
    assert_eq!(init["learning_enabled"], true);

    // オンの間に確定した語を覚える
    server.type_keys("neko");
    server.press(RETURN);
    assert!(!learned(&data).contains("ねこ"), "保存はまだ");

    // オフにすると、それまでの学習は保存され、以後は記録されない
    let off = server.call("set_learning", json!({"enabled": false}));
    assert_eq!(off["learning_enabled"], false);
    assert!(learned(&data).contains("ねこ"));
    server.type_keys("inu");
    server.press(RETURN);
    server.call("save_learning", json!({}));
    assert!(!learned(&data).contains("いぬ"));
    server.stop();
    assert!(!learned(&data).contains("いぬ"));

    // 設定ファイルのほかの部分は変わらず、再起動してもオフのまま
    let written = fs::read_to_string(config.join("config.toml")).unwrap();
    assert!(written.starts_with(CONFIG), "{written}");
    let (mut server, init) = Server::start(home.path());
    assert_eq!(init["learning_enabled"], false);

    // オンに戻すと、前の履歴に続けて記録する
    server.call("set_learning", json!({"enabled": true}));
    server.type_keys("tori");
    server.press(RETURN);
    server.stop();
    let history = learned(&data);
    assert!(
        history.contains("ねこ") && history.contains("とり"),
        "{history}"
    );
}

#[test]
fn learning_stays_as_it_was_when_the_config_cannot_be_written() {
    let (home, config, _) = home();
    let (mut server, _) = Server::start(home.path());
    fs::write(config.join("config.toml"), "[learning\n").unwrap();
    let response = server.request("set_learning", json!({"enabled": false}));
    assert!(response["error"]["message"].is_string());
    assert_eq!(server.call("init", json!({}))["learning_enabled"], true);
}
