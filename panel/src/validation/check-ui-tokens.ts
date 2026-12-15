import fs from "node:fs";
import path from "node:path";
import ts from "typescript";

type ViolationKind = "raw-color" | "raw-transition-duration";

interface Violation {
  file: string;
  line: number;
  column: number;
  kind: ViolationKind;
}

const SUPPORTED_EXTENSIONS = new Set([".css", ".ts", ".tsx"]);

const ACCEPTED_COLOR_KEYWORDS = new Set([
  "transparent",
  "currentcolor",
  "inherit",
  "initial",
  "unset",
]);

const CSS_NAMED_COLORS = new Set([
  "aliceblue", "antiquewhite", "aqua", "aquamarine", "azure",
  "beige", "bisque", "black", "blanchedalmond", "blue", "blueviolet", "brown", "burlywood",
  "cadetblue", "chartreuse", "chocolate", "coral", "cornflowerblue", "cornsilk", "crimson", "cyan",
  "darkblue", "darkcyan", "darkgoldenrod", "darkgray", "darkgreen", "darkgrey", "darkkhaki",
  "darkmagenta", "darkolivegreen", "darkorange", "darkorchid", "darkred", "darksalmon",
  "darkseagreen", "darkslateblue", "darkslategray", "darkslategrey", "darkturquoise", "darkviolet",
  "deeppink", "deepskyblue", "dimgray", "dimgrey", "dodgerblue",
  "firebrick", "floralwhite", "forestgreen", "fuchsia",
  "gainsboro", "ghostwhite", "gold", "goldenrod", "gray", "green", "greenyellow", "grey",
  "honeydew", "hotpink",
  "indianred", "indigo", "ivory",
  "khaki",
  "lavender", "lavenderblush", "lawngreen", "lemonchiffon", "lightblue", "lightcoral",
  "lightcyan", "lightgoldenrodyellow", "lightgray", "lightgreen", "lightgrey", "lightpink",
  "lightsalmon", "lightseagreen", "lightskyblue", "lightslategray", "lightslategrey",
  "lightsteelblue", "lightyellow", "lime", "limegreen", "linen",
  "magenta", "maroon", "mediumaquamarine", "mediumblue", "mediumorchid", "mediumpurple",
  "mediumseagreen", "mediumslateblue", "mediumspringgreen", "mediumturquoise", "mediumvioletred",
  "midnightblue", "mintcream", "mistyrose", "moccasin",
  "navajowhite", "navy",
  "oldlace", "olive", "olivedrab", "orange", "orangered", "orchid",
  "palegoldenrod", "palegreen", "paleturquoise", "palevioletred", "papayawhip", "peachpuff",
  "peru", "pink", "plum", "powderblue", "purple",
  "rebeccapurple", "red", "rosybrown", "royalblue",
  "saddlebrown", "salmon", "sandybrown", "seagreen", "seashell", "sienna", "silver",
  "skyblue", "slateblue", "slategray", "slategrey", "snow", "springgreen", "steelblue",
  "tan", "teal", "thistle", "tomato", "turquoise",
  "violet",
  "wheat", "white", "whitesmoke",
  "yellow", "yellowgreen",
]);

