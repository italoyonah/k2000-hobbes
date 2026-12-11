import { transpiler, registerTranspilerPlugin } from "@strudel/transpiler";

const SIGNAL_NAMES = new Set(
  "sine cosine saw isaw tri square rand perlin sine2 cosine2 saw2 isaw2 tri2 square2 rand2".split(" "),
);
const MODULATION_METHODS = new Set(
  "cutoff res sep shape wrap pwm mwheel data polypress bend wet alt".split(" "),
);
const LITERAL_FIRST_CALLS = new Set(
  "prog bus f1 f2 f3 f4 ampenv env2 env3 keymap playMode intonation enable xfade fxv k2mode".split(" "),
);
const LITERAL_OPTION_KEYS = new Set(
  "mode preset effectId config intonation tonic shape rateCtrl trigger color target control pair keymap_id velocityMap pressureMap src1 src2".split(" "),
);

function segmentSignalExpr(node) {
  let root = node;
  while (root?.type === "CallExpression" && root.callee.type === "MemberExpression") {
    if (root.callee.property.name === "segment") return node;
    root = root.callee.object;
  }
  if (root?.type !== "Identifier" || !SIGNAL_NAMES.has(root.name)) return node;
  return {
    type: "CallExpression",
    callee: {
      type: "MemberExpression",
      object: node,
      property: { type: "Identifier", name: "segment" },
      computed: false,
    },
    arguments: [{ type: "Literal", value: 24 }],
  };
}

function segmentOptionsNode(node) {
  if (node?.type === "ArrayExpression") {
    for (const element of node.elements) if (element) segmentOptionsNode(element);
    return;
  }
  if (node?.type !== "ObjectExpression") return;
  for (const prop of node.properties) {
    if (prop.type !== "Property") continue;
    const key = prop.key.name ?? prop.key.value;
    if (key === "mod" && prop.value?.type === "ObjectExpression") {
      for (const entry of prop.value.properties) {
        if (entry.type === "Property") entry.value = segmentSignalExpr(entry.value);
      }
    } else if (key !== "src1" && key !== "src2") {
      prop.value = segmentSignalExpr(prop.value);
    }
  }
}

function disableMiniInSubtree(node, ranges) {
  if (!node || typeof node !== "object") return;
  if (node.type === "Literal" && typeof node.value === "string") {
    if (typeof node.start === "number" && typeof node.end === "number") {
      ranges.push([node.start, node.end]);
    }
    return;
  }
  if (node.type === "ArrayExpression") {
    for (const el of node.elements) disableMiniInSubtree(el, ranges);
  }
}

export const hobbesLiteralPlugin = {
  walk: (context) => ({
    enter(node) {
      if (node.type === "CallExpression") {
        const name =
          node.callee.type === "MemberExpression" && !node.callee.computed
            ? node.callee.property.name
            : node.callee.type === "Identifier"
              ? node.callee.name
              : null;
        if (!name) return;
        if (LITERAL_FIRST_CALLS.has(name) && node.arguments[0]) {
          disableMiniInSubtree(node.arguments[0], context.miniDisableRanges);
        }
        if (name === "fun") {
          if (node.arguments[1]?.type === "ObjectExpression") {
            for (const prop of node.arguments[1].properties) {
              if (prop.type === "Property" && !prop.computed) {
                const key = prop.key.name ?? prop.key.value;
                if (key === "op" || key === "a" || key === "b") {
                  disableMiniInSubtree(prop.value, context.miniDisableRanges);
                }
              }
            }
          } else {
            for (let i = 1; i < Math.min(4, node.arguments.length); i++) {
              disableMiniInSubtree(node.arguments[i], context.miniDisableRanges);
            }
          }
        }
      } else if (node.type === "Property" && !node.computed) {
        const key = node.key.name ?? node.key.value;
        if (LITERAL_OPTION_KEYS.has(key)) {
          disableMiniInSubtree(node.value, context.miniDisableRanges);
        }
      }
    },
    leave(node) {
      if (node.type !== "CallExpression") return;
      const name =
        node.callee.type === "MemberExpression"
          ? node.callee.property.name
          : node.callee.type === "Identifier"
            ? node.callee.name
            : null;
      if (!name) return;
      if (MODULATION_METHODS.has(name) && node.arguments[0]) {
        node.arguments[0] = segmentSignalExpr(node.arguments[0]);
      } else if ((name === "cc" || name === "fxcc") && node.arguments[1]) {
        node.arguments[1] = segmentSignalExpr(node.arguments[1]);
      } else if (/^f[1-4]$/.test(name)) {
        segmentOptionsNode(node.arguments[1] ?? node.arguments[0]);
      } else if (name === "pitch" || name === "k2fx") {
        segmentOptionsNode(node.arguments[0]);
      }
    },
  }),
};

let pluginRegistered = false;
export function registerHobbesTranspilerPlugin() {
  if (pluginRegistered) return;
  pluginRegistered = true;
  registerTranspilerPlugin(hobbesLiteralPlugin);
}

export function hobbesTranspiler(input, options = {}) {
  registerHobbesTranspilerPlugin();
  return transpiler(input, options);
}
