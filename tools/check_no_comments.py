import io
import os
import re
import subprocess
import sys
import tokenize
from dataclasses import dataclass
from pathlib import Path


SKIP_DIRS = {".git", "target", "dist", "node_modules", "__pycache__", ".audit"}
SKIP_FILES = {"Cargo.lock"}
SUPPORTED_EXTENSIONS = {
    ".rs",
    ".py",
    ".toml",
    ".yml",
    ".yaml",
    ".ps1",
    ".psm1",
    ".psd1",
    ".sh",
    ".iss",
}
PS_COMMENT_PREFIXES = (" ", "\t", "\r", "\n", ";", "(", ")", "{", "}", "|", "&", ",", "=")
SH_COMMENT_PREFIXES = (" ", "\t", "\r", "\n", ";", "&", "|", "(")
SH_WORD_DELIMITERS = (" ", "\t", "\r", "\n", ";", "&", "|", "<", ">", "(", ")", "#")
YAML_BLOCK_HEADER_RE = re.compile(r"^([|>])([+-]?\d?|\d[+-]?)[ \t]*(#.*)?$")
INNO_SECTION_RE = re.compile(r"^\s*\[([A-Za-z]+)\]\s*$")
YAML_KEY_VALUE_RE = re.compile(r"^(\s*)(?:-\s+)?([A-Za-z0-9_.-]+)\s*:(?:\s+(.*))?$")


@dataclass(frozen=True)
class Finding:
    path: str
    line: int
    col: int
    kind: str


@dataclass
class YamlRunScript:
    line_no: int
    key_indent: int
    lines: list[tuple[int, int, str]]


def strip_bom(text: str) -> str:
    if text.startswith("\ufeff"):
        return text[1:]
    return text


def is_ident_char(ch: str) -> bool:
    return ch.isalnum() or ch == "_"


def scan_rust(text: str, path: str) -> list[Finding]:
    text = strip_bom(text)
    findings: list[Finding] = []
    n = len(text)
    i = 0
    line = 1
    col = 1

    def advance(count: int = 1) -> None:
        nonlocal i, line, col
        for _ in range(count):
            if i >= n:
                return
            if text[i] == "\n":
                line += 1
                col = 1
            else:
                col += 1
            i += 1

    while i < n:
        ch = text[i]

        if ch in ("r", "b", "c") and (i == 0 or not is_ident_char(text[i - 1])):
            prefix_len = 0
            if ch == "r":
                prefix_len = 1
            elif ch in ("b", "c") and i + 1 < n and text[i + 1] == "r":
                prefix_len = 2

            if prefix_len > 0:
                j = i + prefix_len
                while j < n and text[j] == "#":
                    j += 1
                if j < n and text[j] == '"':
                    hashes = j - (i + prefix_len)
                    advance(j - i + 1)
                    closing = '"' + ("#" * hashes)
                    while i < n:
                        if text.startswith(closing, i):
                            advance(len(closing))
                            break
                        advance()
                    continue

        if ch == '"':
            advance()
            while i < n:
                if text[i] == "\\":
                    advance(2 if i + 1 < n else 1)
                    continue
                if text[i] == '"':
                    advance()
                    break
                advance()
            continue

        if ch == "'":
            if i + 1 < n and text[i + 1] == "\\":
                advance(2)
                if i < n:
                    advance()
                while i < n and text[i] not in ("'", "\n", "\r"):
                    advance()
                if i < n and text[i] == "'":
                    advance()
                continue
            if i + 2 < n and text[i + 1] not in ("'", "\n", "\r") and text[i + 2] == "'":
                advance(3)
                continue
            advance()
            continue

        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            findings.append(Finding(path=path, line=line, col=col, kind="//"))
            while i < n and text[i] != "\n":
                advance()
            continue

        if ch == "/" and i + 1 < n and text[i + 1] == "*":
            findings.append(Finding(path=path, line=line, col=col, kind="/*"))
            advance(2)
            depth = 1
            while i < n and depth > 0:
                if text[i] == "/" and i + 1 < n and text[i + 1] == "*":
                    depth += 1
                    advance(2)
                elif text[i] == "*" and i + 1 < n and text[i + 1] == "/":
                    depth -= 1
                    advance(2)
                else:
                    advance()
            continue

        advance()

    return findings


def scan_python(text: str, path: str) -> list[Finding]:
    text = strip_bom(text)
    findings: list[Finding] = []
    reader = io.StringIO(text).readline
    for tok in tokenize.generate_tokens(reader):
        if tok.type == tokenize.COMMENT:
            findings.append(Finding(path=path, line=tok.start[0], col=tok.start[1] + 1, kind="#"))
    return findings


