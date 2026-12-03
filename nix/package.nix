{
  lib,
  rustPlatform,
  pkg-config,
  wrapGAppsHook4,
  gtk4,
  gtk4-layer-shell,
  wayland,
  libxkbcommon,
  glib,
  cairo,
  pango,
  gdk-pixbuf,
  graphene,
  grim,
  wl-clipboard,
  libnotify,
  tesseract,
  zbar,
  wf-recorder,
  ffmpeg,
  xdg-utils,
  ocrLanguages ? [ "eng" ],
}:

let
  runtime = [
    grim
    wl-clipboard
    libnotify
    (tesseract.override { enableLanguages = ocrLanguages; })
    zbar
    wf-recorder
    ffmpeg
    xdg-utils
  ];
in
rustPlatform.buildRustPackage {
  pname = "screepy";
  version = "0.1.0";

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../src
      ../assets
      ../LICENSE
    ];
  };

  cargoLock.lockFile = ../Cargo.lock;

  nativeBuildInputs = [
    pkg-config
    wrapGAppsHook4
  ];

  buildInputs = [
    gtk4
    gtk4-layer-shell
    wayland
    libxkbcommon
    glib
    cairo
    pango
    gdk-pixbuf
    graphene
  ];

  preFixup = ''
    gappsWrapperArgs+=(--prefix PATH : ${lib.makeBinPath runtime})
  '';

  postInstall = ''
    install -Dm644 LICENSE $out/share/licenses/screepy/LICENSE
  '';

  meta = {
    description = "Screenshot, screen recording, OCR and QR tool for Hyprland, Sway and other layer-shell Wayland compositors";
    license = lib.licenses.mit;
    platforms = lib.platforms.linux;
    mainProgram = "screepy";
  };
}
