import { isBuiltin } from 'node:module';
import path from 'node:path';

const SOURCE_ROOT = path.join(import.meta.dirname, 'src');
const LAYERS = ['contract', 'reader', 'browser', 'server'];

const ALLOWED = {
  contract: { layers: {}, packages: false, builtins: false },
  reader: { layers: { contract: 'type' }, packages: true, builtins: true },
  browser: { layers: { contract: 'type' }, packages: true, builtins: false },
  server: { layers: { contract: 'any', reader: 'any' }, packages: true, builtins: true },
};

const layerOf = (file) => {
  const layer = path.relative(SOURCE_ROOT, file).split(path.sep)[0];
  return LAYERS.includes(layer) ? layer : null;
};

// The layer comes from the resolved path, so no spelling of the same file escapes the rule.
const targetOf = (specifier, filename) => {
  if (/^(?:\.{1,2}(?:\/|$)|\/)/.test(specifier)) {
    return { layer: layerOf(path.resolve(path.dirname(filename), specifier)) };
  }
  const alias = /^(?:#|@\/|~\/|(?:.*\/)?src\/)([a-z]+)(?:\/|$)/.exec(specifier)?.[1];
  if (LAYERS.includes(alias)) {
    return { layer: alias };
  }
  return isBuiltin(specifier) ? { builtin: true } : { package: true };
};

const layerBoundary = {
  meta: {
    type: 'problem',
    schema: [],
    messages: {
      layer: 'The {{from}} layer must not import the {{to}} layer.',
      outside: 'The {{from}} layer must not import a file outside the layers.',
      typeOnly: 'The {{from}} layer may only import the {{to}} layer with `import type`.',
      builtin: 'The {{from}} layer must not import Node modules.',
      package: 'The {{from}} layer must not import packages.',
      dynamic: 'Import with a literal path, so the layer can be checked.',
    },
  },
  create(context) {
    const from = layerOf(context.filename);
    if (from === null) {
      return {};
    }
    const allowed = ALLOWED[from];

    const check = (node, source, isType) => {
      if (typeof source?.value !== 'string') {
        context.report({ node, messageId: 'dynamic' });
        return;
      }
      const target = targetOf(source.value, context.filename);
      if (target.builtin === true || target.package === true) {
        const kind = target.builtin === true ? 'builtin' : 'package';
        if (!allowed[`${kind}s`]) {
          context.report({ node, messageId: kind, data: { from } });
        }
        return;
      }
      const to = target.layer;
      if (to === from) {
        return;
      }
      if (to === null) {
        context.report({ node, messageId: 'outside', data: { from } });
        return;
      }
      const access = allowed.layers[to];
      if (access === undefined) {
        context.report({ node, messageId: 'layer', data: { from, to } });
      } else if (access === 'type' && !isType) {
        context.report({ node, messageId: 'typeOnly', data: { from, to } });
      }
    };

    return {
      ImportDeclaration: (node) => check(node, node.source, node.importKind === 'type'),
      ExportAllDeclaration: (node) => check(node, node.source, node.exportKind === 'type'),
      ExportNamedDeclaration: (node) => {
        if (node.source !== null) {
          check(node, node.source, node.exportKind === 'type');
        }
      },
      ImportExpression: (node) => check(node, node.source, false),
      TSImportType: (node) => check(node, node.source ?? node.argument?.literal, true),
      TSExternalModuleReference: (node) => check(node, node.expression, false),
    };
  },
};

export default { rules: { boundary: layerBoundary } };
