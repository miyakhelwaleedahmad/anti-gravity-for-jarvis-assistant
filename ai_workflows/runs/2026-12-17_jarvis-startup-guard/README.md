# 2026-12-17: JARVIS does not start a second copy of itself

> **Approved by the owner** (2026-12-17) as a separate change from the dev tool's (`2026-12-17_dev-tool-safety/`),
> after a review finding: a server script that reaches `jarvis.ts` indirectly bypassed the dev tool's check. The owner
> authorized a narrow startup guard in the protected `jarvis.ts`, with these requirements:
> - only `start_server` children receive the marker;
> - a manual start is unaffected;
> - `run` and normal test runs do not get the marker;
> - the guard runs before any side-effecting start-up;
> - regression tests prove that indirect starts are refused;
> - the change stays outside the dev-tool change;
> - module initialization order is verified, not assumed.

## Why

The dev tool refuses server scripts that name `jarvis.ts`, directly or through other scripts. A program that imports
`jarvis.ts` from its own code (`"dev": "node start.js"`) cannot be seen in `package.json`. Measured before this change,
with a server program that imports `jarvis.ts`, started through the dev tool:
- `control/actionAuditLog.ts` called `fs.mkdirSync` while it was being imported, before `jarvis.ts`'s own code ran;
- so a check in the body of `jarvis.ts` would have come too late.

## Change

- `system/startupGuard.ts` (new; not protected):
  - when `JARVIS_DEV_SERVER_ID` is set (not empty), it writes one line to stderr and exits with code 78;
  - it imports nothing;
  - the variable's value is never printed.
- `jarvis.ts` (protected, owner-authorized): one comment line and `import './system/startupGuard.js';`, as the first
  import, before `dotenv/config`. Nothing else.

**Why first works:** ES modules are evaluated in the order of their imports, each one's own imports first. A first import
that imports nothing therefore runs before every other module of JARVIS, including `dotenv/config`, so an entry in
`.env` cannot block a manual start.

The marker comes from the dev-tool change: `tools/devTools.ts` sets it for `start_server` children only, with a new
random value for each start.

## Tests

`tests/startupGuardTest.ts` (written first; 29 checks):
- the import's position, and that the guard imports nothing;
- refused or not, by value;
- order, with the real guard: a module imported after it never runs with the marker, and runs without it; a `.env`
  holding the variable does not block a start;
- the real `jarvis.ts` with the marker: exit 78 in under a second, nothing printed but the refusal, and no file write,
  folder, socket, connection or process from JARVIS's code;
- through the dev tool: a program that imports `jarvis.ts`, an alias of it, and a `predev` script that runs it all stop
  at the guard, while a harmless server of the same shape starts.

The side effects are recorded by a tracer preloaded with `--import`, which stops the process before the first one, so a
regression in this test never boots a real JARVIS. The tracer is checked first: a write by code outside `node_modules`
is seen and blocked.

Deliberate breaks, each in a scratch copy: 8, all caught:
- the import removed;
- the import placed after dotenv;
- the check placed in `jarvis.ts`'s body: 11 checks fail, because modules imported before it create folders;
- the guard importing a module;
- an empty value refused;
- the value printed;
- exit code 1;
- another variable name.

## Limits

- A manual start without the marker was not run here: booting JARVIS needs the owner's PC. The guard is a no-op without
  the marker (tested); the owner's next normal start confirms it.
- A program that clears its environment before importing `jarvis.ts` is not stopped. This is not a security boundary.
- `scripts/superviseJarvis.ts`, if started by a dev-tool server, would restart the refused `jarvis.ts` up to its crash
  limit (5) before giving up. Not changed here.
- Windows: not run before this push; the pull request's Windows CI is the first Windows run.

## Status

IMPLEMENTED, LINUX-VERIFIED. Windows CI and the owner's PC: not yet.
