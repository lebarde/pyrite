# Nix / NixOS: `nix build` makes a Pyrite that finds its windowing libraries (they are opened at
# run time, so the binary needs them in its rpath), `nix develop` a shell to hack on it.
# Then `result/bin/pyrite --install-desktop` puts it in the applications menu.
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
              version = "0.1.0";
              src = fs.toSource {
                root = ./.;
                fileset = fs.unions [
                  ./Cargo.toml ./Cargo.lock ./.cargo ./crates ./apps ./xtask ./assets
                ];
              };
              strictDeps = true;
              cargoExtraArgs = "-p pyrite";
              doCheck = false;
              nativeBuildInputs = [ pkgs.pkg-config ];
              buildInputs = [ pkgs.alsa-lib ];
            };
          in
          craneLib.buildPackage (common // {
            cargoArtifacts = craneLib.buildDepsOnly common;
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
