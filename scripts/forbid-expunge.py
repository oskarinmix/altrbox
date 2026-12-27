#!/usr/bin/env python3
"""Falla si el código de producción usa EXPUNGE o \\Deleted fuera de comentarios."""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC_GLOBS = ("crates/*/src", "src-tauri/src")
EXPUNGE = re.compile(r"expunge\s*\(", re.IGNORECASE)
DELETED = re.compile(r"\\Deleted")


def strip_comments(source: str) -> str:
    """Quita comentarios de Rust y deja literales, para no ocultar usos reales."""
    out: list[str] = []
    i = 0
    n = len(source)
    while i < n:
        ch = source[i]
        nxt = source[i + 1] if i + 1 < n else ""

        if ch == "/" and nxt == "/":
            i += 2
            while i < n and source[i] != "\n":
                i += 1
            continue

        if ch == "/" and nxt == "*":
            i += 2
            depth = 1
            while i < n and depth:
                if source[i] == "/" and i + 1 < n and source[i + 1] == "*":
                    depth += 1
                    i += 2
                    continue
                if source[i] == "*" and i + 1 < n and source[i + 1] == "/":
                    depth -= 1
                    i += 2
                    continue
                i += 1
            out.append(" ")
            continue

        raw = _raw_string_prefix(source, i)
        if raw is not None:
            hashes, start = raw
            end = _raw_string_end(source, start, hashes)
            out.append(source[i:end])
            i = end
            continue

        if ch == '"':
            end = _quoted_end(source, i, '"')
            out.append(source[i:end])
            i = end
            continue

        if ch == "'" and _is_char_literal(source, i):
            end = _quoted_end(source, i, "'")
            out.append(source[i:end])
            i = end
            continue

        out.append(ch)
        i += 1
    return "".join(out)


def _raw_string_prefix(source: str, i: int) -> tuple[int, int] | None:
    n = len(source)
    j = i
    if j < n and source[j] in "bc":
        j += 1
    if j >= n or source[j] != "r":
        return None
    j += 1
    hashes = 0
    while j < n and source[j] == "#":
        hashes += 1
        j += 1
    if j < n and source[j] == '"':
        return hashes, j + 1
    return None


def _raw_string_end(source: str, start: int, hashes: int) -> int:
    closer = '"' + ("#" * hashes)
    found = source.find(closer, start)
    return len(source) if found < 0 else found + len(closer)


def _quoted_end(source: str, start: int, quote: str) -> int:
    i = start + 1
    n = len(source)
    while i < n:
        if source[i] == "\\":
            i += 2
            continue
        if source[i] == quote:
            return i + 1
        i += 1
    return n


def _is_char_literal(source: str, i: int) -> bool:
    # Evita confundir lifetimes ('a) con literales de carácter.
    if i + 1 >= len(source):
        return False
    if source[i + 1] == "\\":
        return True
    return i + 2 < len(source) and source[i + 2] == "'"


def iter_sources() -> list[Path]:
    files: list[Path] = []
    for src in sorted(path for glob in SRC_GLOBS for path in ROOT.glob(glob)):
        if src.is_dir():
            files.extend(sorted(src.rglob("*.rs")))
    return files


def main() -> int:
    hits: list[str] = []
    for path in iter_sources():
        stripped = strip_comments(path.read_text(encoding="utf-8"))
        rel = path.relative_to(ROOT)
        for match in EXPUNGE.finditer(stripped):
            hits.append(f"{rel}: uso prohibido de expunge( cerca de {match.group(0)!r}")
        for match in DELETED.finditer(stripped):
            hits.append(f"{rel}: uso prohibido de \\Deleted")
    if hits:
        print("La búsqueda de EXPUNGE y \\Deleted encontró usos fuera de comentarios:", file=sys.stderr)
        for hit in hits:
            print(f"  {hit}", file=sys.stderr)
        return 1
    print("Sin EXPUNGE ni \\Deleted en crates/*/src ni src-tauri/src fuera de comentarios.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
