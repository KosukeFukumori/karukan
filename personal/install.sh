#!/bin/sh
# macOS に Karukan をビルドしてインストールし、personal/ の romaji.tsv と config.toml を設定ディレクトリに配置する。
# 使い方: リポジトリのどこからでも ./personal/install.sh
set -eu

# リポジトリのルートと、Karukan が設定を読むディレクトリ
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
CONFIG_DIR="$HOME/Library/Application Support/com.karukan.karukan-im"

# personal/ のファイル 1 つを設定ディレクトリに同じ名前でコピーする。
# 引数: ファイル名。内容の違うファイルが既にあれば <ファイル名>.bak に退避してからコピーする。
place() {
    name="$1"
    if [ -f "$CONFIG_DIR/$name" ] && ! cmp -s "$ROOT/personal/$name" "$CONFIG_DIR/$name"; then
        cp "$CONFIG_DIR/$name" "$CONFIG_DIR/$name.bak"
        echo "既存の $name を $CONFIG_DIR/$name.bak に退避しました"
    fi
    cp "$ROOT/personal/$name" "$CONFIG_DIR/$name"
    echo "$name を $CONFIG_DIR/$name に配置しました"
}

# 変換モデルは公開されているので、Mac に保存された Hugging Face のログイン情報を使わずにダウンロードする。
# 期限切れのログイン情報が残っていると、公開モデルでも認証エラーになるため
export HF_HUB_DISABLE_IMPLICIT_TOKEN=1

# IME 本体をビルドして ~/Library/Input Methods にインストールする
make -C "$ROOT/karukan-im/macos" install

# ローマ字テーブルと設定を配置する
mkdir -p "$CONFIG_DIR"
place romaji.tsv
place config.toml

# テーブルと設定は起動時にだけ読まれるので、IME を再起動する
killall KarukanIME 2>/dev/null || true
