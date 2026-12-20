# 個人用の設定

このブランチは、本家の `main` に次の 2 つを足したものです。

- ローマ字テーブル使用時にも、語末の `n` を「ん」として確定する修正
- Google 日本語入力から取り込んだローマ字テーブル（`romaji.tsv`）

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
| `convert_google_romaji.py` | Google 日本語入力の設定から `romaji.tsv` を生成するスクリプト |
| `install.sh` | Karukan をビルドしてインストールし、`romaji.tsv` を配置する |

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
