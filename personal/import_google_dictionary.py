"""Google 日本語入力のユーザー辞書を karukan のユーザー辞書に取り込む。

Google 日本語入力のユーザー辞書ファイル (user_dictionary.db) を読み取り、
karukan が読む Mozc TSV 形式 (1 行に「読み<TAB>単語<TAB>品詞<TAB>コメント」) で
karukan のユーザー辞書フォルダに書き出す。
書き出したあと、辞書を読み直させるために Karukan を再起動する。

書き出すのは Mac の中のユーザー辞書フォルダで、リポジトリには辞書の中身を置かない。

使い方:
    uv run personal/import_google_dictionary.py             # 取り込んで Karukan を再起動する
    uv run personal/import_google_dictionary.py --dry-run   # 件数だけを表示し、何も書き込まない
"""

from __future__ import annotations

import argparse
import subprocess
from dataclasses import dataclass
from pathlib import Path

from convert_google_romaji import read_fields

# Google 日本語入力のユーザー辞書ファイルの既定の場所
DEFAULT_SOURCE = (
    Path.home() / "Library/Application Support/Google/JapaneseInput/user_dictionary.db"
)

# karukan のユーザー辞書フォルダに書き出すファイルの既定の場所
DEFAULT_OUTPUT = (
    Path.home()
    / "Library/Application Support/com.karukan.karukan-im/user_dicts"
    / "google_japanese_input.txt"
)

# user_dictionary.db (protobuf) のフィールド番号
FIELD_DICTIONARIES = 2
FIELD_DICTIONARY_NAME = 3
FIELD_DICTIONARY_ENTRIES = 4
FIELD_DICTIONARY_REMOVED = 5
FIELD_ENTRY_READING = 1
FIELD_ENTRY_WORD = 2
FIELD_ENTRY_COMMENT = 4
FIELD_ENTRY_POS = 5
FIELD_ENTRY_REMOVED = 10

# 品詞の値ごとの表示名。karukan は品詞の列を読まないので、表にない値は「名詞」と書く
POS_NAMES = {
    1: "名詞",
    2: "短縮よみ",
    3: "サジェストのみ",
    4: "固有名詞",
    5: "人名",
}

# Karukan のプロセス名
KARUKAN_PROCESS = "KarukanIME"


@dataclass
class DictionaryEntry:
    """ユーザー辞書の 1 語。"""

    # 変換前の読み
    reading: str
    # 変換後の単語
    word: str
    # 品詞の表示名
    pos: str
    # コメント
    comment: str


def clean(text: str) -> str:
    """TSV の 1 列に書けるよう、text のタブと改行を空白に置き換え、前後の空白を除いて返す。"""
    return " ".join(text.split())


def is_kana_reading(reading: str) -> bool:
    """reading がひらがなと長音記号だけでできていれば True を返す。"""
    return all("ぁ" <= ch <= "ゖ" or ch == "ー" for ch in reading)


