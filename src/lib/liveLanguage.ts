// Live-capture language choice. Thai is the default: the Thai model runs in real
// time on CPU, while auto-detect needs the large Whisper model.

export const LIVE_LANGUAGE_KEY = "fung.live.language.v1";

const LANGUAGES = ["auto", "th", "en"];
const DEFAULT_LANGUAGE = "th";

type LanguageStorage = Pick<Storage, "getItem" | "setItem">;

function browserStorage(): LanguageStorage | undefined {
  return typeof localStorage === "undefined" ? undefined : localStorage;
}

export function readLiveLanguage(storage = browserStorage()): string {
  try {
    const stored = storage?.getItem(LIVE_LANGUAGE_KEY);
    return stored && LANGUAGES.includes(stored) ? stored : DEFAULT_LANGUAGE;
  } catch {
    return DEFAULT_LANGUAGE;
  }
}

export function saveLiveLanguage(language: string, storage = browserStorage()): void {
  try {
    storage?.setItem(LIVE_LANGUAGE_KEY, language);
  } catch {
    // The choice still applies to this session.
  }
}
