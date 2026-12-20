# 個人用の設定

このブランチは、本家の `main` に次のものを足したものです。

- ローマ字テーブル使用時にも、語末の `n` を「ん」として確定する修正（[#175](https://github.com/togatoga/karukan/pull/175)）
- Google 日本語入力から取り込んだローマ字テーブル（`romaji.tsv`）と個人用の設定（`config.toml`）
- 本家でマージ待ちの PR

## 取り込んでいる本家の PR

| PR | 内容 |
| --- | --- |
| [#165](https://github.com/togatoga/karukan/pull/165) | 変換中に Ctrl+S で文節に分け、文節ごとに候補を選び直す |
| [#173](https://github.com/togatoga/karukan/pull/173) | Space で候補を選んだ後、次の文字入力でその候補を確定する（`config.toml` で有効にしている） |
| [#137](https://github.com/togatoga/karukan/pull/137) | macOS の候補ウィンドウを 9 行分の高さに固定する |
| [#50](https://github.com/togatoga/karukan/pull/50) | macOS の候補ウィンドウの番号・候補・説明を列で揃える |

本家にマージされた PR は、`upstream/main` を取り込むと重複分が解消されます。
本家で内容が変わった PR は、取り込むときにコンフリクトすることがあります。

## 新しい Mac に入れる

Xcode コマンドラインツールと Rust が必要です。

```bash
git clone -b fukumori/develop/personal https://github.com/KosukeFukumori/karukan.git
cd karukan
./personal/install.sh
```

初回は macOS からログアウトして再ログインし、「システム設定」>「キーボード」>「入力ソース」で Karukan を追加します。

## ファイル

| ファイル | 内容 |
| --- | --- |
| `romaji.tsv` | Karukan が読むローマ字テーブル。`install.sh` が設定ディレクトリにコピーする |
| `config.toml` | Karukan の設定。書いた項目だけが既定値を上書きする。`install.sh` が設定ディレクトリにコピーする |
| `convert_google_romaji.py` | Google 日本語入力の設定から `romaji.tsv` を生成するスクリプト |
| `install.sh` | Karukan をビルドしてインストールし、`romaji.tsv` と `config.toml` を配置する |

## テーブルを変える

`romaji.tsv` を直接編集するか、Google 日本語入力のローマ字テーブルを変えてから生成し直します。

```bash
uv run personal/convert_google_romaji.py --output personal/romaji.tsv
```

変更を反映するには、`./personal/install.sh` を実行するか、`romaji.tsv` を設定ディレクトリにコピーして `killall KarukanIME` を実行します。

## 本家の更新を取り込む

```bash
git fetch upstream
git merge upstream/main
./personal/install.sh
```
