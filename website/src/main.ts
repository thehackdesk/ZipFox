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
 */
export function detectPlatform(userAgent: string): Platform {
  const ua = userAgent.toLowerCase();

  if (ua.includes("windows") || ua.includes("win32") || ua.includes("win64")) {
    return "windows";
  }

  // Android user agents also contain "linux", but the Linux desktop
  // build does not run there, so treat Android as "other".
  if (ua.includes("android")) {
    return "other";
  }

  if (ua.includes("linux") || ua.includes("x11")) {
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
