/** @type {import('stylelint').Config} */
export default {
  extends: ['stylelint-config-standard'],
  plugins: ['stylelint-declaration-strict-value'],
  referenceFiles: ['design/tokens.css'],
  rules: {
    'no-unknown-custom-properties': true,
    'declaration-property-value-disallowed-list': {
      '/.*/': ['/var\\([^)]*,/'],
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
