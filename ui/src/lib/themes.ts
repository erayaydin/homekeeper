/** The colour themes Settings offers. `""` is the default theme. */
export type Theme = {
  id: string;
  name: string;
  /** A few colours of the theme's light and dark variants, for the picker. */
  light: string[];
  dark: string[];
};

export const THEMES: Theme[] = [
  {
    id: "",
    name: "Default",
    light: ["#ffffff", "#171717", "#e5e5e5", "#737373"],
    dark: ["#0a0a0a", "#fafafa", "#262626", "#a3a3a3"],
  },
  {
    id: "catppuccin",
    name: "Catppuccin",
    light: ["#eff1f5", "#4c4f69", "#8839ef", "#d20f39"],
    dark: ["#1e1e2e", "#cdd6f4", "#cba6f7", "#f38ba8"],
  },
  {
    id: "nord",
    name: "Nord",
    light: ["#eceff4", "#2e3440", "#5e81ac", "#bf616a"],
    dark: ["#2e3440", "#eceff4", "#88c0d0", "#bf616a"],
  },
  {
    id: "gruvbox",
    name: "Gruvbox",
    light: ["#fbf1c7", "#3c3836", "#af3a03", "#9d0006"],
    dark: ["#282828", "#ebdbb2", "#fe8019", "#fb4934"],
  },
  {
    id: "solarized",
    name: "Solarized",
    light: ["#fdf6e3", "#586e75", "#268bd2", "#dc322f"],
    dark: ["#002b36", "#93a1a1", "#268bd2", "#dc322f"],
  },
  {
    id: "rose-pine",
    name: "Rosé Pine",
    light: ["#faf4ed", "#575279", "#907aa9", "#b4637a"],
    dark: ["#191724", "#e0def4", "#c4a7e7", "#eb6f92"],
  },
  {
    id: "tokyo-night",
    name: "Tokyo Night",
    light: ["#e1e2e7", "#3760bf", "#2e7de9", "#f52a65"],
    dark: ["#1a1b26", "#c0caf5", "#7aa2f7", "#f7768e"],
  },
];
