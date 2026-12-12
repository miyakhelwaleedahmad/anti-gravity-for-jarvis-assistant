# 2026-12-12: Obscura hardening before merging PR #70 (review issues 1, 2 and 7)

> **Approved by the owner** (2026-12-12): fix issues 1, 2 and 7 of the final PR #70 review on a follow-up branch
> from PR #70's head (`b378aa9`), tests first, no limits raised without understanding the memory cost on the
> owner's Windows 10 PC. No protected file changed. Nothing is registered with JARVIS yet (Phase E).

## Issue 1: inherited names passed the unknown-input check

`inputProblem()` used `key in props`, which is also true for names every object inherits. Confirmed with the
stand-in before the fix: `constructor`, `toString` and `__proto__` were accepted and sent to Obscura.
Obscura ignores fields it does not know, and the address check reads only the real `url` field, so no access
was gained, but the rule "unknown fields are refused" was broken.

**Fix:** `Object.hasOwn(props, key)` (and for JARVIS's own limits table). Tests: `constructor`, `toString`,
`hasOwnProperty`, `__proto__` (also next to a valid address) and an ordinary unknown name are all refused, and
nothing reaches Obscura.

## Issue 2: an oversized screenshot could close the connection

The SDK reads at most 10 MiB per message (`STDIO_DEFAULT_MAX_BUFFER_SIZE`). On overflow it clears its buffer,
reports an error and **closes the connection**, which ends Obscura. That counted as a crash (three keep
Obscura off). Obscura v0.2.9 captures the viewport at scale 1 (default 1280 x 720) as an RGBA PNG, and its own
limit is 16 megapixels. JARVIS allowed up to 3,840 x 3,840, whose worst-case PNG is about 79 MB.

**Fix (the limit is not raised):**

- The 10 MiB limit is set explicitly (`maxBufferSize`, `OBSCURA_LIMITS.messageBytes`). Raising it would cost
  memory on the PC: while a message is read it exists as the raw buffer, a string and the parsed object, an
  estimated three times its size.
- Pixel budget: (10 MiB − 64 KiB) × 3 / 16 = **1,953,792 pixels**. At that size even the largest possible PNG
  (4 bytes a pixel, plus a third for base64) fits in one message. Larger sizes are refused before anything is
  sent: 1920 x 1080 is refused, 1600 x 1200 and the default 1280 x 720 are allowed. The 3,840 limit per side
  stays.
- With no size given, the default 1280 x 720 is **sent explicitly**, so a different default in another Obscura
  build cannot make a screenshot larger.
- A reply over 10 MiB anyway (not possible with these limits and Obscura v0.2.9's encoder) is reported as an
  unknown outcome and the next call starts Obscura again; this was already so, and is now tested.

Tests: the limits; 1920 x 1080, 3840 x 3840 and 3840 x 600 refused with nothing sent; the default sent
explicitly; the largest allowed size (1397 x 1397) with the largest possible PNG (10.4 million characters)
arrives whole on the same connection; an 11 MiB reply gives an unknown outcome and the next call works.

## Issue 7: the supervisor sent any tool name

The allow-list lived only in the adapter; `ObscuraSupervisor`'s `call()` sent any name.

**Fix:** the allow-list tables moved to `control/obscura/obscuraAllowlist.ts`, used by both. The supervisor
refuses any name that is not one of the 22 allowed Obscura tools (`ObscuraError` kind `refused`, not an unknown
outcome) before anything is sent, and Obscura keeps running. Tests: all 7 disabled, `web_search`, all 9
deferred, and unknown names (`browser_teleport`, `obscura_count`, empty, `constructor`, `__proto__`) called
directly through the supervisor are refused, nothing reaches the stand-in, and an allowed tool still works.

## Verification (Linux)

| Test | Before the fix | After |
|---|---|---|
| `tests/obscuraToolsTest.ts` | 101 passed, 16 failed | 117 passed, 0 failed |
| `tests/obscuraSupervisorTest.ts` | 41 passed, 24 failed | 43 passed, 0 failed |

Deliberate breaks, each caught: back to `in` (6 failures); no pixel budget (4); default size not sent (2);
message limit raised in the SDK connection setting (1); pixel budget computed too large (7); no supervisor check
(24; the adapter test still passes, as the two checks are independent); supervisor accepting the disabled list
(10).

Full suite: 324 passed, 0 failed, 2 blocked (no pygame here), 9 skipped. Typecheck clean.

## Known limits

- The pixel budget assumes Obscura v0.2.9's capture (scale 1, PNG). A build that captured at a higher scale
  could exceed it; the result would be an honest unknown outcome and a restart, not a wrong result.
- 1920 x 1080 (full HD) is refused; 1600 x 1200 or the default 1280 x 720 are the largest common sizes allowed.
- Issues 3–6 and 8 of the PR #70 review are not part of this change.
