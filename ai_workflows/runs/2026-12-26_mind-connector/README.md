# 2026-12-26: The connector to the self-aware layer

> No protected file changed. Phase 2, part 1 of `docs/implementation/JARVIS_SELF_AWARE_PLAN.md`.
> Started while the owner was away ("do the work from my side", 2026-12-26).

## 03 Change

`system/mindFeed.ts` (new), served by the Control Center (`system/controlCenter.ts`):

- `GET /api/mind/facts`: the state of the wake word, hearing, voice and language model, and for each tool how often it
  worked, failed and was checked. The question can stay open up to 10 s and is answered when something changes.
- `POST /api/mind/picture`: what the layer concludes, one fixed word for each part and tool. It is forgotten after 90 s
  when it is not renewed. Nothing reads it yet: that is part 3.

Limits, all enforced in JARVIS:

- The layer has its own key (`data/security/mind_key`, made at the first start). It opens these two addresses only. The
  owner's login does not open them, and a web page cannot use them.
- Only tool names, fixed words, numbers and times go either way. No request, argument, reply, path or error text.
- A picture with an unknown tool, part or word is refused as a whole.
- It loads only when the layer asks. Without the layer nothing changes.

## 05 Verification

| Check | Result |
|---|---|
| `tests/mindFeedTest.ts` (new) | passes on Linux, with stand-ins and with the real JARVIS objects |
| `controlCenterTest`, `interfaceFeedTest`, `interfaceViewsTest`, `interfaceWindowTest` | pass on Linux |
| Type check | clean |
| The Rust program | **not built yet** (part 2) |
| The owner's PC | **not run yet**; nothing to see before part 2 |

## Known limits

- Counting starts at the layer's first question, and starts again when JARVIS restarts.
- The Control Center must be on (`JARVIS_CONTROL_CENTER=1`), as for the window.
