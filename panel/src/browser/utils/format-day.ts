const DAY_FORMATTER = new Intl.DateTimeFormat('pt-BR', {
  day: '2-digit',
  month: '2-digit',
  year: 'numeric',
});

export function formatDay(isoTimestamp: string): string {
  return DAY_FORMATTER.format(new Date(isoTimestamp));
}
