import pathlib
import re
import sys

COND = "eq|ne|cs|hs|cc|lo|mi|pl|vs|vc|hi|ls|ge|lt|gt|le|al"
RULES = [
    (re.compile(rf"\b(ldm|stm)({COND})(ia|ib|da|db|fd|ed|fa|ea)\b", re.I), r"\1\3\2"),
    (re.compile(rf"\b(ldr|str)({COND})(sb|sh|bt|b|h|d|t)\b", re.I), r"\1\3\2"),
    (
        re.compile(
            rf"\b(add|adc|sub|sbc|rsb|rsc|and|orr|eor|bic|mov|mvn|mul|mla|lsl|lsr|asr|ror|umull|smull|umlal|smlal)({COND})s\b",
            re.I,
        ),
        r"\1s\2",
    ),
]

for root in sys.argv[1:]:
    for path in pathlib.Path(root).rglob("*"):
        if path.suffix not in (".s", ".S") or not path.is_file():
            continue
        text = path.read_text(errors="surrogateescape")
        new = text
        for pattern, replacement in RULES:
            new = pattern.sub(replacement, new)
        if new != text:
            path.write_text(new, errors="surrogateescape")
            print("unified", path)
