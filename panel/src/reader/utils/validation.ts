export const NAME_PATTERN = /^[a-z0-9][a-z0-9-]{0,62}$/;

export function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}