def scan_toml(text: str, path: str) -> list[Finding]:
    text = strip_bom(text)
    findings: list[Finding] = []
    n = len(text)
    i = 0
    line = 1
    col = 1

    def advance(count: int = 1) -> None:
        nonlocal i, line, col
        for _ in range(count):
            if i >= n:
                return
            if text[i] == "\n":
                line += 1
                col = 1
            else:
                col += 1
            i += 1

    while i < n:
        if text.startswith('"""', i):
            advance(3)
            while i < n:
                if text[i] == "\\":
                    advance(2 if i + 1 < n else 1)
                    continue
                if text.startswith('"""', i):
                    quotes = 0
                    while i + quotes < n and text[i + quotes] == '"' and quotes < 5:
                        quotes += 1
                    advance(quotes)
                    break
                advance()
            continue

        if text.startswith("'''", i):
            advance(3)
            while i < n:
                if text.startswith("'''", i):
                    quotes = 0
                    while i + quotes < n and text[i + quotes] == "'" and quotes < 5:
                        quotes += 1
                    advance(quotes)
                    break
                advance()
            continue

        if text[i] == '"':
            advance()
            while i < n and text[i] != "\n":
                if text[i] == "\\":
                    advance(2 if i + 1 < n else 1)
                    continue
                if text[i] == '"':
                    advance()
                    break
                advance()
            continue

        if text[i] == "'":
            advance()
            while i < n and text[i] != "\n":
                if text[i] == "'":
                    advance()
                    break
                advance()
            continue

        if text[i] == "#":
            findings.append(Finding(path=path, line=line, col=col, kind="#"))
            while i < n and text[i] != "\n":
                advance()
            continue

        advance()

    return findings


def scan_powershell(text: str, path: str) -> list[Finding]:
    text = strip_bom(text)
    findings: list[Finding] = []
    n = len(text)
    i = 0
    line = 1
    col = 1

    def advance(count: int = 1) -> None:
        nonlocal i, line, col
        for _ in range(count):
            if i >= n:
                return
            if text[i] == "\n":
                line += 1
                col = 1
            else:
                col += 1
            i += 1

    while i < n:
        ch = text[i]
        if ch == "`" and i + 1 < n:
            advance(2)
            continue

        if ch == "@" and i + 1 < n and text[i + 1] in ('"', "'"):
            quote = text[i + 1]
            j = i + 2
            while j < n and text[j] in (" ", "\t", "\r"):
                j += 1
            if j < n and text[j] == "\n":
                advance(j - i + 1)
                closing = quote + "@"
                while i < n:
                    if col == 1 and text.startswith(closing, i):
                        advance(2)
                        break
                    advance()
                continue

        if ch == "'":
            advance()
            while i < n:
                if text[i] == "'":
                    if i + 1 < n and text[i + 1] == "'":
                        advance(2)
                        continue
                    advance()
                    break
                advance()
            continue

        if ch == '"':
            advance()
            while i < n:
                if text[i] == "`":
                    advance(2 if i + 1 < n else 1)
                    continue
                if text[i] == '"':
                    advance()
                    break
                advance()
            continue

        if text.startswith("<#", i) and (i == 0 or text[i - 1] in PS_COMMENT_PREFIXES):
            findings.append(Finding(path=path, line=line, col=col, kind="<#"))
            advance(2)
            while i < n:
                if text.startswith("#>", i):
                    advance(2)
                    break
                advance()
            continue

        if ch == "#" and (i == 0 or text[i - 1] in PS_COMMENT_PREFIXES):
            findings.append(Finding(path=path, line=line, col=col, kind="#"))
            while i < n and text[i] != "\n":
                advance()
            continue

        advance()

    return findings


