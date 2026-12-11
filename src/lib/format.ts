// Display helpers for the debug table. Turkish locale for numbers and dates.

const numbers = new Intl.NumberFormat("tr-TR");
const dates = new Intl.DateTimeFormat("tr-TR", { year: "numeric", month: "short", day: "numeric" });

export function count(value: unknown): string {
  return typeof value === "number" ? numbers.format(value) : "";
}

export function date(value: unknown): string {
  return typeof value === "number" && value > 0 ? dates.format(new Date(value * 1000)) : "";
}

export function hours(minutes: unknown): string {
  return typeof minutes === "number" ? `${numbers.format(Math.round(minutes / 6) / 10)} sa` : "";
}

export function price(cents: unknown): string {
  return typeof cents === "number" ? `${numbers.format(cents / 100)}` : "";
}

export function list(value: unknown): string {
  return Array.isArray(value) ? value.join(", ") : "";
}

export function achievements(value: unknown): string {
  if (value && typeof value === "object" && "unlocked" in value && "total" in value) {
    const { unlocked, total } = value as { unlocked: number; total: number };
    return `${unlocked}/${total}`;
  }
  return value === null ? "yok" : "";
}

export function tags(ids: unknown, names: Record<string, string>): string {
  return Array.isArray(ids)
    ? ids
        .slice(0, 4)
        .map((id) => names[String(id)] ?? String(id))
        .join(", ")
    : "";
}
