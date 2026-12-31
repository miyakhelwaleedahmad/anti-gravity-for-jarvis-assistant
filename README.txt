JARVIS's brain in Rust, for Windows (interface/brain in main).
This branch only carries the program. The source is in main.

It goes into interface\dist in the JARVIS folder.

jarvis-brain.exe check    what it finds on this PC; starts nothing
jarvis-brain.exe try      starts, waits a moment, stops
jarvis-brain.exe models   whether the keys and models are right; costs nothing

It does not take over by itself. The old brain works until
JARVIS_BRAIN_ENGINE=rust is set in .env.
Built from commit 29055e1 (pull request 174).