def scan_shell(text: str, path: str) -> list[Finding]:
    text = strip_bom(text)
    findings: list[Finding] = []
    n = len(text)
    i = 0
    line = 1
    col = 1
    pending_heredocs: list[tuple[str, bool]] = []

    def advance(count: int = 1) -> None:
        nonlocal i, line, col
        for _ in range(count):
            if i >= n:
                return
            if text[i] == "\n":
                line += 1
                col = 1
            else:
                col += 1
            i += 1

    while i < n:
        ch = text[i]
        if ch == "$" and i + 1 < n and text[i + 1] == "'":
            advance(2)
            while i < n:
                if text[i] == "\\":
                    advance(2 if i + 1 < n else 1)
                    continue
                if text[i] == "'":
                    advance()
                    break
                advance()
            continue

        if ch == "'":
            advance()
            while i < n:
                if text[i] == "'":
                    advance()
                    break
                advance()
            continue

        if ch == '"':
            advance()
            while i < n:
                if text[i] == "\\":
                    advance(2 if i + 1 < n else 1)
                    continue
                if text[i] == '"':
                    advance()
                    break
                advance()
            continue

        if ch == "\\" and i + 1 < n:
            advance(2)
            continue

        if text.startswith("<<", i) and not text.startswith("<<<", i):
            advance(2)
            strip_tabs = False
            if i < n and text[i] == "-":
                strip_tabs = True
                advance()
            while i < n and text[i] in (" ", "\t"):
                advance()
            delimiter_parts: list[str] = []
            while i < n and text[i] not in SH_WORD_DELIMITERS:
                if text[i] == "'":
                    advance()
                    while i < n and text[i] != "'":
                        delimiter_parts.append(text[i])
                        advance()
                    if i < n and text[i] == "'":
                        advance()
                    continue
                if text[i] == '"':
                    advance()
                    while i < n and text[i] != '"':
                        if text[i] == "\\" and i + 1 < n:
                            delimiter_parts.append(text[i + 1])
                            advance(2)
                            continue
                        delimiter_parts.append(text[i])
                        advance()
                    if i < n and text[i] == '"':
                        advance()
                    continue
                if text[i] == "\\" and i + 1 < n:
                    delimiter_parts.append(text[i + 1])
                    advance(2)
                    continue
                delimiter_parts.append(text[i])
                advance()
            delimiter = "".join(delimiter_parts)
            if delimiter:
                pending_heredocs.append((delimiter, strip_tabs))
            continue

        if ch == "#" and (i == 0 or text[i - 1] in SH_COMMENT_PREFIXES):
            findings.append(Finding(path=path, line=line, col=col, kind="#"))
            while i < n and text[i] != "\n":
                advance()
            continue

        if ch == "\n":
            advance()
            if pending_heredocs:
                for delimiter, strip_tabs in pending_heredocs:
                    while i < n:
                        nl = text.find("\n", i)
                        if nl == -1:
                            raw_line = text[i:]
                            step = len(raw_line)
                        else:
                            raw_line = text[i:nl]
                            step = nl - i + 1
                        candidate = raw_line.rstrip("\r")
                        if strip_tabs:
                            candidate = candidate.lstrip("\t")
                        advance(step)
                        if candidate == delimiter:
                            break
                pending_heredocs.clear()
            continue

        advance()

    return findings


def normalize_shell_name(raw_value: str) -> str:
    cleaned = raw_value.strip()
    if len(cleaned) >= 2 and cleaned[0] == cleaned[-1] and cleaned[0] in ("'", '"'):
        cleaned = cleaned[1:-1].strip()
    if not cleaned:
        return ""
    first_token = cleaned.split()[0]
    return Path(first_token).stem.lower()


def scanner_for_shell(shell_name: str):
    if shell_name in ("pwsh", "powershell"):
        return scan_powershell
    if shell_name in ("python", "python3"):
        return scan_python
    return scan_shell


def resolve_yaml_run_shell(
    run_script: YamlRunScript,
    metadata: list[tuple[int, int, str, str]],
) -> str:
    step_shell = ""
    for line_no, indent, key, value in metadata:
        if line_no <= run_script.line_no:
            continue
        if indent < run_script.key_indent:
            break
        if indent == run_script.key_indent and key == "-item":
            break
        if indent == run_script.key_indent and key == "shell":
            step_shell = value
            break

    if not step_shell:
        for line_no, indent, key, value in reversed(metadata):
            if line_no >= run_script.line_no:
                continue
            if indent < run_script.key_indent:
                break
            if indent == run_script.key_indent and key == "shell":
                step_shell = value
                break
            if indent == run_script.key_indent and key == "-item":
                break

    if step_shell:
        return step_shell

    default_shell = ""
    runs_on_shell = ""
    min_indent = run_script.key_indent
    for line_no, indent, key, value in reversed(metadata):
        if line_no >= run_script.line_no:
            continue
        if indent < min_indent:
            if key == "default_shell" and not default_shell:
                default_shell = value
            elif key == "runs-on" and not runs_on_shell:
                runs_on_shell = "pwsh" if "windows" in value.lower() else "bash"
            if key not in ("default_shell", "runs-on"):
                min_indent = indent

    if default_shell:
        return default_shell
    if runs_on_shell:
        return runs_on_shell
    return "bash"


