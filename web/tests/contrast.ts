// The contrast an element's text is drawn with, worked out from its `text-*` and `bg-*` token
// utilities and the values in `tokens.css` (jsdom computes no Tailwind styles).
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

const tokens = new Map<string, string>();
const css = readFileSync(resolve(process.cwd(), "src/styles/tokens.css"), "utf8");
for (const [, name, hex] of css.slice(0, css.indexOf("@media")).matchAll(/--([\w-]+):\s*(#[0-9a-f]{6})\b/g))
  tokens.set(name, hex);

/** The token colour of the nearest element (itself first) with a `<prefix>-<token>` class. */
function colourOf(el: Element | null, prefix: "text" | "bg"): string {
  for (; el !== null; el = el.parentElement) {
    for (const name of el.classList) {
      const hex = name.startsWith(`${prefix}-`) ? tokens.get(name.slice(prefix.length + 1)) : undefined;
      if (hex !== undefined) return hex;
    }
  }
  return tokens.get(prefix === "text" ? "fg" : "bg")!;
}

function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function contrastOf(el: Element): number {
  const [light, dark] = [luminance(colourOf(el, "text")), luminance(colourOf(el, "bg"))].sort((a, b) => b - a);
  return (light + 0.05) / (dark + 0.05);
}
