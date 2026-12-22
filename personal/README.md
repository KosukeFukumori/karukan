# 個人用の設定

このブランチは本家の `main` に次のものを加えたブランチです。

- ローマ字テーブル使用時にも語末の `n` を「ん」として確定する修正（[#175](https://github.com/togatoga/karukan/pull/175)）
- ユーザー辞書の語を、ライブ変換の表示と文の途中にも出す機能（`config.toml` で有効にしている。詳細は [docs/user-dictionary.md](../docs/user-dictionary.md#ai変換の結果に登録語を反映する)）
- macOS の入力メニューから、学習のオン/オフを切り替える項目と、単語登録の画面を開く項目（詳細は [karukan-im/macos/README.md](../karukan-im/macos/README.md#入力メニュー)）
- Google 日本語入力から取り込んだローマ字テーブル（`romaji.tsv`）と個人用の設定（`config.toml`）
- 本家でマージ待ちの PR

## 取り込んでいる本家の PR

| PR | 内容 |
| --- | --- |
| [#165](https://github.com/togatoga/karukan/pull/165) | 変換中に Ctrl+S で文節に分け、文節ごとに候補を選び直す |
| [#173](https://github.com/togatoga/karukan/pull/173) | Space で候補を選んだ後、次の文字入力でその候補を確定する（`config.toml` で有効にしている） |
| [#137](https://github.com/togatoga/karukan/pull/137) | macOS の候補ウィンドウを 9 行分の高さに固定する |
| [#50](https://github.com/togatoga/karukan/pull/50) | macOS の候補ウィンドウの番号・候補・説明を列で揃える |

本家にマージされた PR は `upstream/main` を取り込めば本家の内容に揃います。
本家で内容が変わった PR は、取り込むときにコンフリクトすることがあります。

## install.sh が行うこと

新規の導入もアップデートも `./personal/install.sh` を実行します。
このスクリプトは次の順に動きます。

1. 本家の `make install` を実行し、Karukan をビルドして `~/Library/Input Methods/Karukan.app` にインストールする。既にある `Karukan.app` は新しいものに置き換わる。
2. `romaji.tsv` と `config.toml` を設定ディレクトリ（`~/Library/Application Support/com.karukan.karukan-im/`）にコピーする。
3. Karukan を再起動する（`killall KarukanIME`）。

`make install` は、システム辞書（`dict.bin`）がなければダウンロードします。
変換モデルは設定に定義されているものをすべて Hugging Face からダウンロードします。
モデルは公開されているので、Mac に保存された Hugging Face のログイン情報は使いません（`HF_HUB_DISABLE_IMPLICIT_TOKEN=1`）。
期限切れのログイン情報が残っていると、公開モデルでも認証エラーになるためです。
使っていない旧モデル（GPT-2 ベースの jinen-v1）も対象で、全体で 400MB 弱になります。
モデルの置き場所は `~/.cache/huggingface/` で、スクリプトが古いモデルを削除することはありません。

設定ディレクトリにあるファイルの扱いは次のとおりです。

| ファイル | 扱い |
| --- | --- |
| `romaji.tsv`、`config.toml` | `personal/` のもので上書きする。内容の違うファイルが既にあれば、同じ名前に `.bak` を付けて退避する |
| `learning.tsv`（学習履歴）、`user_dicts/`（ユーザー辞書） | 変更しない |
| `dict.bin`（システム辞書） | 既にあれば、そのまま使う |

入力メニューの「変換を学習する」の状態は `config.toml` に保存されるので、`install.sh` を実行するとオンに戻ります。
オフのまま使うときは、`personal/config.toml` の `[learning]` に `enabled = false` を書きます。

`.bak` は 1 世代だけです。
2 回実行すると、最初に退避した内容は上書きされます。

## 新しい Mac にインストールする

Xcode コマンドラインツールと Rust が必要です。

```bash
git clone -b fukumori/develop/personal https://github.com/KosukeFukumori/karukan.git
cd karukan
./personal/install.sh
```

初回のビルドは数分以上かかります。
終わったら、次の操作で Karukan を使えるようにします。

1. macOS からログアウトして、再ログインする。
2. 「システム設定」>「キーボード」>「入力ソース」の「編集」を開き、「+」から日本語の「Karukan」を追加する。
3. メニューバーの入力メニューで Karukan に切り替える。

一覧に Karukan が出ないときは、Mac を再起動します。

## 旧バージョンが入っている Mac を更新する

実行する前に、次の 2 点を確認します。

旧バージョンのインストール先を確認します。

```bash
ls -d ~/Library/Input\ Methods/Karukan.app /Library/Input\ Methods/Karukan.app
```

`~/Library/Input Methods` にだけあれば、そのまま進めます。
`/Library/Input Methods` にもある場合は、Karukan が 2 つインストールされた状態になるので、そちらを先に削除します。

設定ディレクトリの中身を確認します。

```bash
ls -la ~/Library/Application\ Support/com.karukan.karukan-im/
```

その Mac だけで使っている `config.toml` の項目があれば、`personal/config.toml` に書き足してから実行します。
書き足さずに実行した場合、元の内容は `config.toml.bak` に残ります。

確認が済んだら、新しい Mac と同じコマンドでインストールします。

```bash
git clone -b fukumori/develop/personal https://github.com/KosukeFukumori/karukan.git
cd karukan
./personal/install.sh
```

入力ソースに Karukan を登録済みなら、ログアウトは要りません。
更新されたかどうかは Karukan で「ばーじょん」と打って変換すると確かめられます。
候補に `0.1.0+g` で始まるバージョンが出るので、`+g` の後ろが次のコマンドの出力と同じなら、このブランチからビルドしたものです。

```bash
git rev-parse --short HEAD
```

古いままのときは `killall KarukanIME` を実行し、それでも変わらなければログアウトして再ログインします。

## 最初に試す入力

| 打鍵 | 結果 |
| --- | --- |
| `hon` + Enter | 「本」。語末の `n` が「ん」になる |
| `ronbun.` | 「論文．」 |
| `z.` / `z,` | 「。」 / 「、」 |
| `z;` `z/` `z@` `z:` | 「←」「↓」「↑」「→」 |
| Space で候補を選び、そのまま次の文字を打つ | 選んだ候補が確定し、次の入力が始まる |
| Space で変換中に Ctrl+S | 文節に分かれ、`←` `→` で文節を移動できる |

起動した直後は変換モデルの読み込みに数秒かかります。
その間はかなのまま表示され、読み込みが終わると漢字に変換されます。

Google 日本語入力と違う点は次のとおりです。

- 英数モードがありません。英字を続けて打つときは、macOS の「ABC」などの入力ソースに切り替えます。Shift を押しながら打ち始めると、その入力だけ英字になります。
- 数字は全角で入力されます。ローマ字テーブルに書いた文字がそのまま出るためです。
- F9 と F10 で英数に変換しても、ローマ字テーブルで変換した部分は変わりません。

## ファイル

| ファイル | 内容 |
| --- | --- |
| `romaji.tsv` | Karukan が読むローマ字テーブル。`install.sh` が設定ディレクトリにコピーする |
| `config.toml` | Karukan の設定。書いた項目だけが既定値を上書きする。`install.sh` が設定ディレクトリにコピーする |
| `convert_google_romaji.py` | Google 日本語入力の設定から `romaji.tsv` を生成するスクリプト |
| `install.sh` | Karukan をビルドしてインストールし、`romaji.tsv` と `config.toml` を配置する |
| `import_google_dictionary.py` | Google 日本語入力のユーザー辞書を Karukan のユーザー辞書に取り込み、Karukan を再起動するスクリプト |

## テーブルと設定を変える

`romaji.tsv` を直接編集するか、Google 日本語入力のローマ字テーブルを変えてから生成し直します。

```bash
uv run personal/convert_google_romaji.py --output personal/romaji.tsv
```

設定は `personal/config.toml` を編集します。
項目の一覧は `docs/configuration.md` と `karukan-im/core/config/default.toml` にあります。

どちらも起動時にだけ読まれます。
変更を反映するには `./personal/install.sh` を実行します。
ビルドを省きたいときは、ファイルを設定ディレクトリにコピーして `killall KarukanIME` を実行します。

## Google 日本語入力のユーザー辞書を取り込む

Google 日本語入力に登録した単語を、Karukan のユーザー辞書に取り込みます。

```bash
uv run personal/import_google_dictionary.py
```

このスクリプトは次の順に処理します。

1. Google 日本語入力のユーザー辞書ファイル（`~/Library/Application Support/Google/JapaneseInput/user_dictionary.db`）を読む。
2. `~/Library/Application Support/com.karukan.karukan-im/user_dicts/google_japanese_input.txt` に書き出す。
3. 辞書を読み直させるために `killall KarukanIME` を実行する。

書き出し先のファイルは、実行するたびに上書きされます。
Google 日本語入力で単語を追加・削除したあとに実行し直すと、同じ内容になります。
`user_dicts/` にあるほかのファイルは変更しません。

辞書の中身は Mac の中にだけ書き出され、このリポジトリには入りません。
Mac ごとに辞書が違う場合は、それぞれの Mac で実行します。

`--dry-run` を付けると、辞書ごとの語数だけを表示し、書き込みも再起動もしません。

```bash
uv run personal/import_google_dictionary.py --dry-run
```

読みにかな以外の文字（英字や記号）を含む語も書き出しますが、Karukan で変換できるとは限りません。
Karukan は、ひらがなの読みで辞書を引くためです。

## 本家の更新を取り込む

```bash
git fetch upstream
git merge upstream/main
./personal/install.sh
```