def scan_yaml(text: str, path: str) -> list[Finding]:
    text = strip_bom(text)
    findings: list[Finding] = []
    run_scripts: list[YamlRunScript] = []
    metadata: list[tuple[int, int, str, str]] = []
    lines = text.splitlines(keepends=True)
    n = len(text)
    i = 0
    line = 1
    col = 1
    in_single = False
    in_double = False
    at_scalar_start = True
    flow_depth = 0
    context_stack: list[tuple[int, str]] = []

    def advance(count: int = 1) -> None:
        nonlocal i, line, col
        for _ in range(count):
            if i >= n:
                return
            if text[i] == "\n":
                line += 1
                col = 1
            else:
                col += 1
            i += 1

    def record_line_metadata(line_no: int) -> None:
        raw = lines[line_no - 1].rstrip("\r\n")
        stripped = raw.lstrip(" ")
        if not stripped or stripped.startswith("#"):
            return
        indent = len(raw) - len(stripped)
        if stripped.startswith("- ") or stripped == "-":
            item_indent = indent + 2
            metadata.append((line_no, item_indent, "-item", ""))
        match = YAML_KEY_VALUE_RE.match(raw)
        if not match:
            return
        key = match.group(2)
        value = (match.group(3) or "").strip()
        key_indent = indent + 2 if stripped.startswith("- ") else indent
        while context_stack and context_stack[-1][0] >= key_indent:
            context_stack.pop()
        if key == "shell":
            shell_name = normalize_shell_name(value)
            parent_keys = [k for _, k in context_stack]
            if len(parent_keys) >= 2 and parent_keys[-2:] == ["defaults", "run"]:
                defaults_indent = context_stack[-2][0]
                metadata.append((line_no, defaults_indent, "default_shell", shell_name))
            else:
                metadata.append((line_no, key_indent, "shell", shell_name))
        elif key == "runs-on":
            metadata.append((line_no, key_indent, "runs-on", value))
        elif key == "run" and value and not value.startswith(("|", ">", "'", '"')):
            value_col = raw.find(value, raw.find(":") + 1)
            run_scripts.append(
                YamlRunScript(
                    line_no=line_no,
                    key_indent=key_indent,
                    lines=[(line_no, max(0, value_col), value)],
                )
            )
        if not value or value.startswith(("|", ">")):
            context_stack.append((key_indent, key))

    last_recorded_line = 0

    while i < n:
        if not in_single and not in_double and line != last_recorded_line:
            record_line_metadata(line)
            last_recorded_line = line

        ch = text[i]

        if in_single:
            if ch == "'":
                if i + 1 < n and text[i + 1] == "'":
                    advance(2)
                    continue
                in_single = False
            advance()
            continue

        if in_double:
            if ch == "\\":
                advance(2 if i + 1 < n else 1)
                continue
            if ch == '"':
                in_double = False
            advance()
            continue

        if ch == "#" and (i == 0 or text[i - 1] in (" ", "\t", "\n", "\r")):
            findings.append(Finding(path=path, line=line, col=col, kind="#"))
            while i < n and text[i] != "\n":
                advance()
            continue

        if ch == "'" and at_scalar_start:
            quote_line = line
            quote_col = col
            start_idx = i + 1
            in_single = True
            at_scalar_start = False
            advance()
            while i < n and in_single:
                if text[i] == "'":
                    if i + 1 < n and text[i + 1] == "'":
                        advance(2)
                        continue
                    end_idx = i
                    in_single = False
                    advance()
                    raw_line = lines[quote_line - 1].rstrip("\r\n")
                    match = YAML_KEY_VALUE_RE.match(raw_line)
                    if match and match.group(2) == "run":
                        stripped = raw_line.lstrip(" ")
                        indent = len(raw_line) - len(stripped)
                        key_indent = indent + 2 if stripped.startswith("- ") else indent
                        inner = text[start_idx:end_idx].replace("''", "'")
                        inner_lines = [
                            (quote_line + idx, quote_col if idx == 0 else 0, part)
                            for idx, part in enumerate(inner.split("\n"))
                        ]
                        run_scripts.append(
                            YamlRunScript(
                                line_no=quote_line,
                                key_indent=key_indent,
                                lines=inner_lines,
                            )
                        )
                    break
                advance()
            continue

        if ch == '"' and at_scalar_start:
            quote_line = line
            quote_col = col
            start_idx = i + 1
            in_double = True
            at_scalar_start = False
            advance()
            while i < n and in_double:
                if text[i] == "\\":
                    advance(2 if i + 1 < n else 1)
                    continue
                if text[i] == '"':
                    end_idx = i
                    in_double = False
                    advance()
                    raw_line = lines[quote_line - 1].rstrip("\r\n")
                    match = YAML_KEY_VALUE_RE.match(raw_line)
                    if match and match.group(2) == "run":
                        stripped = raw_line.lstrip(" ")
                        indent = len(raw_line) - len(stripped)
                        key_indent = indent + 2 if stripped.startswith("- ") else indent
                        inner = text[start_idx:end_idx]
                        inner_lines = [
                            (quote_line + idx, quote_col if idx == 0 else 0, part)
                            for idx, part in enumerate(inner.split("\n"))
                        ]
                        run_scripts.append(
                            YamlRunScript(
                                line_no=quote_line,
                                key_indent=key_indent,
                                lines=inner_lines,
                            )
                        )
                    break
                advance()
            continue

        if ch in ("|", ">") and at_scalar_start and flow_depth == 0:
            nl = text.find("\n", i)
            rest = text[i:nl] if nl != -1 else text[i:]
            header_match = YAML_BLOCK_HEADER_RE.match(rest.rstrip("\r"))
            if header_match:
                header_line = line
                if header_match.group(3):
                    comment_offset = rest.find("#")
                    findings.append(
                        Finding(
                            path=path,
                            line=header_line,
                            col=col + comment_offset,
                            kind="#",
                        )
                    )
                raw_header = lines[header_line - 1].rstrip("\r\n")
                stripped_header = raw_header.lstrip(" ")
                parent_indent = len(raw_header) - len(stripped_header)
                key_match = YAML_KEY_VALUE_RE.match(raw_header)
                is_run_block = bool(key_match and key_match.group(2) == "run")
                key_indent = parent_indent + 2 if stripped_header.startswith("- ") else parent_indent

                indicator = header_match.group(2) or ""
                explicit_digits = [int(c) for c in indicator if c.isdigit() and c != "0"]
                min_indent = parent_indent + explicit_digits[0] if explicit_digits else parent_indent + 1

                if nl == -1:
                    advance(len(rest))
                    break
                advance(nl - i + 1)

                collected: list[tuple[int, int, str]] = []
                content_indent: int | None = (
                    parent_indent + explicit_digits[0] if explicit_digits else None
                )
                while i < n:
                    next_nl = text.find("\n", i)
                    raw_block_line = text[i:next_nl] if next_nl != -1 else text[i:]
                    clean_block_line = raw_block_line.rstrip("\r")
                    if not clean_block_line.strip():
                        collected.append((line, content_indent or 0, ""))
                        advance(len(raw_block_line) + (1 if next_nl != -1 else 0))
                        continue
                    line_indent = len(clean_block_line) - len(clean_block_line.lstrip(" "))
                    if line_indent < min_indent:
                        break
                    if content_indent is None:
                        content_indent = line_indent
                    dedent = min(content_indent, line_indent)
                    collected.append((line, dedent, clean_block_line[dedent:]))
                    advance(len(raw_block_line) + (1 if next_nl != -1 else 0))

                if is_run_block and collected:
                    run_scripts.append(
                        YamlRunScript(
                            line_no=header_line,
                            key_indent=key_indent,
                            lines=collected,
                        )
                    )
                at_scalar_start = True
                continue

        if ch == "\n":
            at_scalar_start = True
            advance()
            continue

        if ch in (" ", "\t", "\r"):
            advance()
            continue

        if ch in ("[", "{"):
            flow_depth += 1
            at_scalar_start = True
            advance()
            continue

        if ch in ("]", "}"):
            flow_depth = max(0, flow_depth - 1)
            at_scalar_start = False
            advance()
            continue

        if ch == "," and flow_depth > 0:
            at_scalar_start = True
            advance()
            continue

        if ch == ":":
            next_ch = text[i + 1] if i + 1 < n else ""
            if flow_depth > 0 or next_ch in ("", " ", "\t", "\r", "\n"):
                at_scalar_start = True
            else:
                at_scalar_start = False
            advance()
            continue

        if ch in ("-", "?") and at_scalar_start:
            next_ch = text[i + 1] if i + 1 < n else ""
            if next_ch in ("", " ", "\t", "\r", "\n"):
                at_scalar_start = True
            else:
                at_scalar_start = False
            advance()
            continue

        at_scalar_start = False
        advance()

    for run_script in run_scripts:
        shell_name = resolve_yaml_run_shell(run_script, metadata)
        scanner = scanner_for_shell(shell_name)
        script_text = "\n".join(content for _, _, content in run_script.lines)
        for sub_finding in scanner(script_text, path):
            if 1 <= sub_finding.line <= len(run_script.lines):
                yaml_line, col_offset, _ = run_script.lines[sub_finding.line - 1]
                findings.append(
                    Finding(
                        path=path,
                        line=yaml_line,
                        col=col_offset + sub_finding.col,
                        kind=sub_finding.kind,
                    )
                )

    return sorted(set(findings), key=lambda f: (f.line, f.col, f.kind))


