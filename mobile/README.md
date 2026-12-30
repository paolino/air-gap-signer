# ckeri on Android and iOS

A minimal phone app. A [Capacitor](https://capacitorjs.com) shell runs part of
[ckeri](https://github.com/lambdasistemi/cardano-keri) as WebAssembly in the
system web view and reaches the air-gap signer over Bluetooth.

It does two things:

- reads a KERI event log with ckeri's own parser and lists its events. As in
  that parser, signatures are not verified;
- pairs with the signer and reads its payment public key.

It builds no transaction and sends nothing to the signer.

| Path | Content |
| --- | --- |
| `core/` | Haskell: `keri-event-log` from cardano-keri, exported as a WASI module |
| `src/core.ts` | loads the module and calls it |
| `src/signer.ts` | the signer's Bluetooth service |
| `android/`, `ios/` | the native projects |
| `scripts/smoke-*.sh` | start the app on a device and wait for the core's result |

## Build

Needs Nix for the core and Node 24 for the rest. From this directory:

```sh
nix shell path:. -c scripts/build-core.sh
npm ci
npm test
npm run sync
```

`npm run sync` builds the web bundle and copies it into both native projects.

Android needs JDK 21 and the Android SDK:

```sh
(cd android && ./gradlew assembleDebug)
scripts/smoke-android.sh
```

iOS needs macOS and Xcode:

```sh
scripts/smoke-ios.sh
```

To run on an iPhone, open `ios/App/App.xcodeproj` and choose a signing team.

The app reads `public/sample.cesr` when it starts and logs `ckeri-smoke ok` and
the number of events; the smoke tests wait for that line. CI runs them on an
Android emulator and an iOS simulator. Neither has a signer to pair with, so
Bluetooth is tested by hand on a phone.

`public/sample.cesr` is `docs/assets/preprod-rotation-2026-12-05.cesr` of
cardano-keri.

## Adding more of ckeri

Export another function in `core/Main.hs` and name it in `ckeri-core.cabal`.
Code that needs the Cardano ledger also needs the forks and C libraries that
[cardano-ledger-wasm](https://github.com/lambdasistemi/cardano-ledger-wasm)
pins for WebAssembly.
