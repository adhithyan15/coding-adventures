const REPO = "https://github.com/adhithyan15/coding-adventures";
const RELEASES_URL = `${REPO}/releases?q=engram-v&expanded=true`;

// This repository holds many products, so `releases/latest` points at
// whichever product published last (today a human-languages build), never at
// Engram.  Every download below is therefore pinned to an Engram tag and to the
// exact asset name `code/scripts/engram_release.py` produces for it:
//   engram-desktop-<linux|macos|windows>-v<version>.<AppImage|zip|exe>
// Bump RELEASE_VERSION when a newer engram-v* release is published.
const RELEASE_VERSION = "0.4.0";
const RELEASE_TAG = `engram-v${RELEASE_VERSION}`;
const asset = (platform: string, extension: string) =>
  `${REPO}/releases/download/${RELEASE_TAG}/engram-desktop-${platform}-v${RELEASE_VERSION}.${extension}`;

const PLATFORMS = [
  {
    icon: "🍎",
    name: "macOS",
    file: `engram-desktop-macos-v${RELEASE_VERSION}.zip`,
    href: asset("macos", "zip"),
    arch: "Apple Silicon (built on an arm64 runner; Intel is untested)",
    note: "Unzip and move Engram to Applications. The app is unsigned, so macOS refuses the first launch: right-click it and choose Open.",
  },
  {
    icon: "🪟",
    name: "Windows",
    file: `engram-desktop-windows-v${RELEASE_VERSION}.exe`,
    href: asset("windows", "exe"),
    arch: "x64, portable (no installer)",
    note: "Run the .exe. It is unsigned, so Windows may show a SmartScreen prompt — click More info → Run anyway.",
  },
  {
    icon: "🐧",
    name: "Linux",
    file: `engram-desktop-linux-v${RELEASE_VERSION}.AppImage`,
    href: asset("linux", "AppImage"),
    arch: "x64",
    note: `chmod +x engram-desktop-linux-v${RELEASE_VERSION}.AppImage && ./engram-desktop-linux-v${RELEASE_VERSION}.AppImage`,
  },
];

export function Download() {
  return (
    <section className="download-section" id="download">
      <div className="section-container">
        <div className="section-header">
          <h2 className="section-title">Download the desktop app</h2>
          <p className="section-subtitle">
            Desktop builds for macOS, Windows, and Linux, from release{" "}
            <code>{RELEASE_TAG}</code>. Built with Electron — the same React
            web app, packaged for your OS. There are no checksum files or
            signatures yet.
          </p>
        </div>

        <div className="download-grid">
          {PLATFORMS.map((p) => (
            <div key={p.name} className="download-card">
              <div className="download-icon">{p.icon}</div>
              <h3 className="download-platform">{p.name}</h3>
              <div className="download-arch">{p.arch}</div>
              <ul className="download-formats">
                <li>
                  <a href={p.href} rel="noopener noreferrer">
                    {p.file}
                  </a>
                </li>
              </ul>
              <p className="download-note">{p.note}</p>
            </div>
          ))}
        </div>

        <div className="download-cta">
          <a
            className="btn btn-primary btn-large"
            href={RELEASES_URL}
            target="_blank"
            rel="noopener noreferrer"
          >
            View all releases on GitHub →
          </a>
        </div>

        <div className="download-releases-note">
          <span className="download-releases-icon">🏷️</span>
          <p className="download-releases-text">
            Releases are tagged <code>engram-v*</code> and built by GitHub
            Actions. Not every tag carries desktop builds: <code>engram-v0.3.0</code>{" "}
            and <code>engram-v0.3.1</code> are web-only, and{" "}
            <code>engram-v0.4.0</code> adds native Compose builds beside the
            Electron ones.
          </p>
        </div>

        <div className="download-web-alt">
          <p className="download-web-text">
            Prefer not to install anything?
          </p>
          <a
            className="btn btn-secondary"
            href="https://adhithyan15.github.io/coding-adventures/engram/"
            target="_blank"
            rel="noopener noreferrer"
          >
            Open in browser →
          </a>
        </div>
      </div>
    </section>
  );
}
