const OMHL_CHILD_ENV_KEYS = [
  "PATH",
  "HOME",
  "XDG_DATA_HOME",
  "LANG",
  "LC_ALL",
  "TMPDIR",
  "OMHL_BIN",
] as const;

export function omhlChildEnv(): NodeJS.ProcessEnv {
  const env: NodeJS.ProcessEnv = {};
  for (const key of OMHL_CHILD_ENV_KEYS) {
    const value = process.env[key];
    if (value !== undefined) {
      env[key] = value;
    }
  }
  return env;
}