def load_google_dictionary(path: Path) -> dict[str, list[DictionaryEntry]]:
    """Google 日本語入力のユーザー辞書ファイル path を読み、辞書名ごとの語の一覧を返す。

    削除済みの辞書と語、読みか単語が空の語は含めない。
    辞書名が重なる場合は、後ろの辞書の語を同じ名前の一覧に続ける。
    """
    dictionaries: dict[str, list[DictionaryEntry]] = {}
    for number, value in read_fields(path.read_bytes()):
        if number != FIELD_DICTIONARIES or not isinstance(value, bytes):
            continue

        # 辞書 1 つ分のフィールドを、辞書名・削除済みの印・語に分ける
        name = "名前のない辞書"
        removed = False
        raw_entries: list[bytes] = []
        for dict_number, dict_value in read_fields(value):
            if dict_number == FIELD_DICTIONARY_NAME and isinstance(dict_value, bytes):
                name = clean(dict_value.decode("utf-8")) or name
            elif dict_number == FIELD_DICTIONARY_REMOVED:
                removed = bool(dict_value)
            elif dict_number == FIELD_DICTIONARY_ENTRIES and isinstance(
                dict_value, bytes
            ):
                raw_entries.append(dict_value)
        if removed:
            continue

        # 語ごとに読み・単語・品詞・コメントを取り出す
        entries = dictionaries.setdefault(name, [])
        for raw_entry in raw_entries:
            strings: dict[int, str] = {}
            numbers: dict[int, int] = {}
            for entry_number, entry_value in read_fields(raw_entry):
                if isinstance(entry_value, bytes):
                    strings[entry_number] = clean(entry_value.decode("utf-8"))
                else:
                    numbers[entry_number] = entry_value
            reading = strings.get(FIELD_ENTRY_READING, "")
            word = strings.get(FIELD_ENTRY_WORD, "")
            if numbers.get(FIELD_ENTRY_REMOVED) or not reading or not word:
                continue
            entries.append(
                DictionaryEntry(
                    reading=reading,
                    word=word,
                    pos=POS_NAMES.get(numbers.get(FIELD_ENTRY_POS, 0), "名詞"),
                    comment=strings.get(FIELD_ENTRY_COMMENT, ""),
                )
            )
    return dictionaries


def render_tsv(dictionaries: dict[str, list[DictionaryEntry]]) -> str:
    """辞書名ごとの語の一覧を Mozc TSV 形式の文字列にして返す。

    辞書ごとに、辞書名を書いたコメント行を先頭に置く。
    """
    lines = ["# Google 日本語入力のユーザー辞書から取り込んだ語"]
    for name, entries in dictionaries.items():
        lines.append(f"# 辞書: {name}")
        lines.extend(
            f"{entry.reading}\t{entry.word}\t{entry.pos}\t{entry.comment}"
            for entry in entries
        )
    return "\n".join(lines) + "\n"


def restart_karukan() -> bool:
    """動いている Karukan を終了させる。終了させたら True、動いていなければ False を返す。

    終了した Karukan は、次に入力するときに macOS が起動し直す。
    """
    result = subprocess.run(
        ["killall", KARUKAN_PROCESS],
        capture_output=True,
        check=False,
    )
    return result.returncode == 0


def main() -> None:
    """コマンドライン引数に従い、ユーザー辞書を取り込んで Karukan を再起動する。"""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--source",
        type=Path,
        default=DEFAULT_SOURCE,
        help="Google 日本語入力のユーザー辞書ファイル",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=DEFAULT_OUTPUT,
        help="書き出す karukan のユーザー辞書ファイル",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="件数だけを表示し、ファイルの書き込みと再起動を行わない",
    )
    parser.add_argument(
        "--no-restart",
        action="store_true",
        help="書き出したあとに Karukan を再起動しない",
    )
    args = parser.parse_args()

    # ユーザー辞書を読み取る
    if not args.source.exists():
        parser.error(f"ユーザー辞書ファイルがありません: {args.source}")
    dictionaries = load_google_dictionary(args.source)

    # 辞書ごとの件数と、かな以外を含む読みの件数を表示する。語の中身は表示しない
    total = 0
    for name, entries in dictionaries.items():
        non_kana = sum(not is_kana_reading(entry.reading) for entry in entries)
        total += len(entries)
        print(f"辞書「{name}」: {len(entries)} 語 (かな以外を含む読み {non_kana} 語)")
    print(f"合計: {total} 語")

    if args.dry_run:
        print("--dry-run のため、書き込みと再起動は行いません")
        return

    # karukan のユーザー辞書フォルダに書き出す
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(render_tsv(dictionaries), encoding="utf-8")
    print(f"書き出しました: {args.output}")

    # 辞書を読み直させるために Karukan を再起動する
    if args.no_restart:
        return
    if restart_karukan():
        print("Karukan を再起動しました")
    else:
        print("Karukan は動いていません。次に起動したときに辞書が読み込まれます")


if __name__ == "__main__":
    main()
