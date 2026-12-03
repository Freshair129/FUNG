import assert from "node:assert/strict";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import test from "node:test";

/**
 * Static, deterministic accessibility guards for the design system.
 *
 * Scope: source text only. These checks cannot prove rendered contrast, screen
 * reader output, real zoom/reflow, Windows High Contrast rendering or reduced
 * motion behaviour in a browser; that acceptance still needs a human (see
 * docs/plans/2026-10-16-design-system-source-of-truth.md).
 */

const root = resolve(import.meta.dirname, "..");
const posix = (path) => relative(root, path).split("\\").join("/");

function walk(dir, extensions) {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return walk(path, extensions);
    return extensions.some((extension) => name.endsWith(extension)) ? [path] : [];
  });
}

const cssFiles = walk(join(root, "src"), [".css"]).map((path) => ({
  path: posix(path),
  text: readFileSync(path, "utf8").replace(/\/\*[\s\S]*?\*\//g, ""),
}));
const tsxFiles = walk(join(root, "src"), [".tsx"]).map((path) => ({
  path: posix(path),
  text: readFileSync(path, "utf8"),
}));

/** Parse CSS into style rules, each with its selector, declarations and enclosing at-rule preludes. */
function parseRules(text) {
  const rules = [];
  const stack = [];
  let buffer = "";
  for (const character of text) {
    if (character === "{") {
      stack.push({ prelude: buffer.trim(), body: "", children: false });
      buffer = "";
    } else if (character === "}") {
      const block = stack.pop();
      if (!block) continue;
      const declarations = (block.body + buffer).trim();
      if (!block.children && !block.prelude.startsWith("@")) {
        rules.push({
          selector: block.prelude,
          declarations,
          context: stack.map((entry) => entry.prelude).filter((prelude) => prelude.startsWith("@")),
        });
      } else if (block.prelude.startsWith("@") && /^@(?:-\w+-)?keyframes/.test(block.prelude) === false && !block.children) {
        rules.push({ selector: block.prelude, declarations, context: stack.map((entry) => entry.prelude), atRule: true });
      }
      buffer = "";
    } else if (character === ";" && stack.length) {
      stack[stack.length - 1].body += `${buffer};`;
      buffer = "";
    } else {
      buffer += character;
    }
    if (character === "{" && stack.length > 1) stack[stack.length - 2].children = true;
  }
  return rules;
}

const rulesByFile = new Map(cssFiles.map((file) => [file.path, parseRules(file.text)]));
const declarationsOf = (rule) =>
  rule.declarations
    .split(";")
    .map((entry) => entry.trim())
    .filter(Boolean)
    .map((entry) => {
      const index = entry.indexOf(":");
      return [entry.slice(0, index).trim().toLowerCase(), entry.slice(index + 1).trim()];
    });

const inReducedMotion = (rule) => rule.context.some((prelude) => /prefers-reduced-motion\s*:\s*reduce/.test(prelude));
const isMotionValue = (value) => {
  const cleaned = value.replace(/!important/g, "").trim();
  return !/^(none|0|0s|0ms|initial|unset)(\s|,|$)/.test(cleaned) || /,/.test(cleaned);
};

test("every stylesheet that animates, transitions or smooth-scrolls has a reduced-motion override", () => {
  const motionFiles = [];
  const missing = [];
  for (const [path, rules] of rulesByFile) {
    const motion = rules
      .filter((rule) => !rule.atRule && !inReducedMotion(rule))
      .flatMap((rule) => declarationsOf(rule))
      .filter(
        ([property, value]) =>
          (["animation", "animation-name", "transition", "transition-duration"].includes(property) && isMotionValue(value)) ||
          (property === "scroll-behavior" && /smooth/.test(value)),
      );
    if (!motion.length) continue;
    motionFiles.push(path);
    const overrides = rules
      .filter((rule) => !rule.atRule && inReducedMotion(rule))
      .flatMap((rule) => declarationsOf(rule))
      .filter(([property]) =>
        ["animation", "animation-name", "animation-duration", "transition", "transition-duration", "transform", "scroll-behavior"].includes(property),
      );
    if (!overrides.length) missing.push(path);
  }
  assert.ok(motionFiles.length >= 10, `expected to find motion in the application stylesheets, found ${motionFiles.length}`);
  assert.deepEqual(missing, [], `stylesheets with motion but no prefers-reduced-motion override: ${missing.join(", ")}`);
});

test("smooth scrolling is always paired with a reduced-motion scroll-behavior reset", () => {
  const unpaired = [];
  for (const [path, rules] of rulesByFile) {
    const smooth = rules.some(
      (rule) => !rule.atRule && !inReducedMotion(rule) && declarationsOf(rule).some(([p, v]) => p === "scroll-behavior" && /smooth/.test(v)),
    );
    const reset = rules.some(
      (rule) => !rule.atRule && inReducedMotion(rule) && declarationsOf(rule).some(([p, v]) => p === "scroll-behavior" && /auto/.test(v)),
    );
    if (smooth && !reset) unpaired.push(path);
  }
  assert.deepEqual(unpaired, []);
});

test("forced-colors adjustments exist for the desktop glass shell and are never disabled wholesale", () => {
  const forcedColorFiles = cssFiles.filter((file) => /@media[^{]*forced-colors\s*:\s*active/.test(file.text)).map((file) => file.path);
  for (const required of [
    "src/components/desktop/LiquidGlass.css",
    "src/components/desktop/CompanionPanel.css",
    "src/components/desktop/DesktopStudio.css",
    "src/components/SettingsPanel.css",
  ]) {
    assert.ok(forcedColorFiles.includes(required), `${required} must keep a forced-colors: active block`);
  }
  // Opting out of forced colors would defeat Windows High Contrast for that element.
  const optOuts = cssFiles.filter((file) => /forced-color-adjust\s*:\s*none/.test(file.text)).map((file) => file.path);
  assert.deepEqual(optOuts, [], "forced-color-adjust: none requires an allow-list entry with a reason");
});

test("global and shell focus-visible rules draw a real outline from focus tokens", () => {
  const styles = rulesByFile.get("src/styles.css");
  const focusRule = styles.find(
    (rule) => /:focus-visible/.test(rule.selector) && /\[data-fung-root\]/.test(rule.selector) && !rule.atRule,
  );
  assert.ok(focusRule, "src/styles.css must define a [data-fung-root] :focus-visible rule");
  const declarations = Object.fromEntries(declarationsOf(focusRule));
  assert.match(declarations.outline, /var\(--fung-focus-width\)\s+solid\s+var\(--fung-focus\)/);
  assert.match(declarations["outline-offset"], /var\(--fung-focus-offset\)/);
  const mobile = rulesByFile.get("src/mobile/mobile.css");
  assert.ok(
    mobile.some((rule) => /:focus-visible/.test(rule.selector) && /outline:\s*var\(--fung-focus-width\)/.test(rule.declarations)),
    "src/mobile/mobile.css must define a focus-visible outline from focus tokens",
  );
});

/**
 * `outline: none|0` removes the indicator. Each remaining use must be listed here with the reason
 * a replacement exists elsewhere. Anything else must keep a transparent outline (still drawn in
 * forced-colors mode) or another visible replacement in the same rule.
 */
const OUTLINE_REMOVAL_ALLOW_LIST = [
  {
    file: "src/components/desktop/DesktopStudio.css",
    selector: 'h1:focus',
    reason: "Programmatic focus target (tabindex=-1 heading) after route change; not an interactive control.",
  },
  {
    file: "src/mobile/mobile.css",
    selector: ".m-search input",
    reason: "Overridden by the .m-app :where(button, input, ...):focus-visible outline rule (higher specificity).",
  },
  {
    file: "src/mobile/mobile.css",
    selector: ".m-sheet > input",
    reason: "Overridden by the .m-app :where(button, input, textarea, select):focus-visible outline rule.",
  },
];

test("outline removal is allow-listed or replaced with a forced-colors-visible outline", () => {
  const offenders = [];
  const used = new Set();
  for (const [path, rules] of rulesByFile) {
    for (const rule of rules) {
      if (rule.atRule) continue;
      for (const [property, value] of declarationsOf(rule)) {
        if (property !== "outline" || !/^(none|0)(\s|$)/.test(value.replace(/!important/g, "").trim())) continue;
        const allowed = OUTLINE_REMOVAL_ALLOW_LIST.findIndex((entry) => entry.file === path && rule.selector.includes(entry.selector));
        if (allowed >= 0) {
          used.add(allowed);
          continue;
        }
        offenders.push(`${path}: ${rule.selector}`);
      }
    }
  }
  assert.deepEqual(offenders, [], "outline: none/0 without allow-list entry");
  assert.equal(used.size, OUTLINE_REMOVAL_ALLOW_LIST.length, "stale outline allow-list entry; remove it");
  for (const entry of OUTLINE_REMOVAL_ALLOW_LIST) assert.ok(entry.reason.length > 20);
});

test("form inputs that restyle :focus keep a transparent outline instead of removing it", () => {
  for (const path of ["src/web/AccountSettings.css", "src/web/Dashboard.css"]) {
    const focusRules = rulesByFile.get(path).filter((rule) => /:focus\b/.test(rule.selector) && !/:focus-visible/.test(rule.selector));
    assert.ok(focusRules.length > 0, `${path} should still restyle input focus`);
    for (const rule of focusRules) {
      const outline = Object.fromEntries(declarationsOf(rule)).outline;
      assert.ok(outline && /transparent/.test(outline), `${path} ${rule.selector} must use a transparent outline`);
    }
  }
});

test("the HTML entry point does not block browser zoom", () => {
  const html = readFileSync(join(root, "index.html"), "utf8");
  const viewport = html.match(/<meta[^>]*name=["']viewport["'][^>]*>/i)?.[0];
  assert.ok(viewport, "index.html must declare a viewport meta");
  assert.doesNotMatch(viewport, /user-scalable\s*=\s*(no|0)/i);
  assert.doesNotMatch(viewport, /maximum-scale/i);
  assert.doesNotMatch(viewport, /minimum-scale/i);
  assert.match(html, /<html[^>]*\blang=/i, "index.html must declare a document language");
});

/**
 * Tiny text is a zoom/legibility risk. The number of declarations below 10px cannot grow; lower the
 * baseline when they are migrated to type tokens. This is a ratchet, not a statement that the
 * current count is acceptable.
 */
const SUB_10PX_FONT_SIZE_BASELINE = 51;

test("sub-10px fixed font sizes do not increase", () => {
  let count = 0;
  for (const file of cssFiles) {
    for (const match of file.text.matchAll(/font-size\s*:\s*([0-9.]+)px/g)) {
      if (Number(match[1]) < 10) count += 1;
    }
  }
  assert.ok(count <= SUB_10PX_FONT_SIZE_BASELINE, `sub-10px font-size declarations rose to ${count} (baseline ${SUB_10PX_FONT_SIZE_BASELINE})`);
});

/** Scan JSX for opening tags, honouring braces and quotes inside attributes. */
function* openingTags(text, tagName) {
  const pattern = new RegExp(`<${tagName}(?=[\\s>/])`, "g");
  for (const match of text.matchAll(pattern)) {
    let index = match.index + match[0].length;
    let depth = 0;
    let quote = "";
    for (; index < text.length; index += 1) {
      const character = text[index];
      if (quote) {
        if (character === quote && text[index - 1] !== "\\") quote = "";
      } else if (depth === 0 && (character === '"' || character === "'")) {
        quote = character;
      } else if (character === "{") {
        depth += 1;
      } else if (character === "}") {
        depth -= 1;
      } else if (character === ">" && depth === 0 && text[index - 1] !== "=") {
        break;
      }
    }
    const attributes = text.slice(match.index + match[0].length, index);
    yield { attributes, end: index + 1, selfClosing: attributes.trimEnd().endsWith("/"), start: match.index };
  }
}

const line = (text, offset) => text.slice(0, offset).split("\n").length;

/**
 * Buttons with no text and no own accessible name. `match` is a substring of the button source.
 * Keep this list short; every entry is either a justified exception or a known gap.
 */
const ICON_BUTTON_ALLOW_LIST = [
  {
    file: "src/components/CloudProvidersPanel.tsx",
    match: "cloud-providers-switch",
    reason: "role=switch nested inside a <label> whose <span> text names it.",
  },
  {
    file: "src/mobile/MobileApp.tsx",
    match: "<Sparkles size={20} />",
    reason: "KNOWN GAP: note-detail title bar action has no handler and no defined purpose yet; label it when wired.",
  },
];

test("icon-only buttons expose an accessible name", () => {
  const offenders = [];
  let inspected = 0;
  let iconOnly = 0;
  for (const file of tsxFiles) {
    for (const tag of openingTags(file.text, "button")) {
      if (tag.selfClosing) continue;
      const close = file.text.indexOf("</button>", tag.end);
      if (close < 0) continue;
      inspected += 1;
      const children = file.text.slice(tag.end, close);
      const textual = children
        .replace(/\{\/\*[\s\S]*?\*\/\}/g, "")
        .replace(/<[^>]*>/g, "")
        .replace(/\s+/g, "");
      if (textual.length > 0 || !/</.test(children)) continue;
      iconOnly += 1;
      const named = /\b(aria-label|aria-labelledby|title)\s*=/.test(tag.attributes) || /\{\.\.\./.test(tag.attributes);
      if (named) continue;
      const source = file.text.slice(tag.start, close);
      if (ICON_BUTTON_ALLOW_LIST.some((entry) => entry.file === file.path && source.includes(entry.match))) continue;
      offenders.push(`${file.path}:${line(file.text, tag.start)}`);
    }
  }
  assert.ok(inspected > 100, `expected to inspect the application buttons, saw ${inspected}`);
  assert.ok(iconOnly > 0, "the icon-only button detector found no icon buttons; the scanner may be broken");
  assert.deepEqual(offenders, [], "icon-only buttons need aria-label, aria-labelledby or title (or an allow-list reason)");
});

test("every img element declares an alt attribute", () => {
  const offenders = [];
  for (const file of tsxFiles) {
    for (const tag of openingTags(file.text, "img")) {
      if (!/\balt\s*=/.test(tag.attributes)) offenders.push(`${file.path}:${line(file.text, tag.start)} <img> without alt`);
    }
  }
  assert.deepEqual(offenders, []);
});
