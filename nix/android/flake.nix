# Android: a shell to build Pyrite's APK, nothing more (no package: the APK is made by
# `cargo xtask android`, which also works without Nix). Kept apart from the root flake so that
# only those who build for Android download the SDK. Use it as `path:nix/android`, which doesn't
# copy the whole repository into the store:
#
#     nix develop path:nix/android --command cargo xtask android
#
# Google's Android SDK isn't free software: this shell accepts its licence (the owner's
# decision, 2026-11-12). No Gradle, no Kotlin: Pyrite starts from Android's NativeActivity, so
# the APK is the manifest, an icon and the library, put together by the SDK's own tools.
{
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
  inputs.rust-overlay.url = "github:oxalica/rust-overlay";
  inputs.rust-overlay.inputs.nixpkgs.follows = "nixpkgs";

  outputs = { self, nixpkgs, rust-overlay }:
    let
      systems = [ "x86_64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f (import nixpkgs {
        inherit system;
        overlays = [ rust-overlay.overlays.default ];
        config = { allowUnfree = true; android_sdk.accept_license = true; };
      }));
    in {
      devShells = forAll (pkgs:
        let
          # Keep in step with xtask/src/android.rs (PLATFORM, BUILD_TOOLS).
          android = pkgs.androidenv.composeAndroidPackages {
            platformVersions = [ "35" ];
            buildToolsVersions = [ "35.0.0" ];
            includeNDK = true;
            includeEmulator = false;
            includeSystemImages = false;
          };
          sdk = "${android.androidsdk}/libexec/android-sdk";
          rust = pkgs.rust-bin.stable.latest.default.override {
            targets = [ "aarch64-linux-android" "x86_64-linux-android" "wasm32-unknown-unknown" ];
          };
        in {
          # Rust and its Android targets only, without the SDK (a few hundred megabytes instead
          # of several gigabytes): enough for `cargo xtask android --check`.
          check = pkgs.mkShell { nativeBuildInputs = [ rust pkgs.pkg-config ]; };
          default = pkgs.mkShell {
            nativeBuildInputs = [ rust android.androidsdk pkgs.jdk17_headless pkgs.zip pkgs.pkg-config ];
            ANDROID_HOME = sdk;
            ANDROID_SDK_ROOT = sdk;
            ANDROID_NDK_HOME = "${sdk}/ndk-bundle";
          };
        });
    };
}