const COLOR_PROPERTY_NAMES = new Set([
  "color",
  "background",
  "background-color",
  "backgroundColor",
  "border",
  "border-color",
  "borderColor",
  "border-top",
  "borderTop",
  "border-right",
  "borderRight",
  "border-bottom",
  "borderBottom",
  "border-left",
  "borderLeft",
  "border-top-color",
  "borderTopColor",
  "border-right-color",
  "borderRightColor",
  "border-bottom-color",
  "borderBottomColor",
  "border-left-color",
  "borderLeftColor",
  "border-inline",
  "borderInline",
  "border-inline-start",
  "borderInlineStart",
  "border-inline-end",
  "borderInlineEnd",
  "border-inline-color",
  "borderInlineColor",
  "border-inline-start-color",
  "borderInlineStartColor",
  "border-inline-end-color",
  "borderInlineEndColor",
  "border-block",
  "borderBlock",
  "border-block-start",
  "borderBlockStart",
  "border-block-end",
  "borderBlockEnd",
  "border-block-color",
  "borderBlockColor",
  "border-block-start-color",
  "borderBlockStartColor",
  "border-block-end-color",
  "borderBlockEndColor",
  "background-image",
  "backgroundImage",
  "outline",
  "outline-color",
  "outlineColor",
  "fill",
  "stroke",
  "stop-color",
  "stopColor",
  "flood-color",
  "floodColor",
  "lighting-color",
  "lightingColor",
  "caret-color",
  "caretColor",
  "column-rule",
  "columnRule",
  "column-rule-color",
  "columnRuleColor",
  "text-decoration",
  "textDecoration",
  "text-decoration-color",
  "textDecorationColor",
  "text-shadow",
  "textShadow",
  "box-shadow",
  "boxShadow",
  "accent-color",
  "accentColor",
  "scrollbar-color",
  "scrollbarColor",
  "bg",
]);

const TRANSITION_PROPERTY_NAMES = new Set([
  "transition",
  "transition-duration",
  "transitionDuration",
  "transition-delay",
  "transitionDelay",
]);

const REACT_FLOW_VIEWPORT_HELPERS = new Set([
  "fitView",
  "setCenter",
  "setViewport",
  "zoomIn",
  "zoomOut",
  "zoomTo",
  "fitBounds",
]);

