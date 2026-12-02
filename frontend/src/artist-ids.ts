export const artistBatchPath = '/artists/batch';

// IDs arrive as decimal strings. Write JSON numbers directly to avoid rounding u64 IDs.
export function artistIdsJson(ids: Iterable<string>) {
  return '[' + Array.from(ids).join(', ') + ']';
}
