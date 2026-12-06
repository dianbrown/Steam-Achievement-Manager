import argparse
import hashlib
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import tomllib
import zlib
from pathlib import Path


ROOT = Path(__file__).resolve().parent.parent
CARGO_MANIFEST = ROOT / "Cargo.toml"
BRAND_ICON = ROOT / "assets" / "sal.ico"
INSTALLER_SCRIPT = ROOT / "installer" / "sal.iss"
EXE_NAME = "sal.exe"
SETUP_STEM = "SAL-Setup-x64"
SETUP_NAME = f"{SETUP_STEM}.exe"
ARTIFACT_NAMES = (EXE_NAME, SETUP_NAME)
SMALL_ART_SIZES = (64, 256)
LARGE_ART_SIZE = (410, 785)
LARGE_ART_ICON = 256
INNO_SETUP_DIR = "Inno Setup 7"
SEMVER_RE = re.compile(
    r"^(?P<core>(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*))"
    r"(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$"
)
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
PE_MAGIC = b"PE\x00\x00"
MACHINE_AMD64 = 0x8664
PE32_PLUS_MAGIC = 0x020B
IMAGE_FILE_EXECUTABLE_IMAGE = 0x0002
IMAGE_FILE_DLL = 0x2000


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(65536), b""):
            digest.update(chunk)
    return digest.hexdigest()


def verify_pe_executable(path: Path, expected_name: str) -> int:
    if not path.is_file():
        raise FileNotFoundError(f"Expected binary not found: {path}")
    if path.name.lower() != expected_name.lower():
        raise ValueError(f"Expected binary named {expected_name}, got {path.name}")
    size = path.stat().st_size
    with path.open("rb") as handle:
        dos = handle.read(64)
        if len(dos) != 64 or dos[:2] != b"MZ":
            raise ValueError(f"Missing DOS header in {path}")
        offset = int.from_bytes(dos[60:64], "little")
        if offset < 64 or offset + 26 > size:
            raise ValueError(f"Invalid PE header offset in {path}")
        handle.seek(offset)
        header = handle.read(26)
        if len(header) != 26 or header[:4] != PE_MAGIC:
            raise ValueError(f"Missing PE signature in {path}")
        machine = int.from_bytes(header[4:6], "little")
        optional_size = int.from_bytes(header[20:22], "little")
        characteristics = int.from_bytes(header[22:24], "little")
        optional_magic = int.from_bytes(header[24:26], "little")
        if machine != MACHINE_AMD64 or optional_size < 2 or optional_magic != PE32_PLUS_MAGIC:
            raise ValueError(f"Expected a Windows x64 PE image in {path}")
        if (characteristics & IMAGE_FILE_EXECUTABLE_IMAGE) == 0:
            raise ValueError(f"PE image is not marked executable in {path}")
        if (characteristics & IMAGE_FILE_DLL) != 0:
            raise ValueError(f"Expected an executable, not a DLL in {path}")
    return size


def parse_version(text: str) -> tuple[str, str]:
    match = SEMVER_RE.match(text)
    if match is None:
        raise ValueError(f"Package version is not semantic: {text!r}")
    return text, match["core"]


def cargo_version(manifest: Path) -> tuple[str, str]:
    with manifest.open("rb") as handle:
        package = tomllib.load(handle).get("package", {})
    version = package.get("version")
    if not isinstance(version, str):
        raise ValueError(f"No [package] version in {manifest}")
    return parse_version(version)


def check_tag(tag: str, version: str) -> None:
    if tag != f"v{version}":
        raise ValueError(f"Tag {tag!r} does not match package version {version!r}; expected 'v{version}'")


def prepare_out_dir(out_dir: Path) -> None:
    out_dir.mkdir(parents=True, exist_ok=True)
    canonical = {name.lower(): name for name in ARTIFACT_NAMES}
    for entry in out_dir.iterdir():
        name = canonical.get(entry.name.lower())
        if name is None or not entry.is_file():
            raise ValueError(f"Choose a dedicated output directory holding only {', '.join(ARTIFACT_NAMES)}: {out_dir}")
        if entry.name != name:
            entry.rename(out_dir / name)


def stage_executable(source: Path, out_dir: Path) -> Path:
    verify_pe_executable(source, EXE_NAME)
    prepare_out_dir(out_dir)
    destination = out_dir / EXE_NAME
    if not (destination.exists() and os.path.samefile(source, destination)):
        shutil.copy2(source, destination)
    verify_pe_executable(destination, EXE_NAME)
    return destination


def read_icon_frames(path: Path) -> dict[int, bytes]:
    data = path.read_bytes()
    reserved, kind, count = struct.unpack_from("<HHH", data, 0)
    if reserved != 0 or kind != 1 or count == 0:
        raise ValueError(f"Not a Windows icon: {path}")
    frames: dict[int, bytes] = {}
    for index in range(count):
        width, height, _, _, _, _, size, offset = struct.unpack_from("<BBBBHHII", data, 6 + 16 * index)
        image = data[offset : offset + size]
        if image.startswith(PNG_SIGNATURE) and width == height:
            frames[width or 256] = image
    return frames


