import eslint from '@eslint/js';
import eslintComments from '@eslint-community/eslint-plugin-eslint-comments';
import angular from 'angular-eslint';
import tseslint from 'typescript-eslint';
import layers from './eslint-layers.mjs';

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
      layers,
    },
    rules: {
      '@typescript-eslint/no-explicit-any': 'error',
      'layers/boundary': 'error',
      'eslint-comments/require-description': 'error',
      'eslint-comments/no-unused-disable': 'error',
      'eslint-comments/no-unlimited-disable': 'error',
      'eslint-comments/no-use': [
        'error',
        { allow: ['eslint-disable-line', 'eslint-disable-next-line'] },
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
    },
  },
  {
    files: ['src/browser/**/*.ts', 'src/reader/**/*.ts'],
    ignores: ['**/*.test.ts'],
    rules: {
      '@typescript-eslint/consistent-type-imports': typeImportRule,
    },
  },
);