const HEX_COLOR_RE = /(?<![a-zA-Z0-9_-])#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{4}|[0-9a-fA-F]{3})(?![0-9a-fA-F_-])/g;
const FUNC_COLOR_RE = /\b(?:rgba?|hsla?)\s*\(/gi;
const TIME_LITERAL_RE = /(?<![a-zA-Z0-9_.-])(\d+(?:\.\d+)?|\.\d+)(ms|s)\b/g;
const WORD_RE = /\b[a-zA-Z]+\b/g;

function buildLineStarts(text: string): number[] {
  const starts = [0];
  for (let i = 0; i < text.length; i++) {
    if (text.charCodeAt(i) === 10) {
      starts.push(i + 1);
    }
  }
  return starts;
}

function offsetToLineCol(starts: number[], offset: number): { line: number; column: number } {
  let lo = 0;
  let hi = starts.length - 1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (starts[mid] <= offset) {
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  const lineIdx = Math.max(0, hi);
  return {
    line: lineIdx + 1,
    column: offset - starts[lineIdx] + 1,
  };
}

function stripCssCommentsAndUrls(css: string): string {
  // Replace comments and url(...) contents with spaces to preserve exact offsets.
  const chars = css.split("");
  let i = 0;
  while (i < chars.length) {
    if (chars[i] === "/" && chars[i + 1] === "*") {
      chars[i] = " ";
      chars[i + 1] = " ";
      i += 2;
      while (i < chars.length && !(chars[i] === "*" && chars[i + 1] === "/")) {
        if (chars[i] !== "\n") chars[i] = " ";
        if (chars[i] === '"' || chars[i] === "'") {
      const quote = chars[i];
      i++;
      while (i < chars.length && chars[i] !== quote) {
        if (chars[i] === "\\" && i + 1 < chars.length) {
          if (chars[i] !== "\n") chars[i] = " ";
          i++;
          if (chars[i] !== "\n") chars[i] = " ";
          i++;
          continue;
        }
        if (chars[i] !== "\n") chars[i] = " ";
        i++;
      }
      if (i < chars.length && chars[i] === quote) {
        i++;
      }
      continue;
    }
    i++;
      }
      if (i < chars.length) {
        chars[i] = " ";
        chars[i + 1] = " ";
        i += 2;
      }
      continue;
    }
    if (
      (chars[i] === "u" || chars[i] === "U") &&
      css.slice(i, i + 4).toLowerCase() === "url("
    ) {
      i += 4;
      while (i < chars.length && chars[i] !== ")") {
        if (chars[i] === '"' || chars[i] === "'") {
          const quote = chars[i];
          chars[i] = " ";
          i++;
          while (i < chars.length && chars[i] !== quote) {
            if (chars[i] === "\\" && i + 1 < chars.length) {
              if (chars[i] !== "\n") chars[i] = " ";
              i++;
              if (chars[i] !== "\n") chars[i] = " ";
              i++;
              continue;
            }
            if (chars[i] !== "\n") chars[i] = " ";
            i++;
          }
          if (i < chars.length && chars[i] === quote) {
            chars[i] = " ";
            i++;
          }
          continue;
        }
        if (chars[i] === "\\" && i + 1 < chars.length) {
          if (chars[i] !== "\n") chars[i] = " ";
          i++;
          if (chars[i] !== "\n") chars[i] = " ";
          i++;
          continue;
        }
        if (chars[i] !== "\n") chars[i] = " ";
        i++;
      }
      continue;
    }
    if (chars[i] === '"' || chars[i] === "'") {
      const quote = chars[i];
      i++;
      while (i < chars.length && chars[i] !== quote) {
        if (chars[i] === "\\" && i + 1 < chars.length) {
          if (chars[i] !== "\n") chars[i] = " ";
          i++;
          if (chars[i] !== "\n") chars[i] = " ";
          i++;
          continue;
        }
        if (chars[i] !== "\n") chars[i] = " ";
        i++;
      }
      if (i < chars.length && chars[i] === quote) {
        i++;
      }
      continue;
    }
    i++;
  }
  return chars.join("");
}

function maskVarCalls(value: string): string {
  // Mask var(--...) custom property names so they are not mistaken for named colors,
  // while preserving fallback values after a comma.
  return value.replace(/(var\(\s*)(--[a-zA-Z0-9_-]+)/g, (_m, prefix, prop) => prefix + " ".repeat(prop.length));
}

function scanColorValue(
  value: string,
  baseOffset: number,
  starts: number[],
  relFile: string,
  violations: Violation[],
  checkNamedColors: boolean
): void {
  const masked = stripCssCommentsAndUrls(maskVarCalls(value));
  const flaggedOffsets = new Set<number>();

  HEX_COLOR_RE.lastIndex = 0;
  let m: RegExpExecArray | null;
  while ((m = HEX_COLOR_RE.exec(masked)) !== null) {
    const absOffset = baseOffset + m.index;
    flaggedOffsets.add(absOffset);
    const { line, column } = offsetToLineCol(starts, absOffset);
    violations.push({ file: relFile, line, column, kind: "raw-color" });
  }

  FUNC_COLOR_RE.lastIndex = 0;
  while ((m = FUNC_COLOR_RE.exec(masked)) !== null) {
    const absOffset = baseOffset + m.index;
    if (!flaggedOffsets.has(absOffset)) {
      flaggedOffsets.add(absOffset);
      const { line, column } = offsetToLineCol(starts, absOffset);
      violations.push({ file: relFile, line, column, kind: "raw-color" });
    }
  }

  if (checkNamedColors) {
    WORD_RE.lastIndex = 0;
    while ((m = WORD_RE.exec(masked)) !== null) {
      const word = m[0].toLowerCase();
      if (ACCEPTED_COLOR_KEYWORDS.has(word)) continue;
      if (CSS_NAMED_COLORS.has(word)) {
        const absOffset = baseOffset + m.index;
        if (!flaggedOffsets.has(absOffset)) {
          flaggedOffsets.add(absOffset);
          const { line, column } = offsetToLineCol(starts, absOffset);
          violations.push({ file: relFile, line, column, kind: "raw-color" });
        }
      }
    }
  }
}

function scanTransitionValue(
  value: string,
  baseOffset: number,
  starts: number[],
  relFile: string,
  violations: Violation[]
): void {
  const masked = stripCssCommentsAndUrls(maskVarCalls(value));
  TIME_LITERAL_RE.lastIndex = 0;
  let m: RegExpExecArray | null;
  while ((m = TIME_LITERAL_RE.exec(masked)) !== null) {
    const num = Number.parseFloat(m[1]);
    if (num > 0) {
      const { line, column } = offsetToLineCol(starts, baseOffset + m.index);
      violations.push({
        file: relFile,
        line,
        column,
        kind: "raw-transition-duration",
      });
    }
  }
}

function checkCssFile(absPath: string, relFile: string, violations: Violation[]): void {
  const raw = fs.readFileSync(absPath, "utf8");
  const starts = buildLineStarts(raw);
  const cleaned = stripCssCommentsAndUrls(raw);

  // Scan CSS declarations inside blocks: property: value;
  const declRe = /([a-zA-Z_-][a-zA-Z0-9_-]*)\s*:\s*([^;{}]+)(?=[;}])/g;
  let match: RegExpExecArray | null;
  while ((match = declRe.exec(cleaned)) !== null) {
    const prop = match[1].toLowerCase();
    const val = match[2];
    const valOffset = match.index + match[0].length - match[2].length;

    // Skip @keyframes selectors or pseudo-classes that look like colons before '{'.
    const afterMatch = cleaned[match.index + match[0].length];
    if (afterMatch === "{") continue;

    if (prop === "animation" || prop === "animation-duration") {
      continue;
    }

    if (TRANSITION_PROPERTY_NAMES.has(prop)) {
      scanTransitionValue(val, valOffset, starts, relFile, violations);
    }

    const isColorProp = COLOR_PROPERTY_NAMES.has(prop) || prop.startsWith("--");
    if (isColorProp) {
      scanColorValue(val, valOffset, starts, relFile, violations, true);
    } else {
      // Even in non-color properties (e.g. background-image gradients), hex/rgb/hsl are raw colors.
      scanColorValue(val, valOffset, starts, relFile, violations, false);
    }
  }
}

function getPropertyNameText(name: ts.PropertyName): string | null {
  if (ts.isIdentifier(name) || ts.isStringLiteral(name) || ts.isNumericLiteral(name)) {
    return name.text;
  }
  return null;
}

function isNonZeroNumericLiteral(node: ts.Expression): boolean {
  if (ts.isNumericLiteral(node)) {
    return Number.parseFloat(node.text) > 0;
  }
  if (
    ts.isPrefixUnaryExpression(node) &&
    node.operator === ts.SyntaxKind.PlusToken &&
    ts.isNumericLiteral(node.operand)
  ) {
    return Number.parseFloat(node.operand.text) > 0;
  }
  return false;
}

function checkTsFile(absPath: string, relFile: string, violations: Violation[]): void {
  const raw = fs.readFileSync(absPath, "utf8");
  const starts = buildLineStarts(raw);
  const scriptKind = absPath.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
  const sourceFile = ts.createSourceFile(absPath, raw, ts.ScriptTarget.Latest, true, scriptKind);

  // Track local variables/defaults initialized to nonzero numbers for duration tracking,
  // and object literals for React Flow options variables.
  const nonZeroNumVars = new Set<string>();
  const objectVars = new Map<string, ts.ObjectLiteralExpression>();

  function collectVars(node: ts.Node): void {
    if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer) {
      if (isNonZeroNumericLiteral(node.initializer)) {
        nonZeroNumVars.add(node.name.text);
      } else if (ts.isObjectLiteralExpression(node.initializer)) {
        objectVars.set(node.name.text, node.initializer);
      }
    } else if (ts.isParameter(node) && ts.isIdentifier(node.name) && node.initializer) {
      if (isNonZeroNumericLiteral(node.initializer)) {
        nonZeroNumVars.add(node.name.text);
      }
    }
    ts.forEachChild(node, collectVars);
  }
  collectVars(sourceFile);

  function checkDurationExpr(expr: ts.Expression): void {
    if (isNonZeroNumericLiteral(expr)) {
      const { line, column } = offsetToLineCol(starts, expr.getStart(sourceFile));
      violations.push({
        file: relFile,
        line,
        column,
        kind: "raw-transition-duration",
      });
    } else if (ts.isIdentifier(expr) && nonZeroNumVars.has(expr.text)) {
      const { line, column } = offsetToLineCol(starts, expr.getStart(sourceFile));
      violations.push({
        file: relFile,
        line,
        column,
        kind: "raw-transition-duration",
      });
    } else if (ts.isStringLiteralLike(expr)) {
      scanTransitionValue(
        expr.text,
        expr.getStart(sourceFile) + 1,
        starts,
        relFile,
        violations
      );
    }
  }

  const checkedObjects = new Set<ts.ObjectLiteralExpression>();

  function checkOptionsObjectForDuration(obj: ts.ObjectLiteralExpression): void {
    if (checkedObjects.has(obj)) return;
    checkedObjects.add(obj);
    for (const prop of obj.properties) {
      if (ts.isPropertyAssignment(prop)) {
        const key = getPropertyNameText(prop.name);
        if (key === "duration") {
          checkDurationExpr(prop.initializer);
        }
      } else if (ts.isShorthandPropertyAssignment(prop)) {
        if (prop.name.text === "duration" && nonZeroNumVars.has("duration")) {
          const { line, column } = offsetToLineCol(starts, prop.name.getStart(sourceFile));
          violations.push({
            file: relFile,
            line,
            column,
            kind: "raw-transition-duration",
          });
        }
      }
    }
  }

  function visit(node: ts.Node): void {
    // 1. Property assignments in object literals (style objects, theme maps, etc.)
    if (ts.isPropertyAssignment(node)) {
      const key = getPropertyNameText(node.name);
      if (key !== null) {
        if (TRANSITION_PROPERTY_NAMES.has(key) && ts.isStringLiteralLike(node.initializer)) {
          scanTransitionValue(
            node.initializer.text,
            node.initializer.getStart(sourceFile) + 1,
            starts,
            relFile,
            violations
          );
        }
        const isColorProp = COLOR_PROPERTY_NAMES.has(key) || key.startsWith("--");
        if (isColorProp && ts.isStringLiteralLike(node.initializer)) {
          scanColorValue(
            node.initializer.text,
            node.initializer.getStart(sourceFile) + 1,
            starts,
            relFile,
            violations,
            true
          );
        }
      }
    }

    // 2. JSX attributes like color="#fff", stroke="red", or fill={"#f00"}
    if (ts.isJsxAttribute(node) && node.initializer) {
      const attrName = node.name.getText(sourceFile);
      if (COLOR_PROPERTY_NAMES.has(attrName)) {
        if (ts.isStringLiteral(node.initializer)) {
          scanColorValue(
            node.initializer.text,
            node.initializer.getStart(sourceFile) + 1,
            starts,
            relFile,
            violations,
            true
          );
        } else if (
          ts.isJsxExpression(node.initializer) &&
          node.initializer.expression &&
          ts.isStringLiteralLike(node.initializer.expression)
        ) {
          scanColorValue(
            node.initializer.expression.text,
            node.initializer.expression.getStart(sourceFile) + 1,
            starts,
            relFile,
            violations,
            true
          );
        }
      }
    }

    // 3. React Flow viewport helpers and Element.animate(...)
    if (ts.isCallExpression(node)) {
      let calleeName: string | null = null;
      if (ts.isIdentifier(node.expression)) {
        calleeName = node.expression.text;
      } else if (ts.isPropertyAccessExpression(node.expression)) {
        calleeName = node.expression.name.text;
      }

      if (calleeName && REACT_FLOW_VIEWPORT_HELPERS.has(calleeName)) {
        for (const arg of node.arguments) {
          if (ts.isObjectLiteralExpression(arg)) {
            checkOptionsObjectForDuration(arg);
          } else if (ts.isIdentifier(arg)) {
            const obj = objectVars.get(arg.text);
            if (obj) {
              checkOptionsObjectForDuration(obj);
            }
          }
        }
      } else if (calleeName === "animate" && node.arguments.length >= 2) {
        const secondArg = node.arguments[1];
        if (ts.isObjectLiteralExpression(secondArg)) {
          checkOptionsObjectForDuration(secondArg);
        } else if (ts.isIdentifier(secondArg)) {
          const obj = objectVars.get(secondArg.text);
          if (obj) {
            checkOptionsObjectForDuration(obj);
          } else {
            checkDurationExpr(secondArg);
          }
        } else {
          checkDurationExpr(secondArg);
        }
      }
    }

    ts.forEachChild(node, visit);
  }

  visit(sourceFile);
}

function collectFiles(
  inputs: string[],
  cwd: string,
  excludedThemePath: string
): string[] | null {
  const seen = new Set<string>();
  const result: string[] = [];

  function walkDir(dir: string): void {
    const entries = fs.readdirSync(dir, { withFileTypes: true });
    for (const entry of entries) {
      const full = path.join(dir, entry.name);
      if (entry.isDirectory()) {
        if (entry.name === "node_modules" || entry.name === ".git") continue;
        walkDir(full);
      } else if (entry.isFile()) {
        const ext = path.extname(entry.name).toLowerCase();
        if (!SUPPORTED_EXTENSIONS.has(ext)) continue;
        const resolved = path.resolve(full);
        if (resolved === excludedThemePath) continue;
        if (!seen.has(resolved)) {
          seen.add(resolved);
          result.push(resolved);
        }
      }
    }
  }

  for (const input of inputs) {
    if (!input || input.trim() === "") {
      return null;
    }
    const resolved = path.resolve(cwd, input);
    if (!fs.existsSync(resolved)) {
      return null;
    }
    const stat = fs.statSync(resolved);
    if (stat.isDirectory()) {
      walkDir(resolved);
    } else if (stat.isFile()) {
      const ext = path.extname(resolved).toLowerCase();
      if (!SUPPORTED_EXTENSIONS.has(ext)) {
        return null;
      }
      if (resolved !== excludedThemePath && !seen.has(resolved)) {
        seen.add(resolved);
        result.push(resolved);
      }
    } else {
      return null;
    }
  }

  return result;
}

function main(): number {
  const args = process.argv.slice(2);
  if (args.length === 0) {
    console.error("Usage: npx tsx src/validation/check-ui-tokens.ts <path> [<path> ...]");
    return 2;
  }

  const cwd = process.cwd();
  const excludedThemePath = path.resolve(cwd, "web/src/styles/theme.css");
  const files = collectFiles(args, cwd, excludedThemePath);
  if (files === null) {
    console.error("Invalid or unsupported input path.");
    return 2;
  }

  const violations: Violation[] = [];
  for (const absPath of files) {
    const relFile = path.relative(cwd, absPath).split(path.sep).join("/");
    if (absPath.endsWith(".css")) {
      checkCssFile(absPath, relFile, violations);
    } else {
      checkTsFile(absPath, relFile, violations);
    }
  }

  violations.sort((a, b) => {
    if (a.file !== b.file) return a.file.localeCompare(b.file);
    if (a.line !== b.line) return a.line - b.line;
    return a.column - b.column;
  });

  for (const v of violations) {
    console.log(`${v.file}:${v.line}:${v.column} ${v.kind}`);
  }

  return violations.length > 0 ? 1 : 0;
}

process.exit(main());
