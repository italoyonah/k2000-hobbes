export class HobbesError extends Error {
  constructor(code, message, { exitCode = 1, hint = null, line = null, column = null, details = null } = {}) {
    super(message);
    this.name = "HobbesError";
    this.code = code;
    this.exitCode = exitCode;
    if (hint !== null) this.hint = hint;
    if (line !== null) this.line = line;
    if (column !== null) this.column = column;
    if (details !== null) this.details = details;
  }

  toJSON() {
    const obj = { code: this.code, message: this.message };
    if (this.hint) obj.hint = this.hint;
    if (this.line !== undefined) obj.line = this.line;
    if (this.column !== undefined) obj.column = this.column;
    if (this.details !== undefined) obj.details = this.details;
    return obj;
  }
}

export function usageError(code, message, opts = {}) {
  return new HobbesError(code, message, { ...opts, exitCode: 2 });
}

export function runtimeError(code, message, opts = {}) {
  return new HobbesError(code, message, { ...opts, exitCode: 3 });
}

export function scoreError(code, message, opts = {}) {
  return new HobbesError(code, message, { ...opts, exitCode: 1 });
}

export function normalizeError(err) {
  if (err instanceof HobbesError) return err;
  return new HobbesError("E_INTERNAL", String(err?.message || err), { exitCode: 3 });
}
