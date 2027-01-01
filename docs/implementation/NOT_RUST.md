# What in JARVIS is not Rust, and why

**The owner's rule (2026-12-31): JARVIS is Rust first.** All logic is Rust. Where a browser makes 100 % Rust impossible, the smallest other part is
used. JavaScript only loads the Rust and does what a browser offers in no other way; it holds no logic of JARVIS and no server. Python is not
needed to run JARVIS in the end. No package is added without a need, and working Rust parts are not written anew.

This page lists every part that is not Rust, for the JARVIS with the Rust brain. A new one is written down here first: `interface/base/tests/not_rust.rs`
fails when a file under `interface/` is missing here. Sizes are from 2026-12-31.

## 1. Must go: Python

| Part | Purpose | Size | Needed? |
|---|---|---|---|
| `voice/wakeWords.py` | The microphone, "Jarvis", the sentence after it | 908 lines | **Today yes.** Goes with V2 and V3 |
| `voice/stt.py` | One listening, written down by Google or Whisper | 807 lines | **Today yes.** Goes with V2 and V3 |
| `voice/tts.py` | JARVIS's voice (Edge) | 865 lines | **No longer.** `JARVIS_TTS_WINDOWS=on` speaks from Rust; the owner has not tried it |
| `vision/screen_capture.py` | A program for the screen that nothing switches on | 198 lines | No. Starts only with `JARVIS_VISION=on` |

`memory/vectorMemory.py` and `memory/miniLm.py` belong to the old brain only. The Rust brain searches the memory by itself.

**The way out of Python**, each step beside the old way and off until the owner has tried it:

| Step | What | State |
|---|---|---|
| V1 | Speaking: Windows' own voice, or a paid online voice; both are in Rust | built; the owner tries and chooses |
| V2 | The microphone in Rust, with Windows' own part for calls, which takes JARVIS's voice out of the sound. No new package. "Jarvis, stop" needs the same part | not begun |
| V3 | "Jarvis" and the words, from that sound. To be measured on the owner's PC: Windows' own recogniser (free, offline), Whisper run by `tract`, which the camera uses already (free, offline, perhaps too slow here), or an online model with the owner's key (costs) | not begun; the owner chooses after the measurement |
| V4 | The three files, `.venv` and `requirements.txt` are not needed any more | after V3 and the owner's yes |

## 2. Needed: JavaScript, HTML and CSS

| Part | Purpose | Size | Why not Rust |
|---|---|---|---|
| `interface/hands/src/browser/page/`: `changes.js`, `element.js`, `file_names.js`, `focus.js`, `helpers.js`, `page_state.js`, `page_structure.js`, `page_text.js`, `resolve.js`, `scroll.js`, `select.js`, `selected.js`, `tab_health.js`, `value_is.js`, `video_pause.js`, `video_play.js`, `video_state.js`, `visibility.js`, `watch.js`, `youtube_results.js` | Look at a page in the owner's Chrome and act on it. What to do is decided in Rust | 20 files, 323 lines, 17 KB | A page of another site can be read and used from inside only with JavaScript |
| The phone page, its frame: `interface/phone/page/index.html`, `phone.css` | What the Rust draws into, and how it looks | 4.8 KB and 15.9 KB (four looks) | A browser begins with HTML |
| The phone page, its loader: `interface/phone/built/jarvis_phone.js` | Loads the WebAssembly and hands on the browser's functions. **Written by the tool `wasm-bindgen`, never by hand**, and nothing of JARVIS is decided in it | 889 lines, 37 KB | A browser cannot start WebAssembly by itself |
| The phone page, its program: `interface/phone/built/jarvis_phone_bg.wasm`, and `made_from.txt` | Our Rust from `interface/phone/src`, compiled. A test compares the number in `made_from.txt` with the source, so that it is never older | 279 KB, about 109 KB compressed | It is Rust; it is carried here so that nobody needs the tool to build JARVIS |

## 3. Not needed: to be removed

| Part | Purpose | Size | What stands in the way |
|---|---|---|---|
| `system/controlCenter/` (`index.html`, `app.js`, `app.css`) | The old control page in the browser. The window in Rust has replaced it | 5 KB | The owner decided on 2026-12-27 that it goes. Its button for full control is not in the window: the owner decides about that first |
| The old brain (TypeScript, Node.js) | JARVIS until the owner changes over | about 78,000 lines without tests | Phases 9 and 10, and the owner's yes. The checks of self-repair still start its tests with `npx` |

