export function formatDate(value: string | Date, locale: string | undefined): string {
  const date = value instanceof Date ? value.toISOString().slice(0, 10) : value;
  return locale === 'ru' ? date.split('-').reverse().join('.') : date;
}
