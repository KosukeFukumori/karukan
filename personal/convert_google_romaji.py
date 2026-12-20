"""Google 日本語入力のローマ字テーブルを karukan 用の romaji.tsv に変換する。

Google 日本語入力の設定ファイル (config1.db) からカスタムローマ字テーブルと
句読点・記号・全角半角の設定を読み取り、karukan が読む azooKey / hazkey 形式の
TSV (1 行に「キー<TAB>出力」) を書き出す。

使い方:
    uv run personal/convert_google_romaji.py --output personal/romaji.tsv   # romaji.tsv を書き出す
    uv run personal/convert_google_romaji.py --try konnnichiha z. z;   # 打鍵を試す
"""

from __future__ import annotations

import argparse
from dataclasses import (
    dataclass,
    field,
)
from pathlib import Path

# Google 日本語入力の設定ファイルの既定の場所
DEFAULT_CONFIG_DB = (
    Path.home() / "Library/Application Support/Google/JapaneseInput/config1.db"
)

# config1.db (protobuf) のフィールド番号
FIELD_CUSTOM_ROMAN_TABLE = 43
FIELD_PUNCTUATION_METHOD = 45
FIELD_SYMBOL_METHOD = 46
FIELD_CHARACTER_FORM_RULES = 54

# 句読点の設定値ごとの「,」「.」キーの出力
PUNCTUATION_BY_METHOD = {
    0: ("、", "。"),
    1: ("，", "．"),
    2: ("、", "．"),
    3: ("，", "。"),
}

# 記号の設定値ごとの「[」「]」「/」キーの出力
SYMBOL_BY_METHOD = {
    0: ("「", "」", "・"),
    1: ("［", "］", "／"),
    2: ("「", "」", "／"),
    3: ("［", "］", "・"),
}

# 全角半角設定の値。入力中の文字を全角で表示する設定
FORM_FULL_WIDTH = 1


@dataclass
class GoogleRule:
    """Google 日本語入力のローマ字テーブルの 1 行。"""

    # 打鍵する文字列
    keys: str
    # 確定する出力
    output: str
    # 出力のあとに打鍵済みとして残す文字列
    pending: str = ""


@dataclass
class GoogleConfig:
    """config1.db から読み取った、ローマ字入力に関わる設定。"""

    # カスタムローマ字テーブル
    rules: list[GoogleRule] = field(default_factory=list)
    # 句読点の設定値
    punctuation_method: int = 0
    # 記号の設定値
    symbol_method: int = 0
    # 入力中に全角で表示する ASCII 文字の集合
    full_width_chars: set[str] = field(default_factory=set)


@dataclass
class ChainTable:
    """karukan のローマ字テーブル。キーは入力中の文字列の末尾と照合する。"""

    # キーから出力への対応
    rules: dict[str, str] = field(default_factory=dict)

    def feed(self, buf: str, ch: str) -> str:
        """buf に 1 打鍵 ch を足し、末尾に一致する最長のキーを出力に置き換えた文字列を返す。"""
        buf += ch
        longest = max((len(key) for key in self.rules), default=0)
        for length in range(min(longest, len(buf)), 0, -1):
            value = self.rules.get(buf[-length:])
            if value is not None:
                return buf[:-length] + value
        return buf

    def type_keys(self, keys: str) -> str:
        """打鍵列 keys を先頭から 1 打鍵ずつ feed し、最終的な入力中の文字列を返す。"""
        buf = ""
        for ch in keys:
            buf = self.feed(buf, ch)
        return buf

    def is_key_or_prefix(self, text: str) -> bool:
        """text がいずれかのキーそのもの、またはキーの先頭部分であれば True を返す。"""
        return any(key.startswith(text) for key in self.rules)


def read_varint(data: bytes, pos: int) -> tuple[int, int]:
    """data の位置 pos から protobuf の varint を 1 つ読み、(値, 次の位置) を返す。"""
    value = shift = 0
    while True:
        byte = data[pos]
        pos += 1
        value |= (byte & 0x7F) << shift
        shift += 7
        if not byte & 0x80:
            return value, pos


def read_fields(data: bytes) -> list[tuple[int, int | bytes]]:
    """protobuf メッセージ data を走査し、(フィールド番号, 値) の一覧を出現順に返す。

    varint は int、長さ付きフィールドは bytes で返す。固定長フィールドは読み飛ばす。
    """
    fields: list[tuple[int, int | bytes]] = []
    pos = 0
    while pos < len(data):
        tag, pos = read_varint(data, pos)
        number, wire_type = tag >> 3, tag & 7
        if wire_type == 0:
            value, pos = read_varint(data, pos)
            fields.append((number, value))
        elif wire_type == 2:
            length, pos = read_varint(data, pos)
            fields.append((number, data[pos : pos + length]))
            pos += length
        elif wire_type == 1:
            pos += 8
        elif wire_type == 5:
            pos += 4
        else:
            raise ValueError(f"未対応の wire type です: {wire_type}")
    return fields


def to_full_width(ch: str) -> str:
    """ASCII の記号・数字 1 文字を全角形にして返す。「~」は「〜」にする。"""
    if ch == "~":
        return "〜"
    return chr(ord(ch) + 0xFEE0)


