{ pkgs ? import <nixpkgs> {} }:
let
  manifest = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).package;
  inherit (pkgs) lib;
  deps = import ./packaging/linux-deps.nix pkgs;
in pkgs.rustPlatform.buildRustPackage {
  pname = manifest.name;
  inherit (manifest) version;
  src = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [ ./Cargo.toml ./Cargo.lock ./src ./scripts ./packaging ./assets
      ./LICENSE ./THIRD_PARTY_NOTICES.md ./PRIVACY.md ];
  };
  cargoLock = {
    lockFile = ./Cargo.lock;
    allowBuiltinFetchGit = true;
  };
  nativeBuildInputs = with pkgs; [ pkg-config cmake makeWrapper ];
  buildInputs = deps.libraries;
  # Cargo vendoring splits Rune's workspace into versioned directories.
  # rune-text embeds fonts from rune, and rune-paint reads rune-render's WGSL.
  prePatch = ''
    mkdir -p "$cargoDepsCopy/rune" "$cargoDepsCopy/rune-render/src"
    ln -s ../rune-0.0.1/assets "$cargoDepsCopy/rune/assets"
    ln -s ../../rune-render-0.0.1/src/shaders "$cargoDepsCopy/rune-render/src/shaders"
  '';
  # Use the same locked aws-lc sources as the standalone Cargo build.
  preBuild = ''unset AWS_LC_SYS_USE_SYSTEM'';
  postInstall = ''
    id=dev.jmariasanchez.voxly
    install -Dm644 -t "$out/share/doc/voxly" LICENSE THIRD_PARTY_NOTICES.md PRIVACY.md
    install -Dm644 packaging/$id.desktop "$out/share/applications/$id.desktop"
    install -Dm644 assets/voxly.svg "$out/share/icons/hicolor/scalable/apps/$id.svg"
    install -Dm644 assets/voxly-32.png "$out/share/icons/hicolor/32x32/apps/$id.png"
    wrapProgram "$out/bin/voxly" \
      --prefix LD_LIBRARY_PATH : "${lib.makeLibraryPath deps.libraries}" \
      --prefix PATH : "${lib.makeBinPath deps.tools}"
  '';
  meta.mainProgram = manifest.name;
  meta.license = lib.licenses.mit;
}
