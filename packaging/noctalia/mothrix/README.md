# mothrix

Noctalia's colours for [mothrix](https://github.com/r1sq/mothrix), the Matrix
client for the terminal.

## Setup

1. Enable **mothrix** in **Noctalia Settings → Templates**.
2. In mothrix, choose the theme `noctalia` once: `Ctrl+T`, the settings
   (`Alt+S`, Theme), or `/theme noctalia`.

The template writes `$XDG_CONFIG_HOME/mothrix/themes/noctalia.toml`. mothrix
(0.10.0 or newer) reads every file in that folder as a theme named after it,
and changes its colours within two seconds when Noctalia writes it again, so
no hook is needed. Where no theme was chosen yet, mothrix starts with it.

The terminal's background is the terminal's: enable Noctalia's template for
your terminal (kitty, foot, Alacritty, Ghostty) too.
