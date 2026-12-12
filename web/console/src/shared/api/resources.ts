export type Resources = Record<string, string[]>;
const kinds = new Set([
  "tenant",
  "space",
  "page",
  "user",
  "team",
  "site",
  "mount",
  "domain",
  "tag",
  "collection",
  "release",
  "token",
  "export",
  "import",
  "drift",
]);
// Keep only identifiers, never credentials, bodies, or invitation tokens.
export function collectResources(
  previous: Resources,
  value: unknown,
): Resources {
  const next = { ...previous };
  function visit(value: unknown) {
    if (!value || typeof value !== "object") return;
    for (const [key, item] of Object.entries(value)) {
      const kind = key.endsWith("_id") ? key.slice(0, -3) : "";
      if (
        kinds.has(kind) &&
        typeof item === "string" &&
        /^[0-9a-f-]{36}$/i.test(item)
      )
        next[kind] = [
          item,
          ...(next[kind] || []).filter((id) => id !== item),
        ].slice(0, 30);
      else if (item && typeof item === "object") visit(item);
    }
  }
  visit(value);
  return next;
}
