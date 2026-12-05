import argparse
import hashlib
import shutil
import sys
import tempfile
from pathlib import Path


EXPECTED_NAME = "sam.exe"
PE_MAGIC = b"PE\x00\x00"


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
        if header[:4] != PE_MAGIC or header[4:6] != bytes.fromhex("6486") or header[24:26] != bytes.fromhex("0b02"):
            raise ValueError(f"Expected a Windows x64 PE image in {path}")
    return size


def package_release(source: Path, out_dir: Path) -> tuple[Path, int, str]:
    size = verify_pe_executable(source)
    out_dir.mkdir(parents=True, exist_ok=True)
    destination = out_dir / EXPECTED_NAME
    if any(entry != destination for entry in out_dir.iterdir()):
        raise ValueError(f"Choose a dedicated, empty output directory: {out_dir}")
    shutil.copy2(source, destination)

    staged = [entry.name for entry in out_dir.iterdir()]
    if staged != [EXPECTED_NAME]:
        raise RuntimeError(f"Output directory must contain only {EXPECTED_NAME}, found: {staged}")

    verify_pe_executable(destination)
    return destination, size, sha256_file(destination)


def run_self_test() -> int:
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        valid_exe = root / EXPECTED_NAME
        valid_exe.write_bytes(b"MZ" + bytes(58) + (64).to_bytes(4, "little") + PE_MAGIC + bytes.fromhex("6486") + bytes(18) + bytes.fromhex("0b02"))
        out_dir = root / "dist"
        out_dir.mkdir()


        staged, size, digest = package_release(valid_exe, out_dir)
        assert staged == out_dir / EXPECTED_NAME
        assert size == 90
        assert len(digest) == 64
        assert [p.name for p in out_dir.iterdir()] == [EXPECTED_NAME]

        bad_magic = root / "bad" / EXPECTED_NAME
        bad_magic.parent.mkdir()
        bad_magic.write_bytes(b"ELF0")
        try:
            package_release(bad_magic, out_dir)
            raise AssertionError("Expected PE header validation failure")
        except ValueError:
            pass

        wrong_name = root / "other.exe"
        wrong_name.write_bytes(b"MZ00")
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
