# Video options and user config

## File

`C:\ProgramData\Ubisoft\Conviction\ConvictionUserPC.ini`

The game reads section `[UserVideoOptions.<profile>]` and falls back to `[DefaultVideoOptions]`.

| Key | Notes |
|---|---|
| VisualQuality | preset |
| UseVSync | |
| UseHDR | |
| MonitorAspect | |
| ShadowQuality | |
| TextureQuality | |
| EnvDetail | |
| RealtimeReflections | |
| MaxAnisotropy | |
| DynamicAmbientOcclusion | |
| MultiSampleType | |
| **CullDistance** | cm. Default 4000. **0 = unlimited** |
| TransparentDOF | |
| ParticleVertexLighting | |

## In memory

- Global struct at exe `0x127CC30`, 0x54 bytes. CullDistance is at `+0x44`.
- `0x78D83A` copies CullDistance into `l3d::Options+0x21C`. The renderer reads it there (see [lead3d-renderer.md](lead3d-renderer.md)).

## Window mode (ConvictionWindowed)

Alt+Enter / F11 switch between borderless fullscreen and a normal window without asking the D3D9 device for exclusive fullscreen, so it works under DXVK and with FusionFix `WindowedMode=1`. Source: `mods/Windowed/`.

- The plugin subclasses the game window (class `convictionUnrealWWindowsViewportWindow`, compared case-insensitively) and re-subclasses it if it is recreated.
- It eats Alt+Enter (WM_SYSKEYDOWN/UP + WM_SYSCHAR) and F11 (WM_KEYDOWN/UP) before the game's ToggleFullscreen exec (**0x8EF363**) and the F11 "Brightness +" path see them. F11 is also unbound in `ConvictionINI_ConvictionInputs.ini`.
- SetWindowPos sends WM_SIZE to the game's window procedure (**0x8F1A20**). Its windowed path (**0x8F1CD3..0x8F1D06**, viewport resize 0x849ACC) resizes the viewport to the new client size, so the backbuffer and the menu mouse mapping follow the window.

## Console

- `vidopt-culldistance <n>` clamps n to **1000–100000**, so you cannot set 0 (unlimited) from the console. Use the INI, or write `Options+0x21C` directly as ConvictionMaxQuality does.
- Other commands: `vidopt-high`, `vidopt-medium`, `vidopt-low`, `vidopt-save`, and more.
