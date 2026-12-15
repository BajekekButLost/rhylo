{
  description = "Rhylo, synced lyrics for whatever is playing";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAllSystems (pkgs: rec {
        rhylo = pkgs.callPackage ./nix/package.nix { };
        default = rhylo;
      });

      apps = forAllSystems (pkgs: rec {
        rhylo = {
          type = "app";
          program = nixpkgs.lib.getExe self.packages.${pkgs.stdenv.hostPlatform.system}.rhylo;
          meta.description = "Run Rhylo";
        };
        default = rhylo;
      });

      overlays.default = final: prev: {
        rhylo = final.callPackage ./nix/package.nix { };
      };

      nixosModules.default =
        {
          config,
          lib,
          pkgs,
          ...
        }:
        let
          cfg = config.programs.rhylo;
        in
        {
          options.programs.rhylo = {
            enable = lib.mkEnableOption "Rhylo, synced lyrics for whatever is playing";
            package = lib.mkOption {
              type = lib.types.package;
              default = self.packages.${pkgs.stdenv.hostPlatform.system}.rhylo;
              defaultText = lib.literalExpression "rhylo.packages.\${pkgs.stdenv.hostPlatform.system}.rhylo";
              description = "The Rhylo package to install.";
            };
          };

          config = lib.mkIf cfg.enable {
            environment.systemPackages = [ cfg.package ];
          };
        };

      devShells = forAllSystems (
        pkgs:
        let
          rhylo = self.packages.${pkgs.stdenv.hostPlatform.system}.rhylo;
        in
        {
          default = pkgs.mkShell {
            inputsFrom = [ rhylo ];
            packages =
              with pkgs;
              [
                cargo
                rustc
                clippy
                rustfmt
                rust-analyzer
              ]
              ++ rhylo.runtimeTools;
            LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath rhylo.runtimeLibraries;
            GIO_EXTRA_MODULES = "${pkgs.glib-networking}/lib/gio/modules";
          };
        }
      );

      formatter = forAllSystems (pkgs: pkgs.nixfmt);
    };
}
