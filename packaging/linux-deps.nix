pkgs: {
  libraries = with pkgs; [
    alsa-lib libxkbcommon wayland libX11 libXcursor libXi libXrandr libxcb
    vulkan-loader libGL
  ];
  tools = with pkgs; [ coreutils wl-clipboard xclip ];
}
