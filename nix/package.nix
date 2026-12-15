{
  lib,
  rustPlatform,
  pkg-config,
  wrapGAppsHook3,
  copyDesktopItems,
  makeDesktopItem,
  makeFontsConf,
  dejavu_fonts,
  aws-lc,
  glib,
  glib-networking,
  gtk3,
  gdk-pixbuf,
  webkitgtk_4_1,
  wayland,
  libxkbcommon,
  vulkan-loader,
  libGL,
  libx11,
  libxcursor,
  libxrandr,
  libxi,
  libxcb,
  ffmpeg-headless,
  xdg-utils,
  wl-clipboard,
  xdg-terminal-exec,
}:

let
  manifest = (lib.importTOML ../Cargo.toml).package;

  runtimeLibraries = [
    glib
    gtk3
    gdk-pixbuf
    webkitgtk_4_1
    wayland
    libxkbcommon
    vulkan-loader
    libGL
    libx11
    libxcursor
    libxrandr
    libxi
    libxcb
  ];

  runtimeTools = [
    ffmpeg-headless
    xdg-utils
    wl-clipboard
  ];
in
rustPlatform.buildRustPackage (finalAttrs: {
  pname = manifest.name;
  inherit (manifest) version;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../src
      ../assets/demo
      ../assets/fonts
      ../assets/intro
      ../assets/logo
    ];
  };

  cargoLock.lockFile = ../Cargo.lock;

  nativeBuildInputs = [
    pkg-config
    wrapGAppsHook3
    copyDesktopItems
  ];

  buildInputs = runtimeLibraries ++ [
    aws-lc
    glib-networking
  ];

  desktopItems = [
    (makeDesktopItem {
      name = "rhylo";
      desktopName = "Rhylo";
      genericName = "Lyrics Viewer";
      comment = "Synced lyrics for whatever is playing";
      exec = "rhylo";
      icon = "rhylo";
      terminal = false;
      categories = [
        "AudioVideo"
        "Audio"
        "Player"
      ];
      keywords = [
        "lyrics"
        "synced"
        "karaoke"
        "music"
        "song"
        "mpris"
      ];
      startupWMClass = "rhylo";
      actions.tui = {
        name = "Open in Terminal";
        exec = "${lib.getExe xdg-terminal-exec} rhylo tui";
      };
    })
  ];

  preCheck = ''
    export FONTCONFIG_FILE=${makeFontsConf { fontDirectories = [ dejavu_fonts ]; }}
  '';

  postInstall = ''
    install -Dm644 assets/logo/light/icon.svg $out/share/icons/hicolor/scalable/apps/rhylo.svg
  '';

  preFixup = ''
    gappsWrapperArgs+=(--suffix PATH : ${lib.makeBinPath runtimeTools})
  '';

  postFixup = ''
    patchelf --add-rpath ${lib.makeLibraryPath runtimeLibraries} $out/bin/.rhylo-wrapped
  '';

  passthru = {
    inherit runtimeLibraries runtimeTools;
  };

  meta = {
    description = "Synced lyrics for whatever is playing";
    homepage = "https://github.com/BajekekButLost/rhylo";
    license = lib.licenses.mit;
    mainProgram = "rhylo";
    platforms = lib.platforms.linux;
  };
})
