{ pkgs ? import <nixpkgs> {} }:
let deps = import ./packaging/linux-deps.nix pkgs;
in pkgs.mkShell {
  nativeBuildInputs = (with pkgs; [ cargo rustc rustfmt clippy pkg-config cmake git ]) ++ deps.tools;
  buildInputs = deps.libraries;
  LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath deps.libraries;
}
