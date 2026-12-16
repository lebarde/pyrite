# Pyrite on iOS and iPadOS

> **Last reviewed:** 2026-12-16 · **Last updated:** 2026-12-16 · **Change:** a known gap added for the keyboard's capitals (winit's iOS view sets no autocapitalization, not checked on a device), after the unsigned `.ipa` for a device built by `cargo xtask ios --device` · **Target:** Obsidian 1.15.1

Pyrite's iPhone and iPad app is the same window as on a computer and on Android: the same Rust, `pyrite-ui` over `pyrite-engine`, started by winit inside UIKit. No Swift, no Xcode project: `cargo xtask ios` builds the program and puts the `.app` bundle together, as `cargo xtask android` does the APK. Apple builds only on a Mac, so the app is built and tried by GitHub's macOS machines ([ios.yml](../.github/workflows/ios.yml)), in the iOS simulator.

## The owner's decisions (2026-12-15)

| Decision | What was chosen |
|---|---|
| Where it is checked | GitHub's macOS CI, in the simulator: each push to the branch `ios` builds the app, starts it in an iPhone and an iPad simulator, and keeps screenshots and the log |
| Distribution | no paid Apple account for now (2026-12-16): each release holds the unsigned `pyrite-X.Y.Z-ios.ipa`, which people sign and install themselves with a free Apple ID (below); the Apple Developer account (99 $ a year), TestFlight and the App Store are decided afterwards |
| Identifier | `fr.garamond.pyrite`, as on Android and macOS |
| Devices | iPhone (portrait first, as Android) and iPad (the computer's layout, with touch) |

## Installing on your own iPhone or iPad

Pyrite is not signed by an Apple developer account, so it is not on TestFlight or the App Store. A tinkerer can still install it: the release's `.ipa` is signed with the tinkerer's own free Apple ID by a sideloading tool, on their own phone. This is unofficial and at your own risk: Apple does not check the app, and the tools re-sign it on your computer or phone.

1. **Get the `.ipa`.** From the [release's page](https://github.com/lebarde/pyrite/releases), the file `pyrite-X.Y.Z-ios.ipa`. Or, for a build not yet released, from the artifacts of an iOS or Release run in GitHub's Actions (`ios-device-ipa`, kept 30 days).
2. **Pick a tool.** [Sideloadly](https://sideloadly.io) (Windows or macOS, over USB): it signs and installs in one step. [AltStore](https://altstore.io) (AltServer on a computer, then the AltStore app on the phone, refreshing over Wi-Fi). [SideStore](https://sidestore.io) (on the phone itself, after a first setup with a computer).
3. **Sign and install.** Sign in with your free Apple ID in the tool, choose the `.ipa`, and let it install Pyrite on the phone. Your phone must run iOS 16 or iPadOS 16 or later (`MinimumOSVersion` 16.0).
4. **Turn on Developer Mode** (iOS 16 and later): Settings › Privacy & Security › Developer Mode, then restart. Then, if the phone asks, trust your Apple ID's developer app in Settings › General › VPN & Device Management.
5. **Open Pyrite.** Its vault is in the app's own folder, shown in Files under « On My iPhone › Pyrite ».

The limits of a free Apple ID:

- **The signature lasts 7 days.** After that Pyrite won't open until the tool signs it again (AltStore and SideStore refresh it over the network; with Sideloadly, sign it again from the computer).
- **Three sideloaded apps at a time** per free Apple ID.
- **Deleting Pyrite deletes its vault** on the phone. Export your notes first (the vault is in Files, « On My iPhone › Pyrite »), or keep a copy on your computer.
- Each new release is a new `.ipa`: install it over the old one with the same tool; the vault stays.

## Scope of the first version

In: everything the Android app does that iOS allows. The vault in the app's own Documents folder, visible in Apple's Files app (« On My iPhone › Pyrite »), made with a first note at the first start; the window laid out for a narrow screen on an iPhone (drawers, the mobile toolbar, settings one page at a time, the tabs button) and as on a computer on an iPad; the soft keyboard on a touch of the note; touch gestures; the system's safe area (the notch, the Dynamic Island, the home indicator); saving when the app leaves the screen; the chat's assistant over the network (a model at home included); sharing a note's text through the share sheet.

Out, by iOS's rules or for later: the terminal (iOS forbids starting programs: `terminal.open` is off there, as `SYSTEM_APPS`'s commands are); a vault elsewhere than the app's folder (a folder picked in Files, iCloud Drive: security-scoped bookmarks, later); signing for a device, TestFlight, the App Store; the PDF view's text selection feel and the Apple Pencil (later).

## Architecture

```
apps/pyrite-ios/            the app: a binary for iOS, nothing on other systems
  src/main.rs               start: logging (`log` to standard error and `pyrite.log`), the app's folders, eframe::run_native;
                            the program is the binary `pyrite-ios`, copied as `pyrite` into the bundle
  src/ios.rs                the window's wrapper: eframe::App over pyrite_ui::App (as android.rs),
                            the keyboard, the safe area, save on suspend
packaging/ios/Info.plist    the bundle's description ({{VERSION}}, {{BUNDLE_ID}} filled in)
xtask/src/ios.rs            `cargo xtask ios [--sim] [--device] [--release] [--out DIR]`: build, icons, bundle; `--device` also packs the unsigned `.ipa`
.github/workflows/ios.yml   macOS: build for the simulator, run, screenshots, log, tests; and the device `.ipa` as an artifact
.github/workflows/release.yml  the `.ipa` of each release, on macOS, attached to the release
```

- **Rendering:** eframe's `wgpu` backend (Metal). The `glow` backend Pyrite uses elsewhere needs OpenGL through glutin, which has no iOS. Nothing in `pyrite-ui` draws with OpenGL itself.
- **Starting:** winit's iOS event loop runs `UIApplicationMain` and never returns; eframe::run_native is called from `main`. `Info.plist` names no storyboard.
- **Folders:** the vault in `<app>/Documents/Pyrite` (`UIFileSharingEnabled` and `LSSupportsOpeningDocumentsInPlace` make Documents show in Files); what Pyrite remembers in `<app>/Library/Application Support/Pyrite` (`engine::io::set_app_dir`), as Android's internal folder.
- **The soft keyboard:** winit 0.30's iOS view takes text when the window allows IME (`set_ime_allowed` calls `becomeFirstResponder`); egui's IME request drives it, as on Android (a touch of the note asks for it; [android.md](android.md) § The soft keyboard says when). Typed text is UIKit's `insertText:`: `keyboard.rs` replaces winit's method once, so that a Return (UIKit's "\n", which winit made a character that egui drops) is counted and reaches the window as an Enter key (`raw_input_hook`); the other text goes to winit as before, and Backspace (`deleteBackward`) as a key. winit 0.30 doesn't tell the window the keyboard's height, and the window keeps its size: `keyboard.rs` follows UIKit's `UIKeyboardWillShow`/`WillHide` notifications (the one objc2 observer, allowed in `xtask layers`), and the content's bottom takes the keyboard's height (`raw_input_hook`), so the mobile toolbar sits above it.
- **Safe area:** the window's content stays inside UIKit's safe area (egui's safe-area insets from winit's `safe_area`), so nothing is under the notch or the home indicator.
- **Typing check:** with `PYRITE_IOS_SELFTEST=1` (`SIMCTL_CHILD_PYRITE_IOS_SELFTEST=1` in the simulator), the app runs its own commands 45 s after its launch and gives the view the text a keyboard gives (`insertText:`, Return included, and `deleteBackward`): focus on the note, the text, Return, a letter and Backspace, the save; it logs `selftest ok` or `selftest failed: …`, and the CI reads the note's file ([selftest.rs](../apps/pyrite-ios/src/selftest.rs)). Then it types "Saved on leaving" without saving and logs `selftest ready to leave`: the CI sends the app to the background (Settings comes to the front), checks the note holds that text and that the app had unsaved text when it left, then brings Pyrite back, where `file.share` has shown the share sheet (`share.rs`, UIKit's `UIActivityViewController`, on the window's root view controller; on an iPad a popover from the window's view).
- **Saving:** winit sends `Suspended` on `applicationWillResignActive` and eframe then calls its `save` hook, which saves the open note (`save_on_exit`), as on Android (`persistence` feature, a `persistence_path` in Application Support); the 2 s autosave goes on.
- **Sharing:** `file.share` (`SHARE_SHEET` is on for iOS) hands the note's text to the share sheet, as Android's intent does; `share.rs` presents it.
- **Back:** iOS has no Back button, and Pyrite's Back is the browser's back key (`egui::Key::BrowserBack`, which Android's button sends). A swipe from the left edge is not added as Back: a finger swiped right over the note already pulls the left drawer out (`swipe.rs`), and swiped left it pushes the open drawer away. Menus close by a tap outside them, as on a computer; Back stays Android's.
- **The engine's switches:** `SOFT_KEYBOARD`, `SYSTEM_APPS` and the system trash already know `target_os = "ios"`; `desktop::TERMINAL` (false on iOS) takes `terminal.open` and `terminal.openHere` out of the menus and the palette, and refuses them.
- **Network:** `NSAppTransportSecurity › NSAllowsLocalNetworking` (a model at home over plain HTTP) and `NSLocalNetworkUsageDescription` (iOS asks the user once).

## Mockups

iPhone, portrait (as Android's phone layout):

```
┌───────────────────────────┐
│  9:41          ▂▄▆ 100%   │  status bar, notch: outside the safe area
│ ☰   Spring Concert   [3]  │  title bar: drawer, the note's title, the tabs button
│───────────────────────────│
│ # Spring Concert          │
│ type: project             │
│ Saturday 17 April, 8 pm…  │  the note, full width
│ - [ ] Rehearsal rooms     │
│                           │
│───────────────────────────│
│ ↶ ↷  B  I  •  ☐  ⇥  ⇤  … │  the mobile toolbar, over the keyboard
│ ┌───────────────────────┐ │
│ │  q w e r t y u i o p  │ │  the system's keyboard
│ └───────────────────────┘ │
│            ───            │  home indicator: outside the safe area
└───────────────────────────┘
```

iPad, landscape (the computer's layout, touch targets of 44 points):

```
┌────────────────────────────────────────────────────────────────────┐
│ ▤ │ Files        │ Spring Concert ×  Equal temperament ×  +  │ ⋮  │
│ ⌕ │ ▾ Composers  │──────────────────────────────────────────│ ⌂  │
│ # │   Bach       │ # Spring Concert                         │ Out│
│ ☆ │   Ravel      │ type: project · status: in progress      │ line│
│ ⎔ │ ▾ Projects   │ ┌──────── Gantt ───────────────┐         │    │
│   │   Spring…    │ │ ███ Program   ▓▓ Rehearsals  │         │    │
│   │              │ └──────────────────────────────┘         │    │
│ ⚙ │ Second Brain │ 245 words · Live Preview                 │    │
└────────────────────────────────────────────────────────────────────┘
```

## Plan

Each step is done by a subagent, checked by the CI's simulator run, then the next one starts. The branch `ios` holds the work until it is green; it then goes into `main`.

1. **I1 — the skeleton:** `apps/pyrite-ios` (empty off iOS), `xtask ios` (build for `aarch64-apple-ios-sim` and `aarch64-apple-ios`, bundle with Info.plist and the icons drawn by `pyrite-icon`), `ios.yml` (build, boot an iPhone simulator, install, launch, screenshot, log). Success: a screenshot of Pyrite's window in the simulator.
2. **I2 — the app's places:** the vault in Documents made at the first start with its first note, the app's folder, Files' access, the safe area, `touch_screen()`, the narrow layout on an iPhone and the wide one on an iPad (an iPad simulator in the CI too).
3. **I3 — typing:** the soft keyboard on a touch of the note, text in, Backspace, Return, the mobile toolbar over the keyboard; the CI types through the simulator (`xcrun simctl` + a test mode that runs Pyrite's own commands through its control channel) and checks the note's file.
4. **I4 — the rest of the phone:** saving on suspend, Back has no button on iOS (a swipe from the left edge goes back, as UIKit's), the terminal off, the share sheet for `file.share`, the network permission texts.
5. **I5 — wrap-up:** README's platforms table, this page's state, CHANGELOG, the CI's screenshots kept as artifacts.

## State

The plan's steps I1 to I5 are done, checked in the iPhone simulator by GitHub's CI (run 49694571038 is green on both the iPhone and the iPad). Each release (and each run of the iOS workflow) also builds the unsigned `pyrite-X.Y.Z-ios.ipa` for a device, for sideloading. What works in the simulators: the app starts and keeps its vault in Documents (made with its first note), Files shows it; the narrow layout on an iPhone and the wide one on an iPad; the soft keyboard comes up on a touch of the note, with Return, Backspace and the mobile toolbar over it; the self-test types into the note and the CI reads the file; saving when the app leaves the screen; `file.share` shows the share sheet, the window resigning the keyboard and the note giving up its keyboard request first (the keyboard goes on the iPad); the terminal is off; the network permission texts are in Info.plist. The screenshots of each run are kept as artifacts for 30 days.

Known gaps:

- No Back gesture, by design: a swipe right over the note already opens the left drawer, so Back stays Android's (`BrowserBack`).
- No signing for a device by the developer, TestFlight or App Store: no paid Apple account for now. The `.ipa` is unsigned: a sideloading tool signs it with a free Apple ID (« Installing on your own iPhone or iPad »).
- The `.ipa` has not been installed on a device yet: its check is the CI's (the archive's contents, the description, the executable's mode).
- The vault lives only in the app's Documents folder: a vault elsewhere (a folder in Files, iCloud Drive) needs security-scoped bookmarks, later.
- A floating iPad keyboard counts its full height, so the content stays higher than it needs to.
- A paste that mixes text and line breaks may reach the note in another order than typed (the text goes to winit's method and the Returns are counted, so the order inside one paste is not kept).
- On the iPhone simulator the soft keyboard stays up under the share sheet, although the window resigned it (the log says no view is still first responder); on the iPad it goes. To look at on a device.
- The keyboard's capitals (not checked on a device): winit 0.30.13's view implements only UIKeyInput and an empty UITextInputTraits, so the keyboard can't read the text before the caret (as Android's does, B1) and may capitalize mid-sentence; (a) set the view's autocapitalizationType to none, the user taps Shift for capitals, or (b) leave it as is.
- The iPad run has been green once (run 49685239241), but it got no macOS runner in earlier attempts.
