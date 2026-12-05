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
}
YAML_BLOCK_SCALAR_RE = re.compile(r"(?:^|[:\s])([|>][+-]?\d*|\d*[|>][+-]?)\s*$")


@dataclass(frozen=True)
class Finding:
    path: str
    line: int
    col: int
    kind: str


def is_ident_char(ch: str) -> bool:
    return ch.isalnum() or ch == "_"


def scan_rust(text: str, path: str) -> list[Finding]:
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
    findings: list[Finding] = []
    reader = io.StringIO(text).readline
    for tok in tokenize.generate_tokens(reader):
        if tok.type == tokenize.COMMENT:
            findings.append(Finding(path=path, line=tok.start[0], col=tok.start[1] + 1, kind="#"))
    return findings


def scan_toml(text: str, path: str) -> list[Finding]:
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
                    advance(3)
                    break
                advance()
            continue

        if text.startswith("'''", i):
            advance(3)
            while i < n:
                if text.startswith("'''", i):
                    advance(3)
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


def scan_yaml(text: str, path: str) -> list[Finding]:
    findings: list[Finding] = []
    block_indent: int | None = None

    for line_no, raw_line in enumerate(text.splitlines(), start=1):
        stripped = raw_line.strip()
        if block_indent is not None:
            if not stripped:
                continue
            indent = len(raw_line) - len(raw_line.lstrip(" "))
            if indent > block_indent:
                continue
            block_indent = None

        in_single = False
        in_double = False
        i = 0
        length = len(raw_line)
        comment_col: int | None = None

        while i < length:
            ch = raw_line[i]
            if in_single:
                if ch == "'":
                    if i + 1 < length and raw_line[i + 1] == "'":
                        i += 2
                        continue
                    in_single = False
                i += 1
                continue
            if in_double:
                if ch == "\\":
                    i += 2
                    continue
                if ch == '"':
                    in_double = False
                i += 1
                continue

            if ch == "'":
                in_single = True
                i += 1
                continue
            if ch == '"':
                in_double = True
                i += 1
                continue
            if ch == "#" and (i == 0 or raw_line[i - 1] in (" ", "\t")):
                comment_col = i + 1
                break
            i += 1

        if comment_col is not None:
            findings.append(Finding(path=path, line=line_no, col=comment_col, kind="#"))
            continue

        if stripped and YAML_BLOCK_SCALAR_RE.search(stripped):
            block_indent = len(raw_line) - len(raw_line.lstrip(" "))

    return findings


def scan_powershell(text: str, path: str) -> list[Finding]:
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

        if text.startswith("<#", i):
            findings.append(Finding(path=path, line=line, col=col, kind="<#"))
            advance(2)
            while i < n:
                if text.startswith("#>", i):
                    advance(2)
                    break
                advance()
            continue

        if ch == "#":
            findings.append(Finding(path=path, line=line, col=col, kind="#"))
            while i < n and text[i] != "\n":
                advance()
            continue

        advance()

    return findings


def scan_shell(text: str, path: str) -> list[Finding]:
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
        if ch == "#" and (i == 0 or text[i - 1] in (" ", "\t", "\n", ";", "&", "|", "(")):
            findings.append(Finding(path=path, line=line, col=col, kind="#"))
            while i < n and text[i] != "\n":
                advance()
            continue
        advance()

    return findings


def scan_gitignore(text: str, path: str) -> list[Finding]:
    findings: list[Finding] = []
    for line_no, raw_line in enumerate(text.splitlines(), start=1):
        if raw_line.startswith("#"):
            findings.append(Finding(path=path, line=line_no, col=1, kind="#"))
    return findings


def scan_file(path: Path) -> list[Finding]:
    if path.name in SKIP_FILES:
        return []
    if path.name == ".gitignore":
        return scan_gitignore(path.read_text(encoding="utf-8"), path.as_posix())

    ext = path.suffix.lower()
    if ext not in SUPPORTED_EXTENSIONS:
        return []

    text = path.read_text(encoding="utf-8")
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
            "fn a() { let q = '\"'; } // line comment",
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

    toml_clean = '\n'.join(
        [
            'name = "sam"',
            'url = "https://example.com/#anchor"',
            "literal = '# not a comment'",
            'multi = """',
            "# still inside string",
            '"""',
        ]
    )
    assert scan_toml(toml_clean, "Cargo.toml") == [], "clean TOML triggered false positive"
    toml_dirty = 'name = "sam" # trailing comment\n'
    assert [(f.line, f.kind) for f in scan_toml(toml_dirty, "Cargo.toml")] == [(1, "#")]

    yaml_clean = "\n".join(
        [
            "name: CI",
            "env:",
            '  COLOR: "#ffffff"',
            "  TAG: foo#bar",
            "steps:",
            "  - run: |",
            "      echo ok",
            '      echo "# in block"',
        ]
    )
    assert scan_yaml(yaml_clean, "ci.yml") == [], "clean YAML triggered false positive"
    yaml_dirty = "name: CI # comment\n# full line\n"
    assert [(f.line, f.kind) for f in scan_yaml(yaml_dirty, "ci.yml")] == [(1, "#"), (2, "#")]

    py_clean = 'x = "# not a comment"\ny = """\n# still string\n"""\n'
    assert scan_python(py_clean, "clean.py") == [], "clean Python triggered false positive"
    py_dirty = "x = 1 # comment\n"
    assert [(f.line, f.kind) for f in scan_python(py_dirty, "dirty.py")] == [(1, "#")]

    ps_clean = '$a = "# not a comment"\n$b = \'# also string\'\n$c = @"\n# here-string\n"@\n'
    assert scan_powershell(ps_clean, "clean.ps1") == [], "clean PowerShell triggered false positive"
    ps_dirty = "<# block #>\n$x = 1 # trailing\n"
    assert [(f.line, f.kind) for f in scan_powershell(ps_dirty, "dirty.ps1")] == [
        (1, "<#"),
        (2, "#"),
    ]

    sh_clean = 'echo "a # b"\necho ${#arr[@]}\n'
    assert scan_shell(sh_clean, "clean.sh") == [], "clean Shell triggered false positive"
    sh_dirty = "echo ok # comment\n"
    assert [(f.line, f.kind) for f in scan_shell(sh_dirty, "dirty.sh")] == [(1, "#")]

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
