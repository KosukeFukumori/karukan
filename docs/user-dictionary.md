# ユーザー辞書

karukan IME はユーザー辞書をサポートしています。ユーザーが独自の単語を登録し、変換候補に反映させることができます。

## 対応形式

### Mozc/Google IME TSV 形式

タブ区切りのテキストファイルです。Google 日本語入力やMozcからエクスポートした辞書をそのまま使用できます。

```
# コメント行（#で始まる行は無視されます）
ヨミ	表層形	品詞	コメント
```

例:
```
かるかん	karukan	固有名詞	IME名
にこにこ	ニコニコ	名詞	動画サイト
```

### バイナリ形式

`karukan-dict build` コマンドでビルドしたバイナリ辞書です。読み込みが高速です。

**巨大な辞書（数万エントリ以上）は必ずバイナリ形式に変換してください。**
Mozc TSV 形式のまま読み込むと、IME起動時にダブル配列の構築が走るため起動が遅くなります。
バイナリ形式ならダブル配列が構築済みなので瞬時に読み込めます。

```bash
# Mozc TSV から バイナリを作成（karukan-cli ディレクトリで実行）
cd karukan-cli
cargo run --release --bin karukan-dict -- build --format mozc input.tsv -o user_dict.bin
```

## 設定方法

ユーザー辞書ディレクトリに辞書ファイルを配置するだけで自動的に読み込まれます。

```
~/.local/share/karukan-im/user_dicts/
├── my_dict.txt          ← Mozc TSV 形式
├── nico_dict.bin        ← KRKN バイナリ形式
└── another.txt          ← ファイルを置くだけで有効
```

- ディレクトリは自動作成されないため、初回は `mkdir -p` で作成してください
- ディレクトリ内の全ファイルが自動読み込みされます（設定不要）
- Mozc TSV と バイナリを混在可能（ファイル先頭で自動判別）
- ファイル名のアルファベット順に読み込まれ、先のファイルが優先されます
- ディレクトリが存在しない場合はユーザー辞書なしで動作します

## 候補の優先順位

変換時の候補は以下の優先順位で表示されます:

1. **👤 ユーザー** — ユーザー辞書の候補（読みが完全一致するもの）
2. **🤖 AI** — AI モデルの推論結果
3. **📚 辞書** — システム辞書の候補（読みが完全一致するもの）
4. 前方一致の候補 — 入力した読みで始まる、より長い語（👤 ユーザー、📚 辞書の順）
5. ひらがな / カタカナ（フォールバック）

AI より前に出るのは、読みが完全に一致する登録語だけです。「けいざい」に対する「経済移民」のような前方一致の候補は、どの辞書のものでも完全一致の候補の後ろに並びます。数十万語の外部辞書を入れても、「けいざい」の先頭が「経済」のままになるようにするためです。

## AI変換の結果に登録語を反映する

既定では、ユーザー辞書の語が出るのは候補一覧だけです。
候補一覧に出るのは、入力した読み全体が、登録した読みと一致するときか、登録した読みの先頭の一部であるときです。
ユーザー辞書の内容は AI に渡されないので、入力中の表示（ライブ変換）や文の途中では、登録語の読みも AI が変換した表記で出ます。

`config.toml` で `user_word_min_chars` を 1 以上にすると、AI の変換結果のうち登録語の読みに当たる部分を、登録語に差し替えて表示します。

```toml
[conversion]
user_word_min_chars = 3   # 読みが3文字以上の登録語を反映する（既定は 0 = 無効）
```

「らすと → Rust」と「はあと → ♥」を登録している場合の例です。

| 入力 | 無効（既定） | 有効 |
| --- | --- | --- |
| らすと | ラスト | Rust |
| きょうはらすとをまなぶ | 今日はラストを学ぶ | 今日はRustを学ぶ |
| ありがとうはあと | ありがとうはあと | ありがとう♥ |
| いらすとをかく | イラストを書く | イラストを書く |

差し替えるのは、ライブ変換の表示と、Space 変換で出る AI の候補の先頭です。
差し替えたときは、AI 自身の変換結果もその次の候補に残るので、Space で選び直せます。
AI に渡す内容は変わらないため、変換の速さも変わりません。

