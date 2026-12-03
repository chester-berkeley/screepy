{
  description = "Screenshot, screen recording, OCR and QR tool for Hyprland, Sway and other layer-shell Wayland compositors";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAll (pkgs: {
        default = pkgs.callPackage ./nix/package.nix { };
      });

      homeManagerModules.default = import ./nix/hm-module.nix self;

      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          packages = with pkgs; [
            pkg-config
            gtk4
            gtk4-layer-shell
            wayland
            libxkbcommon
            glib
            cairo
            pango
            gdk-pixbuf
            graphene
            cargo
            rustc
            clippy
            rustfmt
            rust-analyzer
            grim
            wtype
            wl-clipboard
            tesseract
            zbar
            wf-recorder
            ffmpeg
            libnotify
          ];
        };
      });

      checks = forAll (pkgs: {
        package = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      });
    };
}
