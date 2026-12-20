#!/bin/sh
# macOS に Karukan をビルドしてインストールし、personal/romaji.tsv を設定ディレクトリに配置する。
# 使い方: リポジトリのどこからでも ./personal/install.sh
set -eu

# リポジトリのルートと、Karukan が設定を読むディレクトリ
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CONFIG_DIR="$HOME/Library/Application Support/com.karukan.karukan-im"

# IME 本体をビルドして ~/Library/Input Methods にインストールする
make -C "$ROOT/karukan-im/macos" install

# ローマ字テーブルを配置する。内容の違うテーブルが既にあれば romaji.tsv.bak に退避する
mkdir -p "$CONFIG_DIR"
if [ -f "$CONFIG_DIR/romaji.tsv" ] && ! cmp -s "$ROOT/personal/romaji.tsv" "$CONFIG_DIR/romaji.tsv"; then
    cp "$CONFIG_DIR/romaji.tsv" "$CONFIG_DIR/romaji.tsv.bak"
    echo "既存のテーブルを $CONFIG_DIR/romaji.tsv.bak に退避しました"
fi
cp "$ROOT/personal/romaji.tsv" "$CONFIG_DIR/romaji.tsv"
echo "ローマ字テーブルを $CONFIG_DIR/romaji.tsv に配置しました"

# テーブルは起動時にだけ読まれるので、IME を再起動する
killall KarukanIME 2>/dev/null || true
