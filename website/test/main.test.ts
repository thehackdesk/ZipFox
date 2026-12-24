import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { detectPlatform } from "../src/main";

describe("detectPlatform", () => {
  test("detects Windows from a Windows browser user agent", () => {
    const ua =
      "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 " +
      "(KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";
    expect(detectPlatform(ua)).toBe("windows");
  });

  test("detects Linux from a Linux browser user agent", () => {
    const ua =
      "Mozilla/5.0 (X11; Linux x86_64; rv:121.0) Gecko/20100101 Firefox/121.0";
    expect(detectPlatform(ua)).toBe("linux");
  });

  test("detects Linux from an amd64 user agent", () => {
    const ua =
      "Mozilla/5.0 (X11; Ubuntu; Linux amd64; rv:121.0) " +
      "Gecko/20100101 Firefox/121.0";
    expect(detectPlatform(ua)).toBe("linux");
  });

  test("returns other for macOS", () => {
    const ua =
      "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 " +
      "(KHTML, like Gecko) Version/17.2 Safari/605.1.15";
    expect(detectPlatform(ua)).toBe("other");
  });

  test("returns other for Android even though its UA mentions Linux", () => {
    const ua =
      "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 " +
      "(KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36";
    expect(detectPlatform(ua)).toBe("other");
  });

  test("returns other for ChromeOS even though its UA mentions X11", () => {
    const ua =
      "Mozilla/5.0 (X11; CrOS x86_64 14541.0.0) AppleWebKit/537.36 " +
      "(KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";
    expect(detectPlatform(ua)).toBe("other");
  });

  test("returns other for FreeBSD even though its UA mentions X11", () => {
    const ua =
      "Mozilla/5.0 (X11; FreeBSD amd64; rv:121.0) " +
      "Gecko/20100101 Firefox/121.0";
    expect(detectPlatform(ua)).toBe("other");
  });

  test("returns other for OpenBSD and NetBSD", () => {
    expect(
      detectPlatform(
        "Mozilla/5.0 (X11; OpenBSD amd64; rv:121.0) Gecko/20100101 Firefox/121.0",
      ),
    ).toBe("other");
    expect(
      detectPlatform(
        "Mozilla/5.0 (X11; NetBSD amd64; rv:121.0) Gecko/20100101 Firefox/121.0",
      ),
    ).toBe("other");
  });

  test("returns other for Linux on aarch64 / arm64 (no ARM build)", () => {
    expect(
      detectPlatform(
        "Mozilla/5.0 (X11; Linux aarch64; rv:121.0) Gecko/20100101 Firefox/121.0",
      ),
    ).toBe("other");
    expect(
      detectPlatform(
        "Mozilla/5.0 (X11; Linux arm64; rv:121.0) Gecko/20100101 Firefox/121.0",
      ),
    ).toBe("other");
  });

  test("returns other for Windows on ARM", () => {
    const ua =
      "Mozilla/5.0 (Windows NT 10.0; ARM64) AppleWebKit/537.36 " +
      "(KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";
    expect(detectPlatform(ua)).toBe("other");
  });

  test("returns other for 32-bit Linux", () => {
    const ua =
      "Mozilla/5.0 (X11; Linux i686; rv:121.0) Gecko/20100101 Firefox/121.0";
    expect(detectPlatform(ua)).toBe("other");
  });

  test("returns other for Linux with no architecture marker", () => {
    const ua = "Mozilla/5.0 (X11; Linux; rv:121.0) Gecko/20100101 Firefox/121.0";
    expect(detectPlatform(ua)).toBe("other");
  });

  test("returns other for an empty or unknown user agent", () => {
    expect(detectPlatform("")).toBe("other");
    expect(detectPlatform("SomeUnknownClient/1.0")).toBe("other");
  });
});

describe("verify instructions in index.html", () => {
  const html = readFileSync(join(import.meta.dir, "..", "index.html"), "utf8");

  test("checksum command ignores the release files not downloaded", () => {
    expect(html).toContain("sha256sum --ignore-missing -c SHA256SUMS");
  });

  test("offers the Windows certutil alternative", () => {
    expect(html).toContain(
      "certutil -hashfile ZipFox-windows-x64-setup.exe SHA256",
    );
  });
});
