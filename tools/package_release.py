import argparse
import hashlib
import shutil
import sys
import tempfile
from pathlib import Path


EXPECTED_NAME = "sam.exe"
PE_MAGIC = b"MZ"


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
    if size < len(PE_MAGIC):
        raise ValueError(f"Binary is empty or truncated: {path} ({size} bytes)")
    with path.open("rb") as handle:
        header = handle.read(len(PE_MAGIC))
    if header != PE_MAGIC:
        raise ValueError(f"Binary is not a valid Windows PE executable: {path}")
    return size


def package_release(source: Path, out_dir: Path) -> tuple[Path, int, str]:
    size = verify_pe_executable(source)
    if out_dir.exists():
        shutil.rmtree(out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    destination = out_dir / EXPECTED_NAME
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
        valid_exe.write_bytes(b"MZ" + b"\x00" * 62)
        out_dir = root / "dist"
        out_dir.mkdir()
        (out_dir / "stale.pdb").write_bytes(b"stale")

        staged, size, digest = package_release(valid_exe, out_dir)
        assert staged == out_dir / EXPECTED_NAME
        assert size == 64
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