def decode_rgba_png(data: bytes) -> tuple[int, int, list[bytes]]:
    if not data.startswith(PNG_SIGNATURE):
        raise ValueError("Not a PNG image")
    position = len(PNG_SIGNATURE)
    header = None
    compressed = bytearray()
    while position < len(data):
        (length,) = struct.unpack_from(">I", data, position)
        kind = data[position + 4 : position + 8]
        body = data[position + 8 : position + 8 + length]
        position += 12 + length
        if kind == b"IHDR":
            header = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            compressed += body
        elif kind == b"IEND":
            break
    if header is None or header[2:] != (8, 6, 0, 0, 0):
        raise ValueError("Expected an 8-bit RGBA, non-interlaced PNG")
    width, height = header[0], header[1]
    raw = zlib.decompress(bytes(compressed))
    stride = width * 4
    rows: list[bytes] = []
    previous = bytearray(stride)
    for y in range(height):
        start = y * (stride + 1)
        method = raw[start]
        line = bytearray(raw[start + 1 : start + 1 + stride])
        for x in range(stride):
            left = line[x - 4] if x >= 4 else 0
            up = previous[x]
            corner = previous[x - 4] if x >= 4 else 0
            if method == 1:
                predictor = left
            elif method == 2:
                predictor = up
            elif method == 3:
                predictor = (left + up) >> 1
            elif method == 4:
                estimate = left + up - corner
                distances = (abs(estimate - left), abs(estimate - up), abs(estimate - corner))
                predictor = (left, up, corner)[distances.index(min(distances))]
            elif method == 0:
                predictor = 0
            else:
                raise ValueError(f"Unknown PNG filter {method}")
            line[x] = (line[x] + predictor) & 0xFF
        rows.append(bytes(line))
        previous = line
    return width, height, rows


def encode_rgba_png(width: int, height: int, rows: list[bytes]) -> bytes:
    def chunk(kind: bytes, body: bytes) -> bytes:
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

    raw = b"".join(b"\x00" + row for row in rows)
    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return PNG_SIGNATURE + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def center_on_canvas(png: bytes, canvas_width: int, canvas_height: int) -> bytes:
    width, height, rows = decode_rgba_png(png)
    if width > canvas_width or height > canvas_height:
        raise ValueError("Image is larger than the canvas")
    left = (canvas_width - width) // 2
    top = (canvas_height - height) // 2
    blank = bytes(canvas_width * 4)
    padding = bytes(left * 4), bytes((canvas_width - width - left) * 4)
    canvas = [blank] * top + [padding[0] + row + padding[1] for row in rows]
    canvas += [blank] * (canvas_height - len(canvas))
    return encode_rgba_png(canvas_width, canvas_height, canvas)


def write_wizard_art(icon: Path, art_dir: Path) -> None:
    frames = read_icon_frames(icon)
    missing = [size for size in (*SMALL_ART_SIZES, LARGE_ART_ICON) if size not in frames]
    if missing:
        raise ValueError(f"{icon} needs PNG frames of size {missing}")
    art_dir.mkdir(parents=True, exist_ok=True)
    for size in SMALL_ART_SIZES:
        (art_dir / f"small-{size}.png").write_bytes(frames[size])
    (art_dir / "large.png").write_bytes(center_on_canvas(frames[LARGE_ART_ICON], *LARGE_ART_SIZE))


def find_iscc(explicit: Path | None) -> Path:
    requested = explicit or (Path(os.environ["ISCC"]) if os.environ.get("ISCC") else None)
    if requested is not None:
        candidates = [requested]
    else:
        roots = [os.environ.get("ProgramFiles"), os.environ.get("ProgramFiles(x86)")]
        if os.environ.get("LOCALAPPDATA"):
            roots.append(os.path.join(os.environ["LOCALAPPDATA"], "Programs"))
        candidates = [Path(found) for found in [shutil.which("ISCC")] if found]
        candidates += [Path(root) / INNO_SETUP_DIR / "ISCC.exe" for root in roots if root]
    for candidate in candidates:
        if candidate.is_file():
            return candidate
    raise FileNotFoundError(
        "Inno Setup 7 compiler not found. Run tools/install_inno_setup.ps1, then pass --iscc or set ISCC."
    )


