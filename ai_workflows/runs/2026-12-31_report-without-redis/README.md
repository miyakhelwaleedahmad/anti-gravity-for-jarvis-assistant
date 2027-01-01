# The Rust brain's report no longer speaks of Redis

**Seen on 2026-12-31, in the check of the Rust brain without Redis:** "check yourself fully" said of the search by meaning "Redis is not
connected; JARVIS uses its in-memory cache instead". The Rust brain has neither Redis nor that cache, and the line hid how the search
really stands.

**Cause:** in `interface/brain/src/house/knows.rs` the search by meaning was always marked as "runs on its substitute". That mark exists only
for Redis in the old brain, and its words are about Redis.

**Change:** nothing in the Rust brain carries that mark any more. The line now says what the old brain says of the same search: ready is
VERIFIED, loading is NOT_VERIFIED, not there is FAILING with the reason. JARVIS finds facts by their words in that case, as before.
Only the words of the report changed. No Redis setting, package or file was touched, and no protected file.

**Checked, on Linux:** a new test starts the whole program and asks for the report
(`the_report_does_not_speak_of_redis` in `interface/brain/tests/outside.rs`). It failed before the change with the wrong line, and passes
after it. All tests of the brain program and of the health part pass; `cargo fmt` and `cargo clippy` are clean.

**Open:** a look at the report on the owner's PC.
