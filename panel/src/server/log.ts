export function logEvent(payload: Record<string, unknown>): void {
  console.error(JSON.stringify(payload));
}

export function startupError(code: string, message: string): never {
  console.error(JSON.stringify({ error: { code, message } }));
  process.exit(1);
}