def build_installer(iscc: Path, executable: Path, version: str, file_version: str, out_dir: Path) -> Path:
    destination = out_dir / SETUP_NAME
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        write_wizard_art(BRAND_ICON, work / "art")
        command = [
            str(iscc),
            "/Qp",
            f"/DAppVersion={version}",
            f"/DFileVersion={file_version}",
            f"/DSourceExe={executable.resolve()}",
            f"/DArtDir={work / 'art'}",
            f"/O{work / 'out'}",
            f"/F{SETUP_STEM}",
            str(INSTALLER_SCRIPT),
        ]
        result = subprocess.run(command, check=False)
        if result.returncode != 0:
            raise RuntimeError(f"Inno Setup compiler failed with exit code {result.returncode}")
        shutil.copyfile(work / "out" / SETUP_NAME, destination)
    verify_pe_executable(destination, SETUP_NAME)
    return destination


def package_release(source: Path, out_dir: Path, iscc: Path | None) -> list[Path]:
    version, file_version = cargo_version(CARGO_MANIFEST)
    compiler = find_iscc(iscc)
    executable = stage_executable(source, out_dir)
    setup = build_installer(compiler, executable, version, file_version, out_dir)
    staged = sorted(entry.name for entry in out_dir.iterdir())
    if staged != sorted(ARTIFACT_NAMES):
        raise RuntimeError(f"Output directory must contain only {', '.join(ARTIFACT_NAMES)}, found: {staged}")
    return [executable, setup]


def build_test_pe(characteristics: int, tail: bytes = b"") -> bytes:
    dos = b"MZ" + bytes(58) + (64).to_bytes(4, "little")
    coff = (
        PE_MAGIC
        + MACHINE_AMD64.to_bytes(2, "little")
        + bytes(14)
        + (2).to_bytes(2, "little")
        + characteristics.to_bytes(2, "little")
    )
    optional = PE32_PLUS_MAGIC.to_bytes(2, "little")
    return dos + coff + optional + tail


def build_test_png(width: int, height: int, rows: list[bytes]) -> bytes:
    stride = width * 4
    filtered = bytearray()
    previous = bytes(stride)
    for y, row in enumerate(rows):
        method = y % 5
        filtered.append(method)
        for x in range(stride):
            left = row[x - 4] if x >= 4 else 0
            up = previous[x]
            corner = previous[x - 4] if x >= 4 else 0
            estimate = left + up - corner
            distances = (abs(estimate - left), abs(estimate - up), abs(estimate - corner))
            predictor = (0, left, up, (left + up) >> 1, (left, up, corner)[distances.index(min(distances))])[method]
            filtered.append((row[x] - predictor) & 0xFF)
        previous = row
    plain = encode_rgba_png(width, height, rows)
    head, tail = plain.split(b"IDAT", 1)
    idat = zlib.compress(bytes(filtered))
    chunk = struct.pack(">I", len(idat)) + b"IDAT" + idat + struct.pack(">I", zlib.crc32(b"IDAT" + idat))
    return head[:-4] + chunk + tail[tail.index(b"IEND") - 4 :]


def build_test_icon(frames: dict[int, bytes]) -> bytes:
    header = struct.pack("<HHH", 0, 1, len(frames))
    offset = 6 + 16 * len(frames)
    entries = b""
    for size, image in frames.items():
        entries += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(image), offset)
        offset += len(image)
    return header + entries + b"".join(frames.values())


def expect_failure(error: type[Exception], action) -> None:
    try:
        action()
    except error:
        return
    raise AssertionError(f"Expected {error.__name__}")


