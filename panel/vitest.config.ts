import { defineConfig } from 'vitest/config';

export default defineConfig({
  test: {
    api: false,
    environment: 'node',
    globals: true,
    include: ['src/reader/**/*.test.ts'],
    passWithNoTests: false,
  },
});