def scan_gitignore(text: str, path: str) -> list[Finding]:
    text = strip_bom(text)
    findings: list[Finding] = []
    for line_no, raw_line in enumerate(text.splitlines(), start=1):
        if raw_line.startswith("#"):
            findings.append(Finding(path=path, line=line_no, col=1, kind="#"))
    return findings


def scan_inno_directive(line: str, path: str, line_no: int) -> list[Finding]:
    quote = None
    for col, ch in enumerate(line):
        if quote:
            if ch == quote:
                quote = None
        elif ch in "\"'":
            quote = ch
        elif line.startswith("//", col) or line.startswith("/*", col):
            return [Finding(path=path, line=line_no, col=col + 1, kind=line[col : col + 2])]
    return []


def scan_inno_code(line: str, path: str, line_no: int, depth: str | None) -> tuple[list[Finding], str | None]:
    findings: list[Finding] = []
    col = 0
    in_string = False
    while col < len(line):
        if depth is not None:
            closing = line.find(depth, col)
            if closing < 0:
                return findings, depth
            col = closing + len(depth)
            depth = None
            continue
        if in_string:
            in_string = line[col] != "'"
            col += 1
            continue
        if line[col] == "'":
            in_string = True
        elif line.startswith("//", col):
            findings.append(Finding(path=path, line=line_no, col=col + 1, kind="//"))
            return findings, None
        elif line.startswith("(*", col):
            findings.append(Finding(path=path, line=line_no, col=col + 1, kind="(*"))
            depth = "*)"
        elif line[col] == "{" and not line.startswith("{#", col):
            findings.append(Finding(path=path, line=line_no, col=col + 1, kind="{"))
            depth = "}"
        col += 1
    return findings, depth


