(() => {
  var __defProp = Object.defineProperty;
  var __getOwnPropNames = Object.getOwnPropertyNames;
  var __getOwnPropDesc = Object.getOwnPropertyDescriptor;
  var __hasOwnProp = Object.prototype.hasOwnProperty;
  function __accessProp(key) {
    return this[key];
  }
  var __toCommonJS = (from) => {
    var entry = (__moduleCache ??= new WeakMap).get(from), desc;
    if (entry)
      return entry;
    entry = __defProp({}, "__esModule", { value: true });
    if (from && typeof from === "object" || typeof from === "function") {
      for (var key of __getOwnPropNames(from))
        if (!__hasOwnProp.call(entry, key))
          __defProp(entry, key, {
            get: __accessProp.bind(from, key),
            enumerable: !(desc = __getOwnPropDesc(from, key)) || desc.enumerable
          });
    }
    __moduleCache.set(from, entry);
    return entry;
  };
  var __moduleCache;
  var __returnValue = (v) => v;
  function __exportSetter(name, newValue) {
    this[name] = __returnValue.bind(null, newValue);
  }
  var __export = (target, all) => {
    for (var name in all)
      __defProp(target, name, {
        get: all[name],
        enumerable: true,
        configurable: true,
        set: __exportSetter.bind(all, name)
      });
  };

  // website/src/main.ts
  var exports_main = {};
  __export(exports_main, {
    detectPlatform: () => detectPlatform
  });
  function detectPlatform(userAgent) {
    const ua = userAgent.toLowerCase();
    if (ua.includes("android") || ua.includes("cros") || ua.includes("chromeos") || ua.includes("freebsd") || ua.includes("openbsd") || ua.includes("netbsd") || ua.includes("dragonfly")) {
      return "other";
    }
    if (ua.includes("aarch64") || ua.includes("arm64") || ua.includes("armv") || ua.includes("i686") || ua.includes("i386")) {
      return "other";
    }
    if (ua.includes("windows") || ua.includes("win32") || ua.includes("win64")) {
      return "windows";
    }
    if ((ua.includes("linux") || ua.includes("x11")) && (ua.includes("x86_64") || ua.includes("amd64") || ua.includes("x64"))) {
      return "linux";
    }
    return "other";
  }
  function highlightRecommendedDownload() {
    const platform = detectPlatform(navigator.userAgent);
    if (platform === "other") {
      return;
    }
    const cards = document.querySelectorAll(`.card[data-platform="${platform}"]`);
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
  function wireCopyButton() {
    const button = document.getElementById("copy-command");
    const command = document.getElementById("checksum-command");
    const status = document.getElementById("copy-status");
    if (!(button instanceof HTMLButtonElement) || !command) {
      return;
    }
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
          status.textContent = "Copy failed. Select the command and copy it manually.";
        }
      }
    });
  }
  if (typeof document !== "undefined" && typeof navigator !== "undefined") {
    highlightRecommendedDownload();
    wireCopyButton();
  }
})();
