import { describe, expect, test } from "bun:test";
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

  test("returns other for an empty or unknown user agent", () => {
    expect(detectPlatform("")).toBe("other");
    expect(detectPlatform("SomeUnknownClient/1.0")).toBe("other");
  });
});
