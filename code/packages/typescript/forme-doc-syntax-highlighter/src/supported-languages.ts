/** Qualified hints in the first-party DOC01 lexer adapter; unsupported names stay plain. */
export const SUPPORTED_LANGUAGES: ReadonlySet<string> = new Set(["json", "ts", "typescript", "typescript5.8", "lattice"]);
export function isSupportedLanguage(language: string | null): boolean {
  return language !== null && language.length <= 64 && SUPPORTED_LANGUAGES.has(language.trim().toLowerCase());
}
