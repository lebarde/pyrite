# Pyrite on Android

> **Last reviewed:** 2026-11-12 · **Last updated:** 2026-12-12 · **Change:** minor (the chat and its network permission; the settings one page at a time; the terminal on the phone, its key row not yet seen) · **Target:** Obsidian 1.8.10

Pyrite's Android app is the same window as on a computer, the same Rust, started by Android's own `NativeActivity`, no Gradle. One small Java class over it, `PyriteActivity` ([packaging/android/java](../packaging/android/java)), gives the soft keyboard a text field: without one, a keyboard sends each letter as a key, and a word written at once (gliding over Gboard, a suggestion, dictation) was lost (the owner's decision of 2026-11-26). The field keeps the keyboard's own copy of what it wrote; each change goes to Rust as the editor's keys (Backspace, Delete, the text, Enter), and the copy is forgotten when a touch may move the caret. The owner's idea is in `bugs/Plus tard_Application Android - IOS.md`; iOS comes after Android, on the same code, once a Mac is at hand (Apple builds and signs only with Xcode).

## The owner's decisions (2026-11-12)

| Decision | What was chosen |
|---|---|
| Google's Android SDK and NDK (not free software) | accepted, in a flake of their own, [nix/android/flake.nix](../nix/android/flake.nix): only those who build for Android download them |
| The app's identifier | `fr.garamond.pyrite` (the owner's domain); macOS's bundle took the same |
| `unsafe` | two exceptions: Android finds the app by an exported function, `android_main`, which `#[unsafe(no_mangle)]` makes; and the activity Android hands over is taken as a Java object for the `jni` crate's calls (`java.rs`, the owner's decision of 2026-11-24); the function the Java class calls with the keyboard's text is registered (`java.rs` too, 2026-11-26). The workspace denies `unsafe_code` (it forbade it), and `cargo xtask layers` allows it in those places (`UNSAFE_ALLOWED`) |
| iOS | after Android |

## Build and install

```sh
nix develop path:nix/android --command cargo xtask android            # target/android/pyrite-0.6.0-arm64-v8a.apk
nix develop path:nix/android --command cargo xtask android --install  # and install it on the phone adb sees
```

`path:nix/android` keeps Nix from copying the whole repository into its store. Google's SDK isn't free software, so Nix's cache doesn't hold it: the first time, Nix unpacks the NDK on the machine, in its temporary folder and then in its store, about 6 GB free on the disk that holds `/nix` and `/tmp`.

When that disk is short of room, the SDK can live elsewhere, unpacked from the archives Nix has already downloaded and checked (`/nix/store/*-android-ndk-r30-linux.zip`, `*-build-tools_r35_linux.zip`, `*-platform-35_r02.zip`) into `platforms/android-35`, `build-tools/35.0.0` (the archive's `android-15` folder renamed) and `ndk/`, then built with the lighter shell: `ANDROID_HOME=<that folder> ANDROID_NDK_HOME=<that folder>/ndk/android-ndk-r30 nix develop path:nix/android#check --command cargo xtask android`, with `zip` and a JDK on the `PATH`. On NixOS, Google's programs run through `nix-ld`. Without Nix, set `ANDROID_HOME` (the SDK, with `platforms/android-35` and `build-tools/35.0.0`) and `ANDROID_NDK_HOME`, and have `zip` and a JDK on the `PATH`; `cargo xtask android --help` lists the options. The phone needs the developer options and USB debugging on.

To check that the code builds for Android without downloading the SDK (a few hundred megabytes instead of several gigabytes): `nix develop path:nix/android#check --command cargo xtask android --check`.

What `cargo xtask android` does ([xtask/src/android.rs](../xtask/src/android.rs)): the library for each ABI (`arm64-v8a` for phones and tablets, `x86_64` for the emulator), linked by the NDK's `clang` and stripped; the icon drawn at each density by `pyrite-icon`; `aapt2` puts the manifest ([packaging/android/AndroidManifest.xml](../packaging/android/AndroidManifest.xml)) and the icon together, `javac` then `d8` (its jar, run by `java`) make the Java class `classes.dex`, `zip -0` adds the libraries uncompressed, `zipalign -P 16` aligns them on 16 KiB pages (Android 15), `apksigner` signs (its jar, run by `java`: the `apksigner` script starts with `#!/bin/bash`, which NixOS doesn't have).

