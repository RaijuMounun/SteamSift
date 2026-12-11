// Mirrors of the Rust types sent over IPC (steamsift-core: cache.rs, loader.rs, app.rs).

export type Field =
  | "name"
  | "app_type"
  | "owners"
  | "acquired_at"
  | "playtime_minutes"
  | "last_played"
  | "review_score"
  | "review_percentage"
  | "review_count"
  | "review_label"
  | "developers"
  | "publishers"
  | "price_cents"
  | "tag_ids"
  | "metacritic_score"
  | "release_date"
  | "achievements";

export type Source = "appinfo" | "localconfig" | "librarycache" | "family" | "store" | "achievements_api";

export interface FieldValue {
  appid: number;
  field: Field;
  value: unknown;
  source: Source;
  fetched_at: number;
}

export type SourceState =
  | { state: "running" }
  | { state: "done"; updated: number }
  | { state: "skipped"; reason: string }
  | { state: "failed"; error: string };

export type LoadEvent =
  | { kind: "games"; appids: number[] }
  | { kind: "fields"; values: FieldValue[] }
  | { kind: "tag_names"; tags: Record<string, string> }
  | { kind: "status"; source: string; state: SourceState }
  | { kind: "finished" };

export interface SetupStatus {
  steam_dir: string | null;
  account: { steamid64: string; persona_name: string } | null;
  has_api_key: boolean;
  has_family_token: boolean;
  family_token_expires_at: number | null;
  token_page: string;
  api_key_page: string;
  problems: string[];
}

/** One game's known fields; a missing key means "not loaded yet". */
export type GameFields = Partial<Record<Field, unknown>>;
