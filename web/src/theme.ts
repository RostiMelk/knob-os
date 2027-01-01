import { defineTheme } from "@astryxdesign/core/theme";
import { stoneTheme } from "@astryxdesign/theme-stone/built";

const SANS = {
  family: "Google Sans Flex Variable",
  fallbacks: '-apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif',
};

/** Gray, so the only colors on the page are the knob's, its apps' and what they light. */
export const knobTheme = defineTheme({
  name: "knob",
  extends: stoneTheme,
  // Not as tokens: the theme sets those again for touch screens.
  typography: { body: SANS, heading: SANS },
  // It's only ever dark: the light comes from the knob's screen.
  tokens: {
    "--color-background-body": "#0a0a0b",
    "--color-background-surface": "#1a1a1c",
    "--color-syntax-background": "#0a0a0b",
    "--color-border-control": "#636368",
    "--color-text-primary": "#f5f5f6",
    "--color-text-secondary": "#a2a2a8",
    "--color-accent": "#f5f5f6",
  },
  components: {
    button: {
      "variant:secondary": { backgroundColor: "#ffffff1c", borderWidth: "0", ":hover": { backgroundColor: "#ffffff2b" } },
    },
    dialog: { base: { borderRadius: "28px" } },
    "text-input": { base: { borderRadius: "14px" } },
    "code-block": { base: { borderRadius: "14px" } },
  },
});
