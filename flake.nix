# Nix / NixOS: `nix build` makes a Pyrite that finds its windowing libraries (they are opened at
# run time, so the binary needs them in its rpath), `nix develop` a shell to hack on it.
# Installed (`nix profile install`, `environment.systemPackages`), it is in the applications
# menu with its icon; `result/bin/pyrite --install-desktop` does it for one build. The package
# also holds `pyrite-cli` and both programs' Bash completion. Its version is Cargo.toml's.
#
# crane builds the dependencies in a derivation of their own, kept while `Cargo.lock` doesn't
# change: a `nix build` then compiles only Pyrite's crates. The source is the files the build
# reads, so editing docs or bugs builds nothing.
{
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
  inputs.crane.url = "github:ipetkov/crane";

  outputs = { self, nixpkgs, crane }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (s: f nixpkgs.legacyPackages.${s});
      runtime = pkgs: with pkgs; [
        wayland libxkbcommon vulkan-loader libGL
        libx11 libxcursor libxi libxrandr
      ];
    in {
      packages = forAll (pkgs: {
        default =
          let
            craneLib = crane.mkLib pkgs;
            fs = pkgs.lib.fileset;
            common = {
              pname = "pyrite";
              version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;
              src = fs.toSource {
                root = ./.;
                fileset = fs.unions [
                  ./Cargo.toml ./Cargo.lock ./CHANGELOG.md ./.cargo ./crates ./apps ./xtask ./assets ./packaging
                ];
              };
              strictDeps = true;
              # The build's identifier (crates/build): the source copied here has no `.git`.
              # Git's 10 digits, as there; `-dirty` when built from changed files.
              PYRITE_BUILD =
                if self ? rev then builtins.substring 0 10 self.rev
                else if self ? dirtyRev then "${builtins.substring 0 10 self.dirtyRev}-dirty"
                else "";
              cargoExtraArgs = "-p pyrite -p pyrite-cli";
              doCheck = false;
              nativeBuildInputs = [ pkgs.pkg-config pkgs.installShellFiles ];
              buildInputs = [ pkgs.alsa-lib ];
            };
          in
          craneLib.buildPackage (common // {
            cargoArtifacts = craneLib.buildDepsOnly common;
            postInstall = ''
              installShellCompletion --cmd pyrite --bash <($out/bin/pyrite --completions bash)
              installShellCompletion --cmd pyrite-cli --bash <($out/bin/pyrite-cli --completions bash)
              install -Dm644 packaging/linux/pyrite.desktop $out/share/applications/pyrite.desktop
              install -Dm644 assets/pyrite.svg $out/share/icons/hicolor/scalable/apps/pyrite.svg
            '';
            postFixup = ''
              patchelf --add-rpath ${pkgs.lib.makeLibraryPath (runtime pkgs)} $out/bin/pyrite
            '';
            meta.mainProgram = "pyrite";
          });
      });

      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          nativeBuildInputs = [ pkgs.pkg-config pkgs.rustup ];
          buildInputs = [ pkgs.alsa-lib ];
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (runtime pkgs);
        };
      });
    };
}
