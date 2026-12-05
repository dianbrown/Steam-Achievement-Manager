import argparse
import hashlib
import os
import shutil
import sys
import tempfile
from pathlib import Path


EXPECTED_NAME = "sam.exe"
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


def verify_pe_executable(path: Path) -> int:
    if not path.is_file():
        raise FileNotFoundError(f"Expected binary not found: {path}")
    if path.name.lower() != EXPECTED_NAME:
        raise ValueError(f"Expected binary named {EXPECTED_NAME}, got {path.name}")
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


def package_release(source: Path, out_dir: Path) -> tuple[Path, int, str]:
    size = verify_pe_executable(source)
    out_dir.mkdir(parents=True, exist_ok=True)
    destination = out_dir / EXPECTED_NAME
    entries = list(out_dir.iterdir())
    if len(entries) > 1 or any(
        entry.name.lower() != EXPECTED_NAME or not entry.is_file() for entry in entries
    ):
        raise ValueError(f"Choose a dedicated, empty output directory: {out_dir}")

    existing = entries[0] if entries else None
    same_target = existing is not None and os.path.samefile(source, existing)
    if same_target:
        if existing.name != EXPECTED_NAME:
            existing.rename(destination)
    else:
        if existing is not None and existing.name != EXPECTED_NAME:
            existing.rename(destination)
        shutil.copy2(source, destination)

    staged = [entry.name for entry in out_dir.iterdir()]
    if staged != [EXPECTED_NAME]:
        raise RuntimeError(f"Output directory must contain only {EXPECTED_NAME}, found: {staged}")

    verify_pe_executable(destination)
    return destination, size, sha256_file(destination)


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


def run_self_test() -> int:
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        valid_exe = root / EXPECTED_NAME
        valid_exe.write_bytes(build_test_pe(IMAGE_FILE_EXECUTABLE_IMAGE))
        out_dir = root / "dist"
        out_dir.mkdir()

        staged, size, digest = package_release(valid_exe, out_dir)
        assert staged == out_dir / EXPECTED_NAME
        assert size == 90
        assert len(digest) == 64
        assert [p.name for p in out_dir.iterdir()] == [EXPECTED_NAME]

        same_staged, same_size, same_digest = package_release(staged, out_dir)
        assert same_staged == staged
        assert same_size == size
        assert same_digest == digest

        upper_dir = root / "upper"
        upper_dir.mkdir()
        upper_exe = upper_dir / "SAM.EXE"
        upper_bytes = build_test_pe(IMAGE_FILE_EXECUTABLE_IMAGE, b"v2")
        upper_exe.write_bytes(upper_bytes)
        in_place_staged, in_place_size, _ = package_release(upper_exe, upper_dir)
        assert in_place_staged == upper_dir / EXPECTED_NAME
        assert in_place_size == len(upper_bytes)
        assert [p.name for p in upper_dir.iterdir()] == [EXPECTED_NAME]
        assert in_place_staged.read_bytes() == upper_bytes

        overwrite_dir = root / "overwrite"
        overwrite_dir.mkdir()
        stale_upper = overwrite_dir / "SAM.EXE"
        stale_upper.write_bytes(build_test_pe(IMAGE_FILE_EXECUTABLE_IMAGE, b"old"))
        overwritten, overwritten_size, _ = package_release(valid_exe, overwrite_dir)
        assert overwritten == overwrite_dir / EXPECTED_NAME
        assert overwritten_size == 90
        assert [p.name for p in overwrite_dir.iterdir()] == [EXPECTED_NAME]
        assert overwritten.read_bytes() == valid_exe.read_bytes()

        dirty_dir = root / "dirty"
        dirty_dir.mkdir()
        unrelated = dirty_dir / "keep.txt"
        unrelated.write_text("keep", encoding="utf-8")
        try:
            package_release(valid_exe, dirty_dir)
            raise AssertionError("Expected non-empty output directory failure")
        except ValueError:
            pass
        assert unrelated.read_text(encoding="utf-8") == "keep"

        dll_as_exe = root / "dll" / EXPECTED_NAME
        dll_as_exe.parent.mkdir()
        dll_as_exe.write_bytes(build_test_pe(IMAGE_FILE_EXECUTABLE_IMAGE | IMAGE_FILE_DLL))
        try:
            package_release(dll_as_exe, out_dir)
            raise AssertionError("Expected DLL rejection")
        except ValueError:
            pass

        non_exec = root / "non_exec" / EXPECTED_NAME
        non_exec.parent.mkdir()
        non_exec.write_bytes(build_test_pe(0))
        try:
            package_release(non_exec, out_dir)
            raise AssertionError("Expected non-executable rejection")
        except ValueError:
            pass

        bad_magic = root / "bad" / EXPECTED_NAME
        bad_magic.parent.mkdir()
        bad_magic.write_bytes(b"ELF0")
        try:
            package_release(bad_magic, out_dir)
            raise AssertionError("Expected PE header validation failure")
        except ValueError:
            pass

        wrong_name = root / "other.exe"
        wrong_name.write_bytes(build_test_pe(IMAGE_FILE_EXECUTABLE_IMAGE))
        try:
            package_release(wrong_name, out_dir)
            raise AssertionError("Expected binary name validation failure")
        except ValueError:
            pass

    print("package_release self-test passed")
    return 0


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(prog="package_release")
    parser.add_argument("--source", type=Path, default=Path("target/release/sam.exe"))
    parser.add_argument("--out", type=Path, default=Path("dist"))
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args(argv)

    if args.self_test:
        return run_self_test()

    staged, size, digest = package_release(args.source, args.out)
    print(f"Packaged {staged.as_posix()} ({size} bytes, sha256={digest})")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
