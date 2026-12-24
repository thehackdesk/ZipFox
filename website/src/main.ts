/**
 * ZipFox website enhancements.
 *
 * The page works fully without JavaScript. This script only:
 *   1. Highlights the download card that matches the visitor's system.
 *   2. Adds a copy-to-clipboard button for the checksum command.
 */

export type Platform = "windows" | "linux" | "other";

/**
 * Detect the visitor's platform from a user-agent string.
 * Pure function: no DOM access, safe to import in tests.
 *
 * Only the x64 Windows and x64 Linux builds exist, so anything that
 * merely resembles them returns "other" and no card is highlighted:
 * the visitor picks manually instead of being recommended a build
 * that will not run. In particular ChromeOS ("CrOS", whose UA also
 * mentions X11), the BSDs (whose UAs also mention X11), Android
 * (whose UA mentions Linux), and ARM machines (aarch64 / arm64,
 * including Windows on ARM) are all "other".
 */
export function detectPlatform(userAgent: string): Platform {
  const ua = userAgent.toLowerCase();

  // Systems whose user agents mention X11 or Linux but cannot run
  // the Linux x64 tarball.
  if (
    ua.includes("android") ||
    ua.includes("cros") ||
    ua.includes("chromeos") ||
    ua.includes("freebsd") ||
    ua.includes("openbsd") ||
    ua.includes("netbsd") ||
    ua.includes("dragonfly")
  ) {
    return "other";
  }

  // Both published builds are x64. ARM (and 32-bit x86) machines get
  // no recommendation rather than a build for the wrong CPU.
  if (
    ua.includes("aarch64") ||
    ua.includes("arm64") ||
    ua.includes("armv") ||
    ua.includes("i686") ||
    ua.includes("i386")
  ) {
    return "other";
  }

  if (ua.includes("windows") || ua.includes("win32") || ua.includes("win64")) {
    return "windows";
  }

  // Require an explicit x64 marker: a bare "Linux" or "X11" token is
  // not enough to promise the x64 tarball will run.
  if (
    (ua.includes("linux") || ua.includes("x11")) &&
    (ua.includes("x86_64") || ua.includes("amd64") || ua.includes("x64"))
  ) {
    return "linux";
  }

  return "other";
}

function highlightRecommendedDownload(): void {
  const platform = detectPlatform(navigator.userAgent);
  if (platform === "other") {
    return;
  }

  const cards = document.querySelectorAll<HTMLElement>(
    `.card[data-platform="${platform}"]`,
  );
  // Highlight only the first matching card (the installer on Windows).
  const card = cards[0];
  if (!card) {
    return;
  }

  card.classList.add("is-recommended");

  const badge = document.createElement("span");
  badge.className = "recommended-badge";
  badge.textContent = "Recommended for your system";
  card.appendChild(badge);
}

function wireCopyButton(): void {
  const button = document.getElementById("copy-command");
  const command = document.getElementById("checksum-command");
  const status = document.getElementById("copy-status");
  if (!(button instanceof HTMLButtonElement) || !command) {
    return;
  }

  // The button starts hidden so it never appears without JavaScript.
  button.hidden = false;

  button.addEventListener("click", async () => {
    const text = command.textContent?.trim() ?? "";
    try {
      await navigator.clipboard.writeText(text);
      if (status) {
        status.textContent = "Command copied to your clipboard.";
      }
    } catch {
      if (status) {
        status.textContent =
          "Copy failed. Select the command and copy it manually.";
      }
    }
  });
}

// Guarded so importing this module in a test (no DOM) does not crash.
if (typeof document !== "undefined" && typeof navigator !== "undefined") {
  highlightRecommendedDownload();
  wireCopyButton();
}
