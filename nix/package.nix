{
  lib,
  stdenv,
  rustPlatform,
  pkg-config,
  wrapGAppsHook4,
  installShellFiles,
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
  wireplumber,
  pipewire,
  xdg-utils,
  ocrLanguages ? [
    "eng"
    "tur"
  ],
  withOcr ? true,
  withQr ? true,
  withRecording ? true,
  withGrim ? true,
  withWlClipboard ? true,
}:

let
  cargo = lib.importTOML ../Cargo.toml;
  runtime = [
    libnotify
    xdg-utils
  ]
  ++ lib.optional withGrim grim
  ++ lib.optional withWlClipboard wl-clipboard
  ++ lib.optional withOcr (tesseract.override { enableLanguages = ocrLanguages; })
  ++ lib.optional withQr zbar
  ++ lib.optionals withRecording [
    wf-recorder
    ffmpeg
    wireplumber
    pipewire
  ];
in
rustPlatform.buildRustPackage {
  pname = cargo.package.name;
  inherit (cargo.package) version;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../src
      ../assets
      ../examples
      ../LICENSE
    ];
  };

  cargoLock.lockFile = ../Cargo.lock;

  nativeBuildInputs = [
    pkg-config
    wrapGAppsHook4
    installShellFiles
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
  ''
  + lib.optionalString (stdenv.buildPlatform.canExecute stdenv.hostPlatform) ''
    $out/bin/screepy manpage man
    installManPage man/*.1
    installShellCompletion --cmd screepy \
      --bash <($out/bin/screepy completions bash) \
      --fish <($out/bin/screepy completions fish) \
      --zsh <($out/bin/screepy completions zsh)
  '';

  meta = {
    description = "Screenshot, screen recording, OCR and QR tool for Hyprland, Sway and other layer-shell Wayland compositors";
    license = lib.licenses.mit;
    platforms = lib.platforms.linux;
    mainProgram = "screepy";
  };
}
