/** @type {import('stylelint').Config} */
export default {
  extends: ['stylelint-config-standard'],
  plugins: ['stylelint-declaration-strict-value'],
  referenceFiles: ['design/tokens.css'],
  rules: {
    'no-unknown-custom-properties': true,
    'color-no-hex': true,
    'color-named': 'never',
    'function-disallowed-list': ['/^(rgb|hsl|hwb|lab|lch|oklab|oklch|color)a?$/'],
    'declaration-property-value-disallowed-list': {
      '/.*/': ['/var\\([^)]*,/'],
      font: ['/["\']/', '/(^|\\s)[\\d.]+(px|rem|em|%)/'],
      '/^(transition|animation)/': ['/cubic-bezier\\(/', '/(^|[\\s,])ease/'],
    },
    'scale-unlimited/declaration-strict-value': [
      [
        '/color$/',
        'background',
        'background-color',
        'border-color',
        'outline-color',
        'fill',
        'stroke',
        'font-family',
        'font-size',
        'border-radius',
        'scrollbar-color',
      ],
      {
        ignoreKeywords: ['inherit', 'transparent', 'currentColor', 'currentcolor', 'none'],
        ignoreValues: {
          'font-size': ['0.9em'],
          'border-radius': ['50%'],
        },
        disableFix: true,
      },
    ],
  },
  overrides: [
    {
      files: ['design/tokens.css'],
      rules: {
        'scale-unlimited/declaration-strict-value': null,
        'color-no-hex': null,
        'function-disallowed-list': null,
      },
    },
    {
      files: ['design/**/*.css'],
      rules: {
        // Approved design sheet ordering is intentional for cascade.
        'no-descending-specificity': null,
      },
    },
  ],
};