### 差し替える条件

AI の変換結果の中から、登録語の読みに当たる部分を探します。
その部分を切り出しても変換結果の中の単語が途中で切れないときに、登録語へ差し替えます。
単語として扱うのは次の2つです。

- 漢字・カタカナ・英数字を含む、辞書（システム辞書とユーザー辞書）の語
- カタカナや英数字が続いている部分

「いらすと」の変換結果「イラスト」では、「らすと」に当たる部分が「イラスト」の途中から始まるので、差し替えません。
「らすとちゃんす」の変換結果「ラストチャンス」も、「らすと」に当たる部分が「ラストチャンス」の途中で終わるので、そのままです。
ひらがなだけの部分は単語として扱わないので、どこででも切れます。

入力した読み全体が登録語の読みと一致するときは、AI の変換結果に関係なく登録語にします。

登録語は登録したとおりの表記で出ます。
`Wi-Fi` やメールアドレスのように半角の記号を含む語は、[`[width]` の設定](symbols.md)が全角でも半角のままです。

### うまくいかない場合

| 起きること | 対処 |
| --- | --- |
| 「はあと」を登録していると、「宿題は後でやる」が「宿題♥でやる」になる。助詞の「は」と登録語の先頭を区別できないため | Space を押して、AI 自身の変換結果を選ぶ |
| 「ぱいそんとらすと」を AI が「パイソントラスト」と変換すると、「らすと」が差し替わらない。「らすと」に当たる部分が「パイソントラスト」の途中から始まるため | 登録語ごとに確定しながら入力するか、[文節](segments.md)に分けて直す |
| 「こめ → ※」のように読みが短い語を対象にすると、「米を食べる」が「※を食べる」になる | `user_word_min_chars` を 3 以上にする。対象にならない語も、候補一覧には出る |
| 数十万語の外部辞書を入れていると、文中の多くの語がその辞書の表記に差し替わる | 自分で登録した語だけを入れている場合に使う |

## 外部辞書の利用例

ニコニコ大百科・Pixiv辞書（Google IME形式）:

```bash
# ディレクトリ作成
mkdir -p ~/.local/share/karukan-im/user_dicts

# ダウンロードして配置
curl -L -o ~/.local/share/karukan-im/user_dicts/nico_dict.txt \
  https://raw.githubusercontent.com/ncaq/dic-nico-intersection-pixiv/master/public/dic-nico-intersection-pixiv-google.txt
```

## 辞書の確認 (karukan-dict view)

`karukan-dict view` コマンドで辞書の内容を検索・確認できます。CLI検索モードとWeb UIモードの2つがあります:

### CLI検索モード

```bash
cd karukan-cli

# ヨミで検索（完全一致）
cargo run --release --bin karukan-dict -- view -q きょう user_dict.txt

# ヨミで前方一致検索
cargo run --release --bin karukan-dict -- view -q きょう -p user_dict.txt

# 表層形で検索（部分一致）
cargo run --release --bin karukan-dict -- view -q 京都 -s user_dict.txt

# 全エントリをダンプ
cargo run --release --bin karukan-dict -- view -a user_dict.txt
```

### Web UIモード

```bash
cd karukan-cli

# Webサーバーを起動（デフォルト: http://127.0.0.1:8080）
cargo run --release --bin karukan-dict -- view user_dict.txt

# 複数辞書をマージして表示
cargo run --release --bin karukan-dict -- view dict1.bin dict2.txt
```

## 辞書ビルダー (karukan-dict build)

テキスト辞書を高速なバイナリ形式に変換します:

```bash
cd karukan-cli

# JSON 形式から（デフォルト）
cargo run --release --bin karukan-dict -- build input.json -o dict.bin

# Mozc TSV 形式から
cargo run --release --bin karukan-dict -- build --format mozc input.tsv -o dict.bin

# 形式は拡張子で自動判別（.json → JSON、それ以外 → Mozc TSV）
cargo run --release --bin karukan-dict -- build input.txt -o dict.bin
```