def scan_inno(text: str, path: str) -> list[Finding]:
    text = strip_bom(text)
    findings: list[Finding] = []
    section = ""
    depth = None
    for line_no, line in enumerate(text.splitlines(), start=1):
        stripped = line.lstrip()
        offset = len(line) - len(stripped) + 1
        if depth is None:
            header = INNO_SECTION_RE.match(line)
            if header:
                section = header.group(1).lower()
                continue
            if stripped.startswith("#"):
                findings.extend(scan_inno_directive(line, path, line_no))
                continue
        if section == "code":
            code_findings, depth = scan_inno_code(line, path, line_no, depth)
            findings.extend(code_findings)
        elif stripped.startswith(";") or stripped.startswith("//"):
            findings.append(Finding(path=path, line=line_no, col=offset, kind=";" if stripped.startswith(";") else "//"))
    return findings


def scan_file(path: Path) -> list[Finding]:
    if path.name in SKIP_FILES:
        return []
    if path.name == ".gitignore":
        return scan_gitignore(path.read_text(encoding="utf-8-sig"), path.as_posix())

    ext = path.suffix.lower()
    if ext not in SUPPORTED_EXTENSIONS:
        return []

    text = path.read_text(encoding="utf-8-sig")
    display = path.as_posix()
    if ext == ".rs":
        return scan_rust(text, display)
    if ext == ".py":
        return scan_python(text, display)
    if ext == ".toml":
        return scan_toml(text, display)
    if ext in (".yml", ".yaml"):
        return scan_yaml(text, display)
    if ext in (".ps1", ".psm1", ".psd1"):
        return scan_powershell(text, display)
    if ext == ".sh":
        return scan_shell(text, display)
    if ext == ".iss":
        return scan_inno(text, display)
    return []


def collect_repo_files(root: Path) -> list[Path]:
    result = subprocess.run(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"],
        cwd=root,
        capture_output=True,
        check=False,
    )
    if result.returncode == 0:
        paths: list[Path] = []
        for raw in result.stdout.split(b"\0"):
            if not raw:
                continue
            rel = Path(raw.decode("utf-8"))
            if any(part in SKIP_DIRS for part in rel.parts):
                continue
            full = root / rel
            if full.is_file():
                paths.append(full)
        return sorted(paths)

    paths = []
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS]
        for filename in filenames:
            paths.append(Path(dirpath) / filename)
    return sorted(paths)