## 4. Data, not programs

| Part | Purpose | Size | Licence |
|---|---|---|---|
| `interface/camera/model/yolox_nano.onnx` | Finds things | 3.7 MB | Apache 2.0 (`LICENSE`) |
| `interface/camera/model/yunet.onnx` | Finds a face | 0.2 MB | MIT (`YUNET-LICENSE`) |
| `interface/camera/model/sface.onnx` | Compares faces | 38.7 MB | Apache 2.0 (`SFACE-LICENSE`) |
| `interface/fonts/`: `Michroma-Regular.ttf`, `SairaSemiCondensed-Regular.ttf`, `SairaSemiCondensed-SemiBold.ttf` | The letters of the window and of the phone page | 0.3 MB | OFL 1.1 (`Michroma-OFL.txt`, `SairaSemiCondensed-OFL.txt`) |
| `interface/phone/page/icon.png` | JARVIS's sign on the phone's home screen | 8 KB | ours |
| `interface/phone/page/orb-ready.webp`, `orb-thinking.webp`, `orb-yes.webp` | The orb on the phone: three pictures of the window's own orb (`examples/orb_picture`) | 44 KB | ours |
| `interface/tools/tools.json` | The names and descriptions of the tools, for the model | 93 KB | ours |
| `interface/core/src/request/system_prompt.txt` | What the model is told about JARVIS | 3 KB | ours |
| `interface/memory/src/meaning/letters.txt` | A table of letters | 29 KB | made from Unicode's data |
| `interface/hands/src/obscura/allowed.json` | What JARVIS may ask of Obscura | 4 KB | ours |

## 5. Programs of others that JARVIS starts

| Program | Purpose | Needed? |
|---|---|---|
| Google Chrome or Edge | The owner's pages | For the browser tools only |
| Obscura (76 MB, Rust, with Google's V8 inside, which is C++; Apache 2.0) | JARVIS's own browser for research | No. Without it research uses the plain way |
| Git, PowerShell, `cmd` | Orders of the owner about code and Windows | For those orders only |
| Tailscale (Go) | The private way to the phone | For the phone only |

Of the 335 Rust packages from outside, `ring` brings parts in C and assembler, for safe connections. Without it nothing safe could be sent.

## 6. Before JARVIS could be sold

This is a list of findings, not a lawyer's advice.

| What | Why it matters |
|---|---|
| **Hearing through Google** (`recognize_google` in both hearing programs) | It uses a key that is built into the Python package "for testing and personal purposes only" and may stop at any time. **It must not be in a product.** V3 replaces it |
| **The Edge voice** | An unofficial way into Microsoft's service; there is no permission for commercial use to be found. V1 replaces it |
| **Tailscale** | Its free plan is for private use only. A customer needs an own account, and a company a paid plan; whether it may be part of a product must be asked there |
| **The name JARVIS and the look of the film** | The name and the look are known from Marvel's films. A lawyer should look at both before anything is sold |
| **Knowing faces** | The file may be used freely, but where its training pictures come from was not checked; and faces are specially protected data in many countries |
| **Notices** | The Rust packages' licences all allow selling (looked at by their own statements), but most want to be named. A file with these notices does not exist yet |
| **A licence of JARVIS itself** | There is none in the repository, and the repository is public. The owner decides |
| **Installing** | Today it comes by `git` and CMD, unsigned. A customer needs an installer, a signature and updates |
| **Keys** | Each customer needs own keys. None may ever be part of the program |

Sources, 2026-12-31, read in search results: [the key in SpeechRecognition](https://pypi.org/project/SpeechRecognition/1.2.4),
[Edge's voices](https://learn.microsoft.com/en-us/answers/questions/2088770/are-opensource-edge-tts-free-for-commercial-use) (answers in a forum, not
Microsoft's word), [Tailscale's plans](https://tailscale.com/pricing), [Obscura](https://github.com/h4ckf0r0day/obscura/wiki). The licences of the
packages were read with `cargo metadata`.