**The emulator.** Without a phone, Android's emulator runs Pyrite (`--abi x86_64`) with KVM, without a window of its own (`-no-window`; screenshots with `adb exec-out screencap -p`). It and a system image come from Google like the rest of the SDK (`emulator-linux_x64-*.zip`, `sys-img/android/x86_64-35_r02.zip`, the plain AOSP image without Google's services; their addresses and SHA-1 are in nixpkgs' `androidenv/repo.json`), unpacked into `emulator/` and `system-images/android-35/default/`. The virtual device is two small files written by hand (`avdmanager` belongs to the command-line tools): `<avd>/pyrite.ini` (`path=`, `target=android-35`) and `<avd>/pyrite.avd/config.ini` (`abi.type=x86_64`, `image.sysdir.1=system-images/android-35/default/x86_64/`, `hw.lcd.width=1080`, `hw.lcd.height=2400`, `hw.lcd.density=420`, `hw.gpu.mode=swiftshader_indirect`), found through `ANDROID_AVD_HOME`. On NixOS the emulator wants a few of the system's libraries on `LD_LIBRARY_PATH` (`libpulse`, `libX11`, `libxcb`, `libGL`, `nss`, `libxkbcommon`, `libXext`, `dbus`, `fontconfig`, `freetype`).

**Signing.** By default with Android's debug key, `~/.android/debug.keystore` (made by `keytool` when missing). A phone keeps the key an app was first installed with and refuses an update signed by another, so keep that file. A key for publishing is the owner's: `PYRITE_ANDROID_KEYSTORE` names it, `PYRITE_ANDROID_KEY_ALIAS` its alias, and the password stays in `PYRITE_ANDROID_KEYSTORE_PASS`, which `apksigner` reads from the environment, never from the command line.

## On the phone

