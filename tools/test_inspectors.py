#!/usr/bin/env python3
"""Smoke tests for the Java and C# ZIP inspectors.

Builds both tools into a temporary directory (whichever toolchains
are on PATH; a missing toolchain is reported as SKIP, and the test
fails if neither is available), then checks against fixture archives:

  * a good archive exits 0,
  * drive-relative ("C:name"), absolute, and ".." entry names and a
    Unix symlink entry are flagged UNSAFE and exit 2,
  * an archive with corrupt deflate data exits 1 (entry CRCs are
    verified by reading the data, not just listing names),
  * unsafe (2) beats corrupt (1) in either argument order,
  * no arguments is a usage error, exit 64,
  * an empty-string argument is a clean error, exit 1, no traceback,
    and still loses to an unsafe archive (exit 2).

Usage:
    python3 tools/test_inspectors.py

Only the Python standard library is used for the fixtures.
"""

from __future__ import annotations

import hashlib
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

TOOLS_DIR = Path(__file__).resolve().parent
JAVA_SOURCE = TOOLS_DIR / "java" / "ZipFoxInspect.java"
CSHARP_PROJECT = TOOLS_DIR / "csharp" / "ZipFoxList.csproj"


def check(name: str, condition: bool, detail: str = "") -> None:
    if not condition:
        print(f"FAIL  {name}")
        if detail:
            print(detail)
        sys.exit(1)
    print(f"PASS  {name}")


def run(command: list[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        command, capture_output=True, text=True, check=False, timeout=120,
        env={**os.environ, "DOTNET_CLI_TELEMETRY_OPTOUT": "1",
             "DOTNET_NOLOGO": "1"},
    )


def make_fixtures(work: Path) -> dict[str, Path]:
    good = work / "good.zip"
    with zipfile.ZipFile(good, "w", compression=zipfile.ZIP_DEFLATED) as z:
        z.writestr("docs/readme.txt", "hello\n" * 50)
        z.writestr("data.bin", bytes(range(256)) * 4)

    unsafe = work / "unsafe.zip"
    with zipfile.ZipFile(unsafe, "w") as z:
        z.writestr("C:evil.txt", "drive-relative")
        z.writestr("C:/absolute.txt", "drive-absolute")
        z.writestr("../escape.txt", "dot-dot")
        link = zipfile.ZipInfo("link.txt")
        link.create_system = 3  # Unix
        link.external_attr = 0o120777 << 16  # symlink, rwxrwxrwx
        z.writestr(link, "/etc/passwd")
        regular = zipfile.ZipInfo("regular.txt")
        regular.create_system = 3
        regular.external_attr = 0o100644 << 16
        z.writestr(regular, "ordinary file")

    corrupt = work / "corrupt.zip"
    payload = b"".join(
        hashlib.sha256(f"block-{i}".encode()).digest() for i in range(200)
    )
    with zipfile.ZipFile(corrupt, "w", compression=zipfile.ZIP_DEFLATED) as z:
        z.writestr("payload.bin", payload)
    raw = bytearray(corrupt.read_bytes())
    name_len, extra_len = struct.unpack_from("<HH", raw, 26)
    data_start = 30 + name_len + extra_len
    for index in range(data_start + 5, data_start + 13):
        raw[index] ^= 0xFF
    corrupt.write_bytes(bytes(raw))

    return {"good": good, "unsafe": unsafe, "corrupt": corrupt}


def exercise(label: str, command: list[str],
             fixtures: dict[str, Path]) -> None:
    good, unsafe, corrupt = (str(fixtures[k]) for k in
                             ("good", "unsafe", "corrupt"))

    result = run([*command, good])
    check(f"{label}: good archive exits 0",
          result.returncode == 0 and "2 entries" in result.stdout,
          result.stdout + result.stderr)

    result = run([*command, unsafe])
    check(f"{label}: unsafe archive exits 2",
          result.returncode == 2, result.stdout + result.stderr)
    check(f"{label}: drive-relative C:name flagged",
          "C:evil.txt" in result.stdout
          and "UNSAFE NAME" in result.stdout,
          result.stdout + result.stderr)
    check(f"{label}: unix symlink entry flagged",
          "link.txt" in result.stdout
          and "UNSAFE SYMLINK" in result.stdout,
          result.stdout + result.stderr)
    check(f"{label}: regular unix file not flagged as symlink",
          "regular.txt  UNSAFE" not in result.stdout,
          result.stdout + result.stderr)

    result = run([*command, corrupt])
    check(f"{label}: corrupt deflate data exits 1",
          result.returncode == 1 and "corrupt" in result.stderr,
          result.stdout + result.stderr)

    for order in ((unsafe, corrupt), (corrupt, unsafe)):
        result = run([*command, *order])
        names = " then ".join(Path(p).name for p in order)
        check(f"{label}: unsafe beats corrupt ({names})",
              result.returncode == 2, result.stdout + result.stderr)

    result = run(command)
    check(f"{label}: no arguments exits 64",
          result.returncode == 64, result.stdout + result.stderr)

    result = run([*command, ""])
    check(f"{label}: empty-string argument exits 1, no traceback",
          result.returncode == 1
          and "empty" in result.stderr
          and "Unhandled" not in result.stderr
          and "Exception" not in result.stderr,
          result.stdout + result.stderr)

    result = run([*command, "", unsafe])
    check(f"{label}: empty argument plus unsafe exits 2",
          result.returncode == 2, result.stdout + result.stderr)

    result = run([*command, str(fixtures["good"].parent / "missing.zip")])
    check(f"{label}: missing archive exits 1",
          result.returncode == 1, result.stdout + result.stderr)


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="inspectors-test-") as tmp:
        work = Path(tmp)
        fixtures = make_fixtures(work)
        tested = 0

        javac, java = shutil.which("javac"), shutil.which("java")
        if javac and java:
            classes = work / "classes"
            classes.mkdir()
            result = run([javac, "-d", str(classes), str(JAVA_SOURCE)])
            check("java: ZipFoxInspect compiles",
                  result.returncode == 0, result.stdout + result.stderr)
            exercise("java", [java, "-cp", str(classes), "ZipFoxInspect"],
                     fixtures)
            tested += 1
        else:
            print("SKIP  java inspector (javac/java not on PATH)")

        dotnet = shutil.which("dotnet")
        if dotnet:
            output = work / "csharp-out"
            result = run([
                dotnet, "build", str(CSHARP_PROJECT),
                "--nologo", "-v", "q",
                "--output", str(output),
                f"-p:BaseIntermediateOutputPath={work / 'csharp-obj'}/",
            ])
            check("csharp: zipfox-list builds",
                  result.returncode == 0, result.stdout + result.stderr)
            exercise("csharp",
                     [dotnet, str(output / "zipfox-list.dll")], fixtures)
            tested += 1
        else:
            print("SKIP  csharp inspector (dotnet not on PATH)")

        if tested == 0:
            print("FAIL  no inspector toolchain available to test")
            return 1
    print("--- all inspector checks passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
