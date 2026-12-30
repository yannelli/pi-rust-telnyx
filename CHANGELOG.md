# Changelog

## [0.3.0] - 2026-12-30

First release of the Rust version of [pi-telnyx](https://github.com/yannelli/pi-telnyx), for pi-rust only. It does what pi-telnyx 0.2.1 does and uses the same settings, key, and recent calls.

Changed from pi-telnyx 0.2.1:

- One binary without a TypeScript fallback. `PI_TELNYX_RUNTIME` has no effect.
- Settings that this version does not know stay in `ext/telnyx.json` when it saves.
- A failed read of the last messages no longer costs the recap of a call.
- A call that rings after you stopped pi is hung up when Telnyx answers the dial.
- Quitting pi right after Esc waits for the hangup.
- A finished call shows as "Wrapping up" in the status line and on the first screen.
- The setup dialog of RPC clients hides the API key as you type it.
- Control characters from a transcript do not reach the terminal.
