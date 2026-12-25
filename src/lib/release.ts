export const DESKTOP_RELEASE_VERSION = "0.1.5";

// Installer size shown in the download CTA copy: the v0.1.5 installer is
// about 111.6 MB. Update this alongside DESKTOP_RELEASE_VERSION whenever a new build changes the size
// meaningfully, so the two facts stay in one place instead of drifting.
export const DESKTOP_RELEASE_SIZE_LABEL = "112 MB";

// What the download link below actually serves today. The landing page shows
// these, not the source version above, so the page never promises a build the
// link cannot deliver. Raise them only after the matching release is public on
// FUNG-Releases.
export const DESKTOP_PUBLISHED_VERSION: string = "0.1.5";
export const DESKTOP_PUBLISHED_SIZE_LABEL = "112 MB";

// v0.1.0 shipped a speech model in the installer; later releases do not.
export const DESKTOP_PUBLISHED_BUNDLES_MODEL = DESKTOP_PUBLISHED_VERSION === "0.1.0";

// Opened from the app's Settings so the user can compare versions. The native
// command `open_release_download_page` holds the same literal.
export const DESKTOP_RELEASE_PAGE_URL =
  "https://github.com/Freshair129/FUNG-Releases/releases/latest";

// The hosted account page, used when a build sets no `VITE_FUNG_WEB_APP_URL`.
// `native_auth.rs` holds the same literal.
export const DEFAULT_ACCOUNT_PORTAL_URL = "https://fung-seven.vercel.app/app";

const DEFAULT_DESKTOP_RELEASE_DOWNLOAD_URL =
  "https://github.com/Freshair129/FUNG-Releases/releases/latest/download/FUNG-windows-x64-setup.exe";

// Overridable so forks/deploys aren't pinned to a personal GitHub account.
// Set VITE_RELEASE_DOWNLOAD_URL in the environment to point at your own
// release asset; falls back to the upstream FUNG-Releases URL otherwise.
export const DESKTOP_RELEASE_DOWNLOAD_URL =
  import.meta.env?.VITE_RELEASE_DOWNLOAD_URL ?? DEFAULT_DESKTOP_RELEASE_DOWNLOAD_URL;
