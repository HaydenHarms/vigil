# Vigil

A fast, Foundry-styled task manager for Windows, in Rust + egui. See SPEC.md.

    cargo build --release
    target\release\vigil.exe               # open (or show the running copy)
    target\release\vigil.exe --background  # start hidden in the tray
    target\release\vigil.exe --autostart on|off
    target\release\vigil.exe --install-hook     # admin: Ctrl+Shift+Esc opens Vigil
    target\release\vigil.exe --uninstall-hook   # admin: back to Task Manager
    target\release\vigil.exe --shot out.png --page overview|processes|disks|startup

Restyle everything from `src/theme.rs`.