- **The icon** is an adaptive one (`packaging/android/res/mipmap-anydpi-v26/ic_launcher.xml`): the crystal, drawn by `pyrite-icon` to fill the circle every launcher shows, over the notes' background colour (`res/values/icon.xml`); its monochrome layer serves themed icons.
- **The vault** is `Pyrite/` in the app's folder of the shared storage, `Android/data/fr.garamond.pyrite/files/Pyrite`, made the first time with a first note. A computer reaches it over USB. Uninstalling the app deletes that folder: copy the notes elsewhere first.
- **What Pyrite remembers** (recent vaults, workspace, snapshots, palette) is in the app's internal folder (`engine::io::set_app_dir`).
- **Saving.** Android may end an app it no longer shows, without warning: leaving Pyrite (another app, the home screen, the screen turned off) saves the open note and the workspace, on top of the autosave 2 s after typing stops.
- **Permissions:** the network's, for the chat's assistant alone (it reaches the model named in Settings › Assistant when a message is sent: a model at home over the Wi-Fi, SoloLM at `http://<the computer>:4000/v1`, or a service), added on 2026-12-12 when the chat came to the phone; and the storage's, for a vault in the device's storage (Documents, a folder another app syncs), as Obsidian: from Android 11 the access to all files (`MANAGE_EXTERNAL_STORAGE`), which the user turns on in Android's setting; before, the storage permission. Pyrite asks for it when the open vault is outside its own folders: a window says why, Allow… opens the setting (`java.rs`, through JNI), and coming back the vault is read again. Nothing else goes out, as on a computer.
- **The window** is the computer's, laid out for a narrow screen (narrower than 600 points: a phone's, or a computer's window made narrow; on a touch screen the shorter side of the window decides, as Obsidian tells a phone from a tablet, so a phone turned sideways keeps it): the note takes the width; the side panels are drawers over it, closed at first, one at a time, the ribbon in the left one; held upright, a drawer takes the whole width (the owner's request); turned sideways, most of it, and touching the note beside it closes it; opening a note from it, or swiping it back, closes it too. A name longer than its row is cut with "…". The window stays clear of the status and navigation bars and shrinks above the keyboard ([themes.xml](../packaging/android/res/values/themes.xml) opts out of Android 15's edge-to-edge drawing; the app takes the room Android leaves it, `AndroidApp::content_rect`, as egui's safe area).
- **The soft keyboard** opens when the note is touched, not when it shows (at launch or when a note is opened); touched again, it comes back after the system's Back hid it (and is left be while it shows: asked again, it would hide and show). Android tells the app the room the keyboard leaves, but winit 0.30 doesn't pass it on (`ContentRectChanged`): a small thread of the app's looks at it ten times a second and asks for a frame when it differs from the one the window was drawn in.
- **The settings** fill the screen, one page at a time, as Obsidian's on a phone: the search field and the sections, each row as tall as a finger needs; a section touched shows alone under a line whose ‹ (or the system's Back) goes back to the list; Back again closes them.
- **The chat** is the right drawer's last view, as on a computer (with Commands beside it): its assistant reaches the server named in Settings › Assistant, a model at home over the Wi-Fi (SoloLM or Ollama at the computer's address; from the emulator, the computer is `10.0.2.2`) or a service. Tried in the emulator on 2026-12-12 with SoloLM's gemma4:12b: the models listed, a question answered, its steps and what it cost shown.
- **The tabs** of a narrow window: the title bar shows the note's title and a button with the number of tabs, as Obsidian on a phone; it lists them, to go to one, close one or open a new one. No pane has a tab bar.
- **Gestures:** a finger dragged on the note scrolls it (it doesn't select); a long touch selects the word under it and opens the note's menu (cut, copy, paste, format…), as a right click does; in the explorer, a long touch opens a file's menu.
- **What a phone can't do** is left out of the menus and the palette: Open in Default App and Show in System Explorer (`desktop::SYSTEM_APPS`, `Session::system_apps`).
- **No keyboard to teach:** on a touch screen, the status bar's shortcut hints, an empty tab's shortcuts and the menus' aren't shown.
- **For a finger,** what is touched is at least 44 points across (`Look::target`; Android asks 48 dp, Apple 44 pt): the toolbar's, the title bar's and the panels' buttons, the explorer's rows. The icons keep their size.
- **The toolbar** (Obsidian's mobile toolbar) is the formatting bar of a narrow window: under the note, over the keyboard, on one row the finger slides sideways, with Undo and Redo first and Indent and Unindent last.
- **The system's Back button**, as in Obsidian on a phone: with the keyboard up, it hides it (Android does); then it closes what is open over the note (a drawer, a menu, the palette, a dialog), as Escape; then it goes back in the tab (`nav.back`); at the first note, it leaves the app (`window.close`, the note saved). The process then ends: Android may start the activity again in the same process, and winit makes only one event loop per process.
- **Diagnostics** go to Android's log, on while the app is young: `adb logcat -s pyrite`. Typed text shows by its length only.

## The terminal

A terminal runs `/system/bin/sh`, Android's shell, in the app's sandbox: the programs it has are the system's, and Pyrite can't reach the rest of the phone through it. On a touch screen, the mobile toolbar's place is taken by a row of special keys (`terminal_keybar`): Esc, Tab, Ctrl and Alt (held for the next key), and the arrows.

What was seen, on 2026-12-12: `cargo xtask android --check` passes (no change was needed for the terminal crate), and `cargo xtask android --abi x86_64` builds the APK. On the emulator (`-no-window`, swiftshader), the APK installs with `adb install -r`, the app starts and its log (`adb logcat`) shows no panic. Opening a terminal from the palette and the key row were **not seen**: the palette could not be reached blind, and no screenshot was read. The soft keyboard's events in a terminal, and the key row on a phone (portrait, Pixel 9 Pro), are still to check.

## Not done yet

In the order they will come:

1. **Tried on a phone:** a Pixel 9 Pro under Android 17 (SDK 37, arm64, 2026-11-14) runs it: the vault made, the interface in the system's language, the window clear of the bars and above the keyboard. Every gesture still to try there, by the owner.
2. **The soft keyboard's text.** `NativeActivity` hands over the keys the keyboard sends one by one: plain letters arrive (tried in the emulator); accents, predictive text and dictation may need Android's text input connection, which `NativeActivity` doesn't have.
3. **The rest of a window for a phone:** the toolbar's buttons chosen in the settings (Obsidian's); a selection's handles, to widen it with a finger; a file handed to another app (Android's intents, through JNI), which Open in Default App and Show in System Explorer would need: a note's text goes through the share sheet (`file.share`, 2026-11-24, M10); a file itself needs a `FileProvider`. Android 16's apps (SDK 36) can't opt out of edge-to-edge any more: the bars' room will then come from `WindowInsets`, through JNI.
4. **A vault anywhere** (Documents, an SD card, a folder shared with a sync app): the access to all files is asked (2026-11-24); a new vault is created there (Documents, found through JNI) or in the app's own folder from Manage vaults… › Create new vault…, as Obsidian's (2026-11-24, #35, M35).
5. **A reproducible build in CI** and the stores (Google Play's account and the release key are the owner's).
6. **iOS**, on a Mac.
