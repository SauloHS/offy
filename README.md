# Offy

An offline music player for Windows.

## Download

Open **Releases** on GitHub and download **`Offy-Setup.exe`** from the latest release. Run it to install or update Offy.

**Requirements:** Windows 11 (64-bit) and Microsoft Edge WebView2 Runtime, which is usually already installed.

## Build from source

The backend in `src-tauri` was rewritten after the original source was lost. The interface in `dist` is the compiled build recovered from release 0.2.2.

Ubuntu dependencies:

```bash
sudo apt install libwebkit2gtk-4.1-dev libasound2-dev libgtk-3-dev librsvg2-dev
```

Run:

```bash
cd src-tauri
cargo run --release --features tauri/custom-protocol
```