def load_google_config(path: Path) -> GoogleConfig:
    """config1.db を読み、ローマ字テーブルと句読点・記号・全角半角の設定を GoogleConfig で返す。"""
    config = GoogleConfig()
    for number, value in read_fields(path.read_bytes()):
        # カスタムローマ字テーブル。1 行が「打鍵<TAB>出力<TAB>残す文字列」
        if number == FIELD_CUSTOM_ROMAN_TABLE and isinstance(value, bytes):
            for line in value.decode("utf-8").splitlines():
                cols = line.split("\t")
                if len(cols) >= 2 and cols[0]:
                    pending = cols[2] if len(cols) >= 3 else ""
                    config.rules.append(GoogleRule(cols[0], cols[1], pending))
        # 句読点と記号の設定
        elif number == FIELD_PUNCTUATION_METHOD and isinstance(value, int):
            config.punctuation_method = value
        elif number == FIELD_SYMBOL_METHOD and isinstance(value, int):
            config.symbol_method = value
        # 文字グループごとの全角半角設定。入力中の形が全角のグループの ASCII 記号・数字を集める
        elif number == FIELD_CHARACTER_FORM_RULES and isinstance(value, bytes):
            sub = dict(read_fields(value))
            group = sub.get(1, b"")
            preedit_form = sub.get(2, FORM_FULL_WIDTH)
            if isinstance(group, bytes) and preedit_form == FORM_FULL_WIDTH:
                for ch in group.decode("utf-8"):
                    if ch == "0":
                        config.full_width_chars.update("0123456789")
                    elif "!" <= ch <= "~" and not ch.isalnum():
                        config.full_width_chars.add(ch)
    return config


def build_chain_table(config: GoogleConfig) -> ChainTable:
    """GoogleConfig を karukan のローマ字テーブルに変換して返す。

    Google 側の規則に、句読点・記号の設定、全角で入力する記号、「n」のあとに
    子音や記号が続いたときに「ん」を確定させる規則を加える。
    """
    # 打鍵が同じ規則は後ろの行を優先する
    by_keys = {rule.keys: rule for rule in config.rules}

    # 句読点と記号の設定は、テーブルの「,」「.」「[」「]」「/」より優先される
    comma, period = PUNCTUATION_BY_METHOD[config.punctuation_method]
    left, right, slash = SYMBOL_BY_METHOD[config.symbol_method]
    for keys, output in ((",", comma), (".", period), ("[", left), ("]", right), ("/", slash)):
        by_keys[keys] = GoogleRule(keys, output)

    # 規則のない ASCII 記号・数字は、Google 側の全角半角設定に合わせて全角にする
    for ch in sorted(config.full_width_chars):
        if ch not in by_keys:
            by_keys[ch] = GoogleRule(ch, to_full_width(ch))

    # 短い打鍵から順に登録する。キーは「最後の 1 打鍵の直前までを打った時点の文字列 + 最後の 1 打鍵」
    # にする。途中の打鍵が別の規則で書き換わっていても、続きの打鍵で目的の出力になる
    table = ChainTable()
    for rule in sorted(by_keys.values(), key=lambda r: len(r.keys)):
        key = table.type_keys(rule.keys[:-1]) + rule.keys[-1]
        value = rule.output + rule.pending
        if key == "n":
            # 「n」単独の規則は登録しない。登録すると「na」が「んa」になる
            continue
        table.rules[key] = value

    # 「n」のあとに「な行」や「ん」にならない文字が来たら「ん」を確定し、その文字を続きとして残す
    for code in range(ord("!"), ord("~") + 1):
        ch = chr(code)
        if ch.isupper() or table.is_key_or_prefix(f"n{ch}"):
            continue
        table.rules[f"n{ch}"] = f"ん{table.type_keys(ch)}"

    return table


def escape(text: str) -> str:
    """TSV に書くために「{」「}」を azooKey 形式の {lbracket} {rbracket} に置き換えて返す。"""
    return (
        text.replace("{", "\0")
        .replace("}", "{rbracket}")
        .replace("\0", "{lbracket}")
    )


def main() -> None:
    """引数を読み、romaji.tsv を書き出す。--try があれば打鍵の結果を表示する。"""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--config-db", type=Path, default=DEFAULT_CONFIG_DB)
    parser.add_argument("--output", type=Path, default=Path("romaji.tsv"))
    parser.add_argument("--try", dest="tries", nargs="*", default=[], metavar="KEYS")
    args = parser.parse_args()

    # 設定を読んでテーブルを組み立てる
    config = load_google_config(args.config_db)
    table = build_chain_table(config)

    # TSV を書き出す
    lines = [f"{escape(key)}\t{escape(value)}" for key, value in table.rules.items()]
    args.output.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"Google 側の規則 {len(config.rules)} 行から {len(lines)} 行を {args.output} に書き出しました")
    print(f"全角にする文字: {''.join(sorted(config.full_width_chars))}")

    # 指定された打鍵を試す
    for keys in args.tries:
        print(f"{keys}\t→ {table.type_keys(keys)}")


if __name__ == "__main__":
    main()