def collect_targets(args: list[str]) -> list[Path]:
    if not args:
        return collect_repo_files(Path.cwd())

    paths: list[Path] = []
    for raw in args:
        target = Path(raw)
        if target.is_file():
            paths.append(target)
        elif target.is_dir():
            for dirpath, dirnames, filenames in os.walk(target):
                dirnames[:] = [d for d in dirnames if d not in SKIP_DIRS]
                for filename in filenames:
                    paths.append(Path(dirpath) / filename)
        else:
            raise FileNotFoundError(f"Path not found: {raw}")
    return sorted(paths)


def run_self_test() -> int:
    rust_clean = "\n".join(
        [
            "#[derive(Debug)]",
            "pub struct Demo<'a> {",
            "    pub url: &'a str,",
            "}",
            "pub fn run<'a>(s: &'a str) -> (&'a str, &'static str, &'static [u8], char, char) {",
            '    let a = "https://example.com/*not*/";',
            '    let b = r#"// raw string /* nope */"#;',
            '    let c = br##"quote "# // still raw"##;',
            "    let q = '\"';",
            "    let e = '\\'';",
            "    let r#type = s;",
            "    (r#type, a, c, q, e)",
            "}",
        ]
    )
    assert scan_rust(rust_clean, "clean.rs") == [], "clean Rust triggered false positive"

    rust_dirty = "\n".join(
        [
            "\ufefffn a() { let q = '\"'; } // line comment",
            "/// doc comment",
            "fn b() { /* outer /* inner */ still */ let x = 1; }",
            "fn c<'a>(s: &'a str) -> &'a str { s } // after lifetime",
        ]
    )
    rust_findings = scan_rust(rust_dirty, "dirty.rs")
    assert [(f.line, f.kind) for f in rust_findings] == [
        (1, "//"),
        (2, "//"),
        (3, "/*"),
        (4, "//"),
    ], f"unexpected Rust findings: {rust_findings}"

    toml_clean = "\n".join(
        [
            '\ufeffname = "sam"',
            'url = "https://example.com/#anchor"',
            "literal = '# not a comment'",
            'multi = """',
            "# still inside string",
            '"""',
            'four_end = """ends with quote""""',
            'five_end = """ends with two"""""',
            "lit_four = '''ends with quote''''",
            "lit_five = '''ends with two'''''",
        ]
    )
    assert scan_toml(toml_clean, "Cargo.toml") == [], "clean TOML triggered false positive"

    toml_dirty = "\n".join(
        [
            '\ufeffname = "sam" # trailing comment',
            'four_end = """ends with quote"""" # after four quotes',
            'five_end = """ends with two""""" # after five quotes',
            "lit_four = '''ends with quote'''' # after four literal quotes",
            "lit_five = '''ends with two''''' # after five literal quotes",
        ]
    )
    toml_findings = scan_toml(toml_dirty, "Cargo.toml")
    assert [(f.line, f.kind) for f in toml_findings] == [
        (1, "#"),
        (2, "#"),
        (3, "#"),
        (4, "#"),
        (5, "#"),
    ], f"unexpected TOML findings: {toml_findings}"

    yaml_clean = "\n".join(
        [
            "\ufeffname: CI",
            "env:",
            '  COLOR: "#ffffff"',
            "  TAG: foo#bar",
            "  NOTE: Don't break plain scalars",
            '  MULTILINE: "line 1',
            "    # inside double quoted scalar",
            '    line 3"',
            "  SINGLE_MULTI: 'it''s",
            "    # inside single quoted scalar",
            "    ok'",
            "jobs:",
            "  build:",
            "    runs-on: windows-latest",
            "    defaults:",
            "      run:",
            "        shell: pwsh",
            "    steps:",
            "      - name: Clean script",
            "        run: |",
            "          Write-Output foo#bar",
            '          Write-Output "# in string"',
            "      - name: Clean heredoc",
            "        run: |",
            "          cat <<EOF",
            "          # inside heredoc",
            "          EOF",
            "        shell: bash",
        ]
    )
    assert scan_yaml(yaml_clean, "ci.yml") == [], f"clean YAML triggered false positive: {scan_yaml(yaml_clean, 'ci.yml')}"

    yaml_dirty = "\n".join(
        [
            "\ufeff# full line after BOM",
            "name: Don't break # after apostrophe",
            'msg: "line 1',
            "  # inside quote",
            '  line 2" # after multiline quote',
            "jobs:",
            "  build:",
            "    runs-on: windows-latest",
            "    steps:",
            "      - name: PowerShell run",
            "        run: |",
            "          Write-Output ok",
            "          # script comment",
            "          <# block comment #>",
            "      - name: Quoted run",
            '        run: "Write-Output ok # quoted run comment"',
        ]
    )
    yaml_findings = scan_yaml(yaml_dirty, "ci.yml")
    assert [(f.line, f.kind) for f in yaml_findings] == [
        (1, "#"),
        (2, "#"),
        (5, "#"),
        (13, "#"),
        (14, "<#"),
        (16, "#"),
    ], f"unexpected YAML findings: {yaml_findings}"

    py_clean = '\ufeffx = "# not a comment"\ny = """\n# still string\n"""\n'
    assert scan_python(py_clean, "clean.py") == [], "clean Python triggered false positive"
    py_dirty = "\ufeff# bom comment\nx = 1 # comment\n"
    assert [(f.line, f.kind) for f in scan_python(py_dirty, "dirty.py")] == [(1, "#"), (2, "#")]

    ps_clean = "\n".join(
        [
            '\ufeff$a = "# not a comment"',
            "$b = '# also string'",
            '$c = @"',
            "# here-string",
            '"@',
            "Write-Output foo#bar",
            "Write-Output https://example.com/#frag",
            "Write-Output `#escaped",
        ]
    )
    assert scan_powershell(ps_clean, "clean.ps1") == [], "clean PowerShell triggered false positive"
    ps_dirty = "\ufeff<# block #>\n$x = 1 # trailing\nWrite-Output a;#after semi\n"
    assert [(f.line, f.kind) for f in scan_powershell(ps_dirty, "dirty.ps1")] == [
        (1, "<#"),
        (2, "#"),
        (3, "#"),
    ]

    sh_clean = "\n".join(
        [
            '\ufeffecho "a # b"',
            "echo ${#arr[@]}",
            "cat <<'EOF'",
            "# inside quoted heredoc",
            "EOF",
            "cat <<-END",
            "\t# inside tab-stripped heredoc",
            "\tEND",
            "echo <<< '# here-string'",
        ]
    )
    assert scan_shell(sh_clean, "clean.sh") == [], "clean Shell triggered false positive"
    sh_dirty = "\n".join(
        [
            "\ufeffcat <<EOF # comment on heredoc line",
            "# inside heredoc",
            "EOF",
            "echo ok # after heredoc",
        ]
    )
    assert [(f.line, f.kind) for f in scan_shell(sh_dirty, "dirty.sh")] == [
        (1, "#"),
        (4, "#"),
    ]

    inno_clean = "\n".join(
        [
            "\ufeff#if Ver < EncodeVer(7, 1, 1)",
            '  #error "Inno // 7 /* needed"',
            "#endif",
            "[Setup]",
            "AppId={{37003A77-E45C-43A7-B53B-91A2048FA46B}",
            "DefaultDirName={autopf}\\{#AppName}",
            'Source: "x;y.txt"; DestDir: "{app}"',
            "[Code]",
            "function Name: String;",
            "begin",
            "  Result := '{not a comment} // (* nor this *)' + '{#AppName}';",
            "end;",
        ]
    )
    assert scan_inno(inno_clean, "clean.iss") == [], f"clean Inno triggered false positive: {scan_inno(inno_clean, 'clean.iss')}"
    inno_dirty = "\n".join(
        [
            "\ufeff; leading comment",
            "#define A 1 // directive comment",
            "[Setup]",
            "  // slash comment",
            "AppName=SAL",
            "[Code]",
            "procedure A; // trailing",
            "begin { brace",
            "  still } Exit; (* star",
            "  *) Exit;",
            "end;",
        ]
    )
    assert [(f.line, f.kind) for f in scan_inno(inno_dirty, "dirty.iss")] == [
        (1, ";"),
        (2, "//"),
        (4, "//"),
        (7, "//"),
        (8, "{"),
        (9, "(*"),
    ], f"unexpected Inno findings: {scan_inno(inno_dirty, 'dirty.iss')}"

    assert [(f.line, f.kind) for f in scan_gitignore("\ufeff# bom ignore\n", ".gitignore")] == [
        (1, "#")
    ]

    print("check_no_comments self-test passed")
    return 0


def main(argv: list[str]) -> int:
    if argv == ["--self-test"]:
        return run_self_test()

    findings: list[Finding] = []
    for path in collect_targets(argv):
        findings.extend(scan_file(path))

    if findings:
        for finding in findings:
            print(f"{finding.path}:{finding.line}:{finding.col}: forbidden {finding.kind} comment")
        print(f"Found {len(findings)} forbidden comment(s).")
        return 1

    print("No forbidden comments found.")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