def run_self_test() -> int:
    assert parse_version("0.1.0") == ("0.1.0", "0.1.0")
    assert parse_version("1.2.3-beta.1+build.7") == ("1.2.3-beta.1+build.7", "1.2.3")
    for bad in ("0.1", "01.2.3", "v0.1.0", "1.2.3-", ""):
        expect_failure(ValueError, lambda bad=bad: parse_version(bad))
    check_tag("v0.1.0", "0.1.0")
    for bad in ("0.1.0", "v0.1.1", "v0.1.0-rc.1", "V0.1.0"):
        expect_failure(ValueError, lambda bad=bad: check_tag(bad, "0.1.0"))
    assert cargo_version(CARGO_MANIFEST)[0]

    pixels = [bytes((x * 37 + y * 11 + c * 5) & 0xFF for x in range(3) for c in range(4)) for y in range(7)]
    width, height, rows = decode_rgba_png(build_test_png(3, 7, pixels))
    assert (width, height, rows) == (3, 7, pixels)
    assert decode_rgba_png(encode_rgba_png(3, 7, pixels))[2] == pixels
    canvas_w, canvas_h, canvas = decode_rgba_png(center_on_canvas(encode_rgba_png(3, 7, pixels), 8, 12))
    assert (canvas_w, canvas_h) == (8, 12)
    assert canvas[1] == bytes(32) and canvas[2] == bytes(8) + pixels[0] + bytes(12)
    assert canvas[8] == bytes(8) + pixels[6] + bytes(12) and canvas[9:] == [bytes(32)] * 3
    expect_failure(ValueError, lambda: center_on_canvas(encode_rgba_png(3, 7, pixels), 2, 12))

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        frame = lambda size: encode_rgba_png(size, size, [bytes(size * 4)] * size)
        icon = root / "brand.ico"
        icon.write_bytes(build_test_icon({size: frame(size) for size in (16, 64, 256)}))
        assert sorted(read_icon_frames(icon)) == [16, 64, 256]
        write_wizard_art(icon, root / "art")
        assert sorted(p.name for p in (root / "art").iterdir()) == ["large.png", "small-256.png", "small-64.png"]
        assert decode_rgba_png((root / "art" / "large.png").read_bytes())[:2] == LARGE_ART_SIZE
        partial = root / "partial.ico"
        partial.write_bytes(build_test_icon({64: frame(64)}))
        expect_failure(ValueError, lambda: write_wizard_art(partial, root / "partial-art"))

        valid_exe = root / EXE_NAME
        valid_exe.write_bytes(build_test_pe(IMAGE_FILE_EXECUTABLE_IMAGE))
        out_dir = root / "dist"
        staged = stage_executable(valid_exe, out_dir)
        assert staged == out_dir / EXE_NAME and staged.read_bytes() == valid_exe.read_bytes()
        assert stage_executable(staged, out_dir) == staged
        (out_dir / SETUP_NAME.lower()).write_bytes(build_test_pe(IMAGE_FILE_EXECUTABLE_IMAGE))
        stage_executable(valid_exe, out_dir)
        assert sorted(p.name for p in out_dir.iterdir()) == sorted(ARTIFACT_NAMES)

        upper_dir = root / "upper"
        upper_dir.mkdir()
        upper_exe = upper_dir / EXE_NAME.upper()
        upper_bytes = build_test_pe(IMAGE_FILE_EXECUTABLE_IMAGE, b"v2")
        upper_exe.write_bytes(upper_bytes)
        in_place = stage_executable(upper_exe, upper_dir)
        assert [p.name for p in upper_dir.iterdir()] == [EXE_NAME] and in_place.read_bytes() == upper_bytes

        overwrite_dir = root / "overwrite"
        overwrite_dir.mkdir()
        (overwrite_dir / EXE_NAME.upper()).write_bytes(build_test_pe(IMAGE_FILE_EXECUTABLE_IMAGE, b"old"))
        overwritten = stage_executable(valid_exe, overwrite_dir)
        assert [p.name for p in overwrite_dir.iterdir()] == [EXE_NAME]
        assert overwritten.read_bytes() == valid_exe.read_bytes()

        dirty_dir = root / "dirty"
        dirty_dir.mkdir()
        (dirty_dir / "keep.txt").write_text("keep", encoding="utf-8")
        expect_failure(ValueError, lambda: stage_executable(valid_exe, dirty_dir))
        assert (dirty_dir / "keep.txt").read_text(encoding="utf-8") == "keep"

        rejected = {
            "dll": build_test_pe(IMAGE_FILE_EXECUTABLE_IMAGE | IMAGE_FILE_DLL),
            "non_exec": build_test_pe(0),
            "bad": b"ELF0",
        }
        for folder, content in rejected.items():
            candidate = root / folder / EXE_NAME
            candidate.parent.mkdir()
            candidate.write_bytes(content)
            expect_failure(ValueError, lambda candidate=candidate: stage_executable(candidate, out_dir))

        wrong_name = root / "other.exe"
        wrong_name.write_bytes(build_test_pe(IMAGE_FILE_EXECUTABLE_IMAGE))
        expect_failure(ValueError, lambda: stage_executable(wrong_name, out_dir))

        missing = root / "missing.exe"
        expect_failure(FileNotFoundError, lambda: find_iscc(missing))
        assert find_iscc(valid_exe) == valid_exe

    print("package_release self-test passed")
    return 0


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(prog="package_release")
    parser.add_argument("--source", type=Path, default=ROOT / "target" / "release" / EXE_NAME)
    parser.add_argument("--out", type=Path, default=ROOT / "dist")
    parser.add_argument("--iscc", type=Path)
    parser.add_argument("--check-tag", metavar="TAG")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args(argv)

    if args.self_test:
        return run_self_test()

    try:
        if args.check_tag is not None:
            version, _ = cargo_version(CARGO_MANIFEST)
            check_tag(args.check_tag, version)
            print(f"Tag {args.check_tag} matches package version {version}")
            return 0
        artifacts = package_release(args.source, args.out, args.iscc)
    except (OSError, ValueError, RuntimeError) as error:
        print(f"package_release: {error}", file=sys.stderr)
        return 1

    for artifact in artifacts:
        print(f"Packaged {artifact.as_posix()} ({artifact.stat().st_size} bytes, sha256={sha256_file(artifact)})")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
