/** Matches omhl `data_with_defaults` (crates/omhl/src/guideline_axes.rs). */
export function guidelineDataWithDefaults(
  data: Record<string, unknown>,
): Record<string, unknown> {
  const out = { ...data };
  if (out.force === undefined) {
    out.force = "in-force";
  }
  if (out.transposition === undefined) {
    out.transposition = "not-transposed";
  }
  return out;
}