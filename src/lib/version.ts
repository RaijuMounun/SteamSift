/** Formats the app version for display, e.g. "v0.1.0". */
export function formatVersion(version: string): string {
  return version.startsWith("v") ? version : `v${version}`;
}
