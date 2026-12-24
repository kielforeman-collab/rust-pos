// Exact decimal helpers for quote lines (no floats for money).
// The demo catalog that used to live here is gone: products and
// customers come from the real edge search endpoints (see
// pickers.tsx), the store + currency from /health.

/** Parse a decimal string to a BigInt scaled by 10^4 (money
 * precision). Extra fraction digits round half-up. */
function parseScaled4(text: string): bigint {
  const t = text.trim()
  const neg = t.startsWith('-')
  const [whole, frac = ''] = t.replace(/^[+-]/, '').split('.')
  const fracPadded = (frac + '00000').slice(0, 5)
  let scaled = BigInt(whole || '0') * 10000n + BigInt(fracPadded.slice(0, 4) || '0')
  if (Number(fracPadded[4] ?? '0') >= 5) scaled += 1n
  return neg ? -scaled : scaled
}

function formatScaled4(scaled: bigint): string {
  const neg = scaled < 0n
  const abs = neg ? -scaled : scaled
  const whole = abs / 10000n
  const frac = String(abs % 10000n).padStart(4, '0')
  return `${neg ? '-' : ''}${whole}.${frac}`
}

/** list price with `pct` percent off, exact to 4dp:
 * discounted = list * (100 - pct) / 100. `pct` is a decimal
 * string ("10", "12.5"). Returns the list price unchanged for
 * a zero/invalid pct. */
export function discountedUnitPrice(listPrice: string, pct: string): string {
  const pctScaled = parseScaled4(pct || '0') // pct * 10^4
  if (pctScaled <= 0n) return formatScaled4(parseScaled4(listPrice))
  const list = parseScaled4(listPrice)
  const numerator = list * (1000000n - pctScaled)
  const denominator = 1000000n
  const rounded =
    numerator >= 0n
      ? (numerator + denominator / 2n) / denominator
      : (numerator - denominator / 2n) / denominator
  return formatScaled4(rounded)
}

/** True for a usable manual-discount percent: > 0 and < 100. */
export function isValidDiscountPct(pct: string): boolean {
  const t = pct.trim()
  if (!t) return false
  const scaled = parseScaled4(t)
  return scaled > 0n && scaled < 1000000n
}
