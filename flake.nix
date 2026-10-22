# Nix / NixOS: `nix build` makes a Pyrite that finds its windowing libraries (they are opened at
# run time, so the binary needs them in its rpath), `nix develop` a shell to hack on it.
# Then `result/bin/pyrite --install-desktop` puts it in the applications menu.
{
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAll = f: nixpkgs.lib.genAttrs systems (s: f nixpkgs.legacyPackages.${s});
      runtime = pkgs: with pkgs; [
        wayland libxkbcommon vulkan-loader libGL
        libx11 libxcursor libxi libxrandr
      ];
    in {
      packages = forAll (pkgs: {
        default = pkgs.rustPlatform.buildRustPackage {
          pname = "pyrite";
          version = "0.1.0";
          src = self;
          cargoLock.lockFile = ./Cargo.lock;
          cargoBuildFlags = [ "-p" "pyrite" ];
          doCheck = false;
          nativeBuildInputs = [ pkgs.pkg-config ];
          buildInputs = [ pkgs.alsa-lib ];
          postFixup = ''
            patchelf --add-rpath ${pkgs.lib.makeLibraryPath (runtime pkgs)} $out/bin/pyrite
          '';
          meta.mainProgram = "pyrite";
        };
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
