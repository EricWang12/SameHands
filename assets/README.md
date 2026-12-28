# Assets

| File | What it is |
|---|---|
| `icon.svg` | the icon |
| `icon-small.svg` | the icon with fewer details, for 16 to 32 pixels |
| `samehands.ico` | both as a Windows icon, built into the programs |
| `samehands.icns` | both as a Mac icon, in the app that `packaging/mac/build-app.sh` makes |
| `resources.rs` | puts the icon and the version into the programs (used by their build scripts) |
| `teaser.webp` | the teaser in the README: 1200 × 675, loops, no sound |
| `teaser.mp4` | the teaser with sound: 1920 × 1080, 11 seconds |
| `social-preview.png` | the picture that shows when someone shares a link to the project: 1280 × 640 |
| `setup.png`, `shortcuts.png` | the window, as in the README |

The pictures of the window show the demo, which needs no installation:

```powershell
cargo run -p samehands-settings --example demo
```
