import { builtinModules } from 'node:module';
import eslint from '@eslint/js';
import eslintComments from '@eslint-community/eslint-plugin-eslint-comments';
import angular from 'angular-eslint';
import tseslint from 'typescript-eslint';

const layerPattern = (layer) =>
  `^(?:\\.\\.?\\/)+${layer}(?:\\/|$)|^#${layer}(?:\\/|$)|(?:^|\\/)src\\/${layer}(?:\\/|$)`;

const denyLayer = (layer, message, allowTypeImports = false) => ({
  regex: layerPattern(layer),
  allowTypeImports,
  message,
});

const nodeBuiltinPaths = (message) =>
  builtinModules.map((name) => ({
    name,
    allowTypeImports: false,
    message,
  }));

const nodePrefixPattern = (message) => ({
  regex: '^node:',
  allowTypeImports: false,
  message,
});

const typeImportRule = [
  'error',
  {
    prefer: 'type-imports',
    fixStyle: 'separate-type-imports',
    disallowTypeAnnotations: false,
  },
];

export default tseslint.config(
  {
    ignores: ['dist/**', 'node_modules/**', '.angular/**', 'package-lock.json'],
  },
  {
    files: ['**/*.ts'],
    extends: [
      eslint.configs.recommended,
      ...tseslint.configs.strictTypeChecked,
      ...tseslint.configs.stylisticTypeChecked,
      ...angular.configs.tsAll,
    ],
    languageOptions: {
      parserOptions: {
        projectService: true,
        tsconfigRootDir: import.meta.dirname,
      },
    },
    plugins: {
      'eslint-comments': eslintComments,
    },
    rules: {
      '@typescript-eslint/no-explicit-any': 'error',
      'eslint-comments/require-description': 'error',
      'eslint-comments/no-unused-disable': 'error',
      'eslint-comments/no-unlimited-disable': 'error',
      'eslint-comments/no-use': [
        'error',
        { allow: ['eslint-disable-line', 'eslint-disable-next-line'] },
      ],
      'no-restricted-imports': [
        'error',
        {
          patterns: [
            {
              regex:
                '^\\.{1,2}\\/(?:.*\\/(?:\\.(?:\\/|$)|[^./][^/]*\\/\\.\\.(?:\\/|$))|[^./][^/]*\\/\\.\\.(?:\\/|$))',
              message: 'Relative import paths must not contain redundant `.` or `..` segments.',
            },
          ],
        },
      ],
      '@angular-eslint/directive-selector': [
        'error',
        {
          type: 'attribute',
          prefix: 'app',
          style: 'camelCase',
        },
      ],
      '@angular-eslint/component-selector': [
        'error',
        {
          type: 'element',
          prefix: 'app',
          style: 'kebab-case',
        },
      ],
      '@typescript-eslint/consistent-type-definitions': 'error',
    },
  },
  {
    files: ['**/*.html', '**/*inline-template*.component.html'],
    extends: [...angular.configs.templateAll],
    rules: {
      // This delivery is single-locale; i18n attributes are not used yet.
      '@angular-eslint/template/i18n': 'off',
      // A signal is read by calling it: each component exposes a single computed view named vm.
      '@angular-eslint/template/no-call-expression': ['error', { allowList: ['vm'] }],
    },
  },
  {
    files: ['src/browser/**/*.ts'],
    processor: angular.createProcessor(),
  },
  {
    files: ['src/reader/**/*.ts'],
    languageOptions: {
      // The reader tests take the Vitest functions from the globals, never from an import.
      globals: Object.fromEntries(
        [
          'afterAll',
          'afterEach',
          'beforeAll',
          'beforeEach',
          'describe',
          'expect',
          'it',
          'onTestFailed',
          'onTestFinished',
          'vi',
        ].map((name) => [name, 'readonly']),
      ),
    },
  },
  {
    files: ['**/*.test.ts'],
    ignores: ['src/reader/**/*.test.ts'],
    rules: {
      'no-restricted-syntax': [
        'error',
        {
          selector: 'Program',
          message: 'Test files (*.test.ts) are only allowed under src/reader/.',
        },
      ],
    },
  },
  {
    files: ['src/browser/**/*.ts'],
    rules: {
      '@typescript-eslint/member-ordering': [
        'error',
        {
          default: ['field', 'constructor', 'public-method', 'protected-method', 'private-method'],
        },
      ],
    },
  },
  {
    files: ['src/browser/**/*.ts'],
    ignores: ['src/browser/utils/**/*.ts', '**/*.test.ts'],
    rules: {
      'no-restricted-syntax': [
        'error',
        {
          selector:
            ':matches(Program, ExportNamedDeclaration) > :matches(FunctionDeclaration, VariableDeclaration:has(> VariableDeclarator > :matches(ArrowFunctionExpression, FunctionExpression)))',
          message:
            'Use a method of the class, or move a function shared by files to src/browser/utils/.',
        },
      ],
    },
  },
  {
    files: ['src/contract/**/*.ts'],
    rules: {
      'no-restricted-syntax': [
        'error',
        {
          selector:
            'Program > :not(TSInterfaceDeclaration, TSTypeAliasDeclaration, ImportDeclaration[importKind="type"], ExportNamedDeclaration[exportKind="type"], ExportNamedDeclaration[declaration.type="TSInterfaceDeclaration"], ExportNamedDeclaration[declaration.type="TSTypeAliasDeclaration"])',
          message:
            'Contract layer may only contain types (interface, type alias, type imports, and type exports).',
        },
      ],
      '@typescript-eslint/no-restricted-imports': [
        'error',
        {
          paths: nodeBuiltinPaths('Contract layer must not import Node modules.'),
          patterns: [
            denyLayer('reader', 'Contract layer must not import the reader layer.'),
            denyLayer('browser', 'Contract layer must not import the browser layer.'),
            denyLayer('server', 'Contract layer must not import the server layer.'),
            nodePrefixPattern('Contract layer must not import Node modules.'),
          ],
        },
      ],
    },
  },
  {
    files: ['src/browser/**/*.ts'],
    rules: {
      '@typescript-eslint/consistent-type-imports': typeImportRule,
      '@typescript-eslint/no-restricted-imports': [
        'error',
        {
          paths: nodeBuiltinPaths('Browser layer must not import Node modules.'),
          patterns: [
            denyLayer('reader', 'Browser layer must not import the reader layer.'),
            denyLayer('server', 'Browser layer must not import the server layer.'),
            denyLayer('contract', 'Browser may only import contract symbols as types.', true),
            nodePrefixPattern('Browser layer must not import Node modules.'),
          ],
        },
      ],
    },
  },
  {
    files: ['src/reader/**/*.ts'],
    ignores: ['src/reader/**/*.test.ts'],
    rules: {
      '@typescript-eslint/consistent-type-imports': typeImportRule,
      '@typescript-eslint/no-restricted-imports': [
        'error',
        {
          patterns: [
            denyLayer('browser', 'Reader layer must not import the browser layer.'),
            denyLayer('server', 'Reader layer must not import the server layer.'),
            denyLayer('contract', 'Reader may only import contract symbols as types.', true),
          ],
        },
      ],
    },
  },
  {
    files: ['src/reader/**/*.test.ts'],
    rules: {
      '@typescript-eslint/no-restricted-imports': [
        'error',
        {
          patterns: [
            denyLayer('browser', 'Reader tests must not import the browser layer.'),
            denyLayer('server', 'Reader tests must not import the server layer.'),
          ],
        },
      ],
    },
  },
  {
    files: ['src/server/**/*.ts'],
    rules: {
      '@typescript-eslint/no-restricted-imports': [
        'error',
        {
          patterns: [denyLayer('browser', 'Server must not import the browser layer.')],
        },
      ],
    },
  },
);
