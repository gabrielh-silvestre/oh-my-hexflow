import tseslint from "typescript-eslint";

export default [
  {
    files: ["web/src/**/*.{ts,tsx}"],
    languageOptions: {
      parser: tseslint.parser,
    },
    rules: {
      "no-restricted-syntax": [
        "error",
        {
          selector:
            "CallExpression[callee.name=/^use(Layout)?Effect$/], CallExpression[callee.property.name=/^use(Layout)?Effect$/]",
          message:
            "useEffect is forbidden in the panel front-end: use an event handler, a derived value, a key reset, a ref callback or useSyncExternalStore.",
        },
      ],
    },
  },
];