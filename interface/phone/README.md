# The page on the owner's phone

All logic is Rust (`src/`). The browser runs it as WebAssembly. `page/` holds the frame: HTML, CSS and four pictures.
`built/` is written by the tool `wasm-bindgen` and never by hand. The door of the brain (`../door/src/phone.rs`) carries `page/` and `built/`.

After a change in `src/` or `Cargo.toml`, in the folder `interface` (the same in CMD, PowerShell and Linux; `dist` is the folder where Cargo builds):

```
cargo build --locked --profile page -p jarvis-phone --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --remove-name-section --out-dir phone/built dist/wasm32-unknown-unknown/page/jarvis_phone.wasm
cargo test --locked -p jarvis-phone --test built
```

The last one fails and shows the new number for `built/made_from.txt`. Needed once: `rustup target add wasm32-unknown-unknown`, and
`wasm-bindgen` 0.2.131, the same number as in `Cargo.toml`.
