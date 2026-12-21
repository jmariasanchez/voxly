{ pkgs ? import <nixpkgs> {} }:
let
  runtime = with pkgs; [
    alsa-lib libxkbcommon wayland libX11 libXcursor libXi libXrandr libxcb
    vulkan-loader libGL
  ];
in pkgs.mkShell {
  nativeBuildInputs = with pkgs; [ cargo rustc rustfmt clippy pkg-config cmake git wl-clipboard xclip ];
  buildInputs = runtime;
  LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath runtime;
}
