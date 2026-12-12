export function normalizeLineBreaks(text: string): string {
  return text.replace(/\r\n/g, "\n").replace(/\r/g, "\n");
}

export function normalizeSiblingMarkdown(text: string): string {
  const n = normalizeLineBreaks(text);
  return n.replace(/\n+$/, "");